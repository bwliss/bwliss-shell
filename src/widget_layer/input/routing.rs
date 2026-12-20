// SPDX-License-Identifier: LicenseRef-Unknown
//! Desktop-layer press/motion/release/wheel/key routing entry points.

use super::*;

impl WidgetInput {
    /// Left press routing for the desktop layer. Order mirrors Lucid's
    /// stacking: text field, options sheet, desktop menu, panel sheet,
    /// immersive toolbar, remove badge, media controls, then card
    /// drag/resize, then the empty-desktop marquee.
    #[allow(clippy::too_many_arguments)]
    pub fn press_left(
        &mut self,
        board: &mut WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        screens: &[String],
        primary: &str,
        additive: bool,
    ) -> RouteResult {
        let mut result = RouteResult::default();
        self.sync_edit_screen(w, h, primary);

        // Text field: a press inside keeps focus; anywhere else commits.
        if self.text_edit.is_some() {
            let inside = self
                .context_target(x, y)
                .is_some_and(|(uid, action)| {
                    action == WidgetAction::GithubEditUser
                        && self
                            .text_edit
                            .as_ref()
                            .is_some_and(|(editing, _)| editing == &uid)
                });
            if inside {
                self.text_press = true;
                result.consumed = true;
                return result;
            }
            self.commit_text(board, &mut result);
            result.consumed = true;
            return result;
        }

        // Options sheet (overlay): inside presses target the sheet,
        // outside presses dismiss it.
        if self.menu.is_some() {
            if let Some(layout) = self.menu_layout_for(board, w, h, screens, primary) {
                if layout.card.contains(x, y) {
                    let hit = menu_hit(&layout, x, y);
                    if let Some(menu) = self.menu.as_mut() {
                        menu.pressed = hit;
                        menu.hover = menu.pressed.clone();
                    }
                    result.consumed = true;
                    return result;
                }
            }
            self.close_menu();
            result.consumed = true;
            return result;
        }

        // Empty-desktop menu (overlay): same dismiss rule.
        if self.desktop_menu.open {
            let layout = desktop_layout(&self.desktop_menu, w, h, self.scale(), self.reserved);
            if layout.card.contains(x, y) {
                self.desktop_menu.pressed = layout
                    .rows
                    .iter()
                    .position(|rect| rect.contains(x, y));
                result.consumed = true;
                return result;
            }
            self.close_desktop_menu();
            result.consumed = true;
            return result;
        }

        // Panel sheet.
        if self.panel.open {
            let layout = panel_layout(&self.panel, board, w, h, self.scale(), primary);
            if layout.sheet.contains(x, y) {
                let hit = self.panel_hit_at(&layout, x, y);
                self.panel.pressed = hit.clone();
                self.panel.hover = hit.clone();
                if let Some(PanelHit::Tile(kind, variant)) = hit {
                    let rect = layout
                        .tiles
                        .iter()
                        .find(|(k, v, _)| *k == kind && *v == variant)
                        .map(|(_, _, rect)| *rect)
                        .unwrap_or(Rect { x, y, w: 1.0, h: 1.0 });
                    self.panel.tile_press = Some((kind, variant, x, y, rect));
                    self.panel.search_focus = false;
                } else if matches!(hit, Some(PanelHit::Search)) {
                    self.panel.search_focus = true;
                } else {
                    self.panel.search_focus = false;
                }
                result.consumed = true;
                return result;
            }
            // Outside the sheet: cards below still take the press; an
            // empty press closes the panel (deck catcher parity).
            if self.badge_at(board, x, y, w, h).is_some() {
                self.badge_pressed = self.badge_at(board, x, y, w, h);
                result.consumed = true;
                return result;
            }
        }

        // Immersive toolbar.
        if self.edit.is_active() && self.edit.drag.is_none() {
            let changed = self.changed_now(board);
            if let Some(tool) = self.toolbar_at(x, y, w, h, self.edit.can_undo(), changed) {
                self.toolbar_pressed = Some(tool);
                result.consumed = true;
                return result;
            }
        }

        // Media controls win over card drags (Lucid bodies over dragArea).
        self.press(x, y);
        if self.pressed.is_some() {
            result.consumed = true;
            return result;
        }

        // GitHub username field takes focus instead of starting a drag.
        if let Some((uid, action)) = self.context_target(x, y) {
            if action == WidgetAction::GithubEditUser {
                let initial = board
                    .instance(&uid)
                    .map(|inst| inst.opts.user.clone())
                    .unwrap_or_default();
                self.focus_text(uid, initial);
                result.consumed = true;
                return result;
            }
        }

        let before_z = self
            .edit
            .hit_test(board, x, y, w, h, 1.0)
            .uid()
            .and_then(|uid| board.instance(uid))
            .map(|inst| inst.z_order);
        let before_board = board.clone();
        let hit = self.edit.begin_pointer(board, x, y, w, h, 1.0);
        match &hit {
            EditHit::Resize { uid, .. } => {
                let inst = board.instance(uid).cloned();
                if let Some(inst) = inst {
                    self.press_drag = Some(PressDrag {
                        uid: uid.clone(),
                        press: (x, y),
                        moved: false,
                        via_right: false,
                        started: true,
                        resize: true,
                        home_wx: inst.wx,
                        home_wy: inst.wy,
                        home_bw: inst.bw,
                        home_bh: inst.bh,
                        board_before: before_board,
                        raised_changed: before_z != Some(inst.z_order),
                    });
                }
                result.board_changed = self.press_drag.as_ref().is_some_and(|drag| drag.raised_changed);
                result.calendar_press = true;
                result.consumed = true;
            }
            EditHit::Widget { uid, locked: false } => {
                let inst = board.instance(uid).cloned();
                if let Some(inst) = inst {
                    self.press_drag = Some(PressDrag {
                        uid: uid.clone(),
                        press: (x, y),
                        moved: false,
                        via_right: false,
                        started: true,
                        resize: false,
                        home_wx: inst.wx,
                        home_wy: inst.wy,
                        home_bw: inst.bw,
                        home_bh: inst.bh,
                        board_before: before_board,
                        raised_changed: before_z != Some(inst.z_order),
                    });
                }
                result.board_changed = self.press_drag.as_ref().is_some_and(|drag| drag.raised_changed);
                result.calendar_press = true;
                result.consumed = true;
            }
            EditHit::Widget { .. } => {
                result.calendar_press = true;
                result.consumed = true;
            }
            EditHit::Empty => {
                if self.panel.open {
                    self.close_panel();
                    self.edit.select(None);
                    result.consumed = true;
                    return result;
                }
                if !additive {
                    self.edit.select(None);
                }
                self.marquee = Some(MarqueeState {
                    ax: x,
                    ay: y,
                    bx: x,
                    by: y,
                    additive,
                    dragging: false,
                });
                result.consumed = true;
            }
        }
        result
    }


    /// Right press routing: sheet transfer/dismiss, panel swallow,
    /// card right-drag candidate, or empty-desktop menu request.
    pub fn press_right(
        &mut self,
        board: &mut WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        primary: &str,
    ) -> RouteResult {
        let mut result = RouteResult::default();
        self.sync_edit_screen(w, h, primary);
        if self.text_edit.is_some() {
            self.commit_text(board, &mut result);
        }
        // An open sheet's overlay takes the press: right-press carries it
        // to another card, anything else just closes it.
        if self.menu.is_some() || self.desktop_menu.open {
            let target = match self.edit.hit_test(board, x, y, w, h, 1.0) {
                EditHit::Widget { ref uid, .. } | EditHit::Resize { ref uid, .. } => {
                    Some(uid.clone())
                }
                EditHit::Empty => None,
            };
            let was_menu = self.menu_uid().map(str::to_string);
            self.close_menu();
            self.close_desktop_menu();
            if let (Some(uid), Some(was)) = (target, was_menu) {
                if uid != was {
                    let opened = self.open_menu(board, &uid, (x, y));
                    result.board_changed |= opened.board_changed;
                }
            }
            result.consumed = true;
            return result;
        }
        if self.panel.open {
            let layout = panel_layout(&self.panel, board, w, h, self.scale(), primary);
            if layout.sheet.contains(x, y) {
                result.consumed = true;
                return result;
            }
        }
        if self.edit.is_active() && self.edit.drag.is_none() {
            if self
                .toolbar_at(x, y, w, h, self.edit.can_undo(), self.changed_now(board))
                .is_some()
            {
                result.consumed = true;
                return result;
            }
        }
        match self.edit.hit_test(board, x, y, w, h, 1.0) {
            EditHit::Widget { uid, .. } | EditHit::Resize { uid, .. } => {
                let raised = board.raise_widget(&uid);
                if let Some(inst) = board.instance(&uid).cloned() {
                    self.press_drag = Some(PressDrag {
                        uid: uid.clone(),
                        press: (x, y),
                        moved: false,
                        via_right: true,
                        started: false,
                        resize: false,
                        home_wx: inst.wx,
                        home_wy: inst.wy,
                        home_bw: inst.bw,
                        home_bh: inst.bh,
                        board_before: board.clone(),
                        raised_changed: raised,
                    });
                }
                result.board_changed = raised;
                result.consumed = true;
            }
            EditHit::Empty => {
                if self.panel.open {
                    self.close_panel();
                    result.consumed = true;
                    return result;
                }
                result.desktop_menu_at = Some((x, y));
                result.consumed = true;
            }
        }
        result
    }


    /// Motion routing. Always refreshes media/widget hover first; sheets,
    /// drags and the marquee then consume what they need.
    #[allow(clippy::too_many_arguments)]
    pub fn route_motion(
        &mut self,
        board: &mut WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        screens: &[String],
        primary: &str,
    ) -> RouteResult {
        let mut result = RouteResult::default();
        self.sync_edit_screen(w, h, primary);
        self.motion(x, y);

        if self.menu.is_some() {
            if let Some(layout) = self.menu_layout_for(board, w, h, screens, primary) {
                let hit = if layout.card.contains(x, y) {
                    menu_hit(&layout, x, y)
                } else {
                    None
                };
                if let Some(menu) = self.menu.as_mut() {
                    if menu.hover != hit {
                        menu.hover = hit;
                    }
                }
            }
            result.consumed = true;
            return result;
        }
        if self.desktop_menu.open {
            let layout = desktop_layout(&self.desktop_menu, w, h, self.scale(), self.reserved);
            let hit = layout.rows.iter().position(|rect| rect.contains(x, y));
            let hit = hit.filter(|index| {
                self.desktop_menu
                    .rows
                    .get(*index)
                    .is_some_and(|row| !row.disabled)
            });
            if self.desktop_menu.lit != hit {
                self.desktop_menu.lit = hit;
            }
            result.consumed = true;
            return result;
        }

        // Gallery tile becoming a carried ghost.
        if self.panel.open && self.panel.ghost.is_none() {
            if let Some((kind, variant, px, py, preview)) = self.panel.tile_press.clone() {
                if (x - px).abs() > 6.0 || (y - py).abs() > 6.0 {
                    let fit = screen_fit_scale(w, h);
                    let laid = board.laid_scale;
                    let (fw, fh) = kind.fresh_size(&variant, laid);
                    let ss = if kind.is_resizable_variant(&variant) { 1.0 } else { laid };
                    let nat_w = (fw * ss * fit).round().max(1.0);
                    let nat_h = (fh * ss * fit).round().max(1.0);
                    let fx = if preview.w > 0.0 {
                        ((px - preview.x) / preview.w).clamp(0.0, 1.0)
                    } else {
                        0.5
                    };
                    let fy = if preview.h > 0.0 {
                        ((py - preview.y) / preview.h).clamp(0.0, 1.0)
                    } else {
                        0.5
                    };
                    let from_scale = if nat_w > 0.0 && preview.w > 0.0 {
                        preview.w / nat_w
                    } else {
                        0.5
                    };
                    self.panel.tile_press = None;
                    self.panel.ghost = Some(Ghost {
                        kind,
                        variant,
                        nat_w,
                        nat_h,
                        grab_x: fx * nat_w,
                        grab_y: fy * nat_h,
                        x: px - fx * nat_w,
                        y: py - fy * nat_h,
                        from_scale,
                        lift: 0.0,
                        fade: 1.0,
                        carried: true,
                        guide_x: None,
                        guide_y: None,
                    });
                }
            }
        }
        if self.panel.ghost.as_ref().is_some_and(|ghost| ghost.carried) {
            if let Some(mut ghost) = self.panel.ghost.clone() {
                let mut nx = x - ghost.grab_x;
                let mut ny = y - ghost.grab_y;
                if self.edit.snap_enabled {
                    let others: Vec<(f32, f32, f32, f32)> = board
                        .layouts(w, h, 1.0)
                        .iter()
                        .map(|layout| layout.rect())
                        .collect();
                    let snapped = bwliss_shell::widgets::snap_widget_position(
                        w,
                        h,
                        ghost.nat_w,
                        ghost.nat_h,
                        nx,
                        ny,
                        &others,
                        true,
                    );
                    nx = snapped.x;
                    ny = snapped.y;
                    ghost.guide_x = snapped.guide_x;
                    ghost.guide_y = snapped.guide_y;
                } else {
                    ghost.guide_x = None;
                    ghost.guide_y = None;
                }
                ghost.x = nx.clamp(0.0, (w - ghost.nat_w).max(0.0));
                ghost.y = ny.clamp(0.0, (h - ghost.nat_h).max(0.0));
                self.panel.ghost = Some(ghost);
            }
            result.consumed = true;
            return result;
        }

        // Right-drag candidate becomes a drag past Lucid's 4px threshold.
        if let Some(drag) = self.press_drag.clone() {
            if drag.via_right && !drag.started {
                let travel_x = (x - drag.press.0).abs();
                let travel_y = (y - drag.press.1).abs();
                let locked = board
                    .instance(&drag.uid)
                    .is_some_and(|inst| inst.pinned || self.edit.lock_all);
                if !locked && (travel_x >= 4.0 || travel_y >= 4.0) {
                    self.edit
                        .begin_pointer(board, drag.press.0, drag.press.1, w, h, 1.0);
                    if let Some(active) = self.press_drag.as_mut() {
                        active.started = true;
                    }
                    self.edit.pointer_motion(board, x, y);
                }
                result.consumed = true;
                return result;
            }
            if drag.started {
                if self.edit.pointer_motion(board, x, y) {
                    result.board_changed = true;
                }
                let moved_now = self.board_changed_since(board, &drag);
                if let Some(active) = self.press_drag.as_mut() {
                    active.moved = moved_now;
                }
                result.consumed = true;
                return result;
            }
        }
        if self.edit.is_dragging() {
            if self.edit.pointer_motion(board, x, y) {
                result.board_changed = true;
            }
            result.consumed = true;
            return result;
        }

        // Marquee.
        if let Some(mut marquee) = self.marquee.clone() {
            marquee.bx = x.clamp(0.0, w);
            marquee.by = y.clamp(0.0, h);
            if !marquee.dragging
                && ((marquee.bx - marquee.ax).abs() > 4.0
                    || (marquee.by - marquee.ay).abs() > 4.0)
            {
                marquee.dragging = true;
            }
            if marquee.dragging {
                let rect = marquee.rect();
                self.edit.marquee = Some(rect);
                if marquee.additive {
                    let before = self.edit.selection.clone();
                    self.edit.apply_marquee(board, rect, w, h, 1.0);
                    let mut merged = before;
                    for uid in self.edit.selection.clone() {
                        if !merged.contains(&uid) {
                            merged.push(uid);
                        }
                    }
                    self.edit.selection = merged;
                } else {
                    self.edit.apply_marquee(board, rect, w, h, 1.0);
                }
            }
            self.marquee = Some(marquee);
            result.consumed = true;
            return result;
        }

        // Panel hover (sheet rows/tiles) and badge hover.
        if self.panel.open {
            let layout = panel_layout(&self.panel, board, w, h, self.scale(), primary);
            if layout.sheet.contains(x, y) {
                let hit = self.panel_hit_at(&layout, x, y);
                if self.panel.hover != hit {
                    self.panel.hover = hit;
                }
                result.consumed = true;
                return result;
            }
            let badge = self.badge_at(board, x, y, w, h);
            if self.badge_hover != badge {
                self.badge_hover = badge;
            }
        }
        if self.edit.is_active() {
            let changed = self.changed_now(board);
            self.toolbar_hover =
                self.toolbar_at(x, y, w, h, self.edit.can_undo(), changed);
        }
        result
    }


    /// Left release routing. Returns `consumed` when the desktop layer
    /// handled the release; otherwise the glue runs its normal
    /// media/widget/calendar release flow (click without travel).
    #[allow(clippy::too_many_arguments)]
    pub fn release_left(
        &mut self,
        board: &mut WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        screens: &[String],
        primary: &str,
    ) -> RouteResult {
        let mut result = RouteResult::default();
        self.sync_edit_screen(w, h, primary);

        if self.text_press {
            self.text_press = false;
            result.consumed = true;
            return result;
        }

        if self.menu.is_some() {
            let pressed = self.menu.as_ref().and_then(|menu| menu.pressed.clone());
            if let Some(menu) = self.menu.as_mut() {
                menu.pressed = None;
            }
            if let (Some(hit), Some(layout)) = (
                pressed.clone(),
                self.menu_layout_for(board, w, h, screens, primary),
            ) {
                if menu_hit(&layout, x, y).as_ref() == Some(&hit) {
                    let executed = self.execute_menu_hit(board, hit, w, h, primary);
                    result.board_changed |= executed.board_changed;
                    result.actions.extend(executed.actions);
                    result.suppress_click = true;
                }
            }
            result.consumed = true;
            return result;
        }

        if self.desktop_menu.open {
            let layout = desktop_layout(&self.desktop_menu, w, h, self.scale(), self.reserved);
            let hit = layout.rows.iter().position(|rect| rect.contains(x, y));
            let pressed = self.desktop_menu.pressed.take();
            if pressed.is_some() && pressed == hit {
                if let Some(index) = hit {
                    if let Some(row) = self.desktop_menu.rows.get(index).cloned() {
                        if !row.disabled {
                            self.close_desktop_menu();
                            self.queue_desktop_action(row.id);
                        }
                    }
                }
            } else if !layout.card.contains(x, y) {
                self.close_desktop_menu();
            }
            result.consumed = true;
            return result;
        }

        // Ghost drop/abandon.
        if self.panel.ghost.as_ref().is_some_and(|ghost| ghost.carried) {
            let ghost = self.panel.ghost.clone().unwrap();
            let before = board.clone();
            self.panel.ghost.as_mut().map(|g| g.carried = false);
            let uid = self.add_card(board, ghost.kind, &ghost.variant, ghost.x, ghost.y, w, h);
            if let Some(uid) = uid {
                Self::edited(board);
                self.edit.record_undo(&before);
                self.flash_spot(uid);
                result.board_changed = true;
            }
            self.panel.tile_press = None;
            result.consumed = true;
            return result;
        }

        // Panel sheet release.
        if self.panel.open && self.panel.pressed.is_some() {
            let layout = panel_layout(&self.panel, board, w, h, self.scale(), primary);
            let hit = self.panel_hit_at(&layout, x, y);
            let pressed = self.panel.pressed.take();
            let tile_candidate = self.panel.tile_press.clone();
            if pressed == hit {
                if let Some(PanelHit::Tile(kind, variant)) = pressed.clone() {
                    // Click-add only when the press never became a carry.
                    if tile_candidate.is_some() {
                        self.panel.tile_press = None;
                        let executed = self.execute_panel_hit(
                            board,
                            PanelHit::Tile(kind, variant),
                            w,
                            h,
                            primary,
                        );
                        result.board_changed |= executed.board_changed;
                        result.actions.extend(executed.actions);
                    }
                } else if let Some(hit) = pressed {
                    let executed = self.execute_panel_hit(board, hit, w, h, primary);
                    result.board_changed |= executed.board_changed;
                    result.actions.extend(executed.actions);
                }
            }
            self.panel.tile_press = None;
            result.consumed = true;
            return result;
        }
        if self.panel.open {
            self.panel.tile_press = None;
        }

        // Toolbar release.
        if self.toolbar_pressed.is_some() {
            let pressed = self.toolbar_pressed.take();
            let changed = self.changed_now(board);
            let hit = self.toolbar_at(x, y, w, h, self.edit.can_undo(), changed);
            if pressed.is_some() && pressed == hit {
                if let Some(tool) = pressed {
                    let executed = self.execute_toolbar(board, tool, w, h, primary);
                    result.board_changed |= executed.board_changed;
                    result.actions.extend(executed.actions);
                }
            }
            result.consumed = true;
            return result;
        }

        // Remove badge release.
        if self.badge_pressed.is_some() {
            let pressed = self.badge_pressed.take();
            let hit = self.badge_at(board, x, y, w, h);
            if pressed.is_some() && pressed == hit {
                if let Some(uid) = pressed {
                    let before = board.clone();
                    if self.edit.remove_widget(board, &uid) {
                        Self::edited(board);
                        self.edit.record_undo(&before);
                        result.board_changed = true;
                    }
                }
            }
            result.consumed = true;
            return result;
        }

        // Marquee release keeps the selection.
        if self.marquee.is_some() {
            self.marquee = None;
            self.edit.marquee = None;
            result.consumed = true;
            return result;
        }

        // Card drag/resize release.
        if let Some(drag) = self.press_drag.take() {
            self.edit.pointer_release(board);
            let moved = self.board_changed_since(board, &drag);
            if moved {
                self.edit.record_undo(&drag.board_before);
                result.board_changed = true;
                result.suppress_click = true;
                result.consumed = true;
            } else {
                result.board_changed = drag.raised_changed;
                // Click without travel: glue runs the normal release flow.
                result.consumed = false;
            }
            return result;
        }

        result
    }


    /// Right release routing: right-drag ends the move; a still press
    /// toggles the card's sheet at the press point.
    pub fn release_right(
        &mut self,
        board: &mut WidgetBoard,
        x: f32,
        y: f32,
    ) -> RouteResult {
        let mut result = RouteResult::default();
        let Some(drag) = self.press_drag.take() else {
            result.consumed = self.menu.is_some() || self.desktop_menu.open;
            return result;
        };
        if drag.started {
            self.edit.pointer_release(board);
            if self.board_changed_since(board, &drag) {
                self.edit.record_undo(&drag.board_before);
                result.board_changed = true;
            } else {
                result.board_changed = drag.raised_changed;
            }
            result.consumed = true;
            return result;
        }
        let opened = self.open_menu(board, &drag.uid, drag.press);
        result.board_changed |= opened.board_changed;
        let _ = (x, y);
        result.consumed = true;
        result
    }


    /// Wheel routing for sheets. Returns true when consumed.
    pub fn route_wheel(
        &mut self,
        board: &WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        screens: &[String],
        primary: &str,
        delta_y: f64,
        delta_x: f64,
    ) -> bool {
        if self.menu.is_some() {
            if let Some(layout) = self.menu_layout_for(board, w, h, screens, primary) {
                if layout.card.contains(x, y) {
                    let max_scroll = (layout.content_h - layout.visible_h).max(0.0);
                    if let Some(menu) = self.menu.as_mut() {
                        menu.scroll = (menu.scroll - delta_y as f32 * 90.0).clamp(0.0, max_scroll);
                    }
                    return true;
                }
            }
            return true;
        }
        if self.desktop_menu.open {
            return true;
        }
        if self.panel.open {
            let layout = panel_layout(&self.panel, board, w, h, self.scale(), primary);
            if layout.sheet.contains(x, y) {
                let chip_hit = layout
                    .chips
                    .iter()
                    .any(|(_, rect)| rect.contains(x, y))
                    || (y >= layout.panes.y
                        && y < layout.panes.y + self.dp(46.0)
                        && self.panel.tab == PanelTab::Add);
                if chip_hit && delta_x.abs() > 0.01 {
                    self.panel.chip_scroll =
                        (self.panel.chip_scroll - delta_x as f32 * 190.0).clamp(0.0, 4000.0);
                } else {
                    let max_scroll = (layout.content_h - layout.panes.h).max(0.0);
                    self.panel.scroll =
                        (self.panel.scroll - delta_y as f32 * 190.0).clamp(0.0, max_scroll);
                }
                return true;
            }
            return true;
        }
        false
    }


    /// Keyboard routing for the desktop layer. Returns `(consumed, result)`.
    #[allow(clippy::too_many_arguments)]
    pub fn route_key(
        &mut self,
        board: &mut WidgetBoard,
        key: DesktopKey,
        w: f32,
        h: f32,
        screens: &[String],
        primary: &str,
    ) -> (bool, RouteResult) {
        let mut result = RouteResult::default();
        self.sync_edit_screen(w, h, primary);

        // Inline GitHub username field.
        if self.text_edit.is_some() {
            match key {
                DesktopKey::Escape => {
                    self.text_edit = None;
                    self.text_press = false;
                    self.edit.configure(None);
                    return (true, result);
                }
                DesktopKey::Enter => {
                    self.commit_text(board, &mut result);
                    return (true, result);
                }
                DesktopKey::Backspace => {
                    if let Some((_, text)) = self.text_edit.as_mut() {
                        text.pop();
                    }
                    return (true, result);
                }
                DesktopKey::Char(ch) => {
                    if let Some((_, text)) = self.text_edit.as_mut() {
                        if text.chars().count() < 64 {
                            text.push(ch);
                        }
                    }
                    return (true, result);
                }
                DesktopKey::Up
                | DesktopKey::Down
                | DesktopKey::Left
                | DesktopKey::Right
                | DesktopKey::Home
                | DesktopKey::End
                | DesktopKey::Delete => {
                    return (true, result);
                }
                _ => return (false, result),
            }
        }

        // Empty-desktop menu keys.
        if self.desktop_menu.open {
            let state = &self.desktop_menu;
            let at = state.lit;
            match key {
                DesktopKey::Escape => {
                    self.close_desktop_menu();
                    return (true, result);
                }
                DesktopKey::Down | DesktopKey::Tab { back: false } => {
                    self.desktop_menu.lit = self.desktop_step(at, 1);
                    return (true, result);
                }
                DesktopKey::Up | DesktopKey::Tab { back: true } => {
                    self.desktop_menu.lit = self.desktop_step(at, -1);
                    return (true, result);
                }
                DesktopKey::Home => {
                    self.desktop_menu.lit = self.desktop_step(None, 1);
                    return (true, result);
                }
                DesktopKey::End => {
                    self.desktop_menu.lit = self.desktop_step(None, -1);
                    return (true, result);
                }
                DesktopKey::Enter | DesktopKey::Space => {
                    if let Some(index) = at {
                        if let Some(row) = self.desktop_menu.rows.get(index).cloned() {
                            if !row.disabled {
                                self.close_desktop_menu();
                                self.queue_desktop_action(row.id);
                            }
                        }
                    }
                    return (true, result);
                }
                DesktopKey::Char(ch) => {
                    let needle = ch.to_ascii_lowercase();
                    let n = self.desktop_menu.rows.len();
                    if n > 0 {
                        let start = at.map(|index| index + 1).unwrap_or(0);
                        for k in 0..n {
                            let index = (start + k) % n;
                            let row = &self.desktop_menu.rows[index];
                            if !row.disabled
                                && row
                                    .label
                                    .to_ascii_lowercase()
                                    .starts_with(needle)
                            {
                                self.desktop_menu.lit = Some(index);
                                break;
                            }
                        }
                    }
                    return (true, result);
                }
                _ => return (true, result),
            }
        }

        // Options sheet: Escape closes.
        if self.menu.is_some() {
            if key == DesktopKey::Escape {
                self.close_menu();
                return (true, result);
            }
            if key == DesktopKey::CtrlZ {
                return (false, result);
            }
        }

        // Widget panel keys.
        if self.panel.open {
            match key {
                DesktopKey::Escape => {
                    if self.panel.search_focus && !self.panel.query.is_empty() {
                        self.panel.query.clear();
                        return (true, result);
                    }
                    self.close_panel();
                    return (true, result);
                }
                DesktopKey::Tab { back } => {
                    let tabs = [PanelTab::Add, PanelTab::Placed, PanelTab::Layouts];
                    let index = tabs.iter().position(|tab| *tab == self.panel.tab).unwrap_or(0);
                    let next = if back {
                        (index + tabs.len() - 1) % tabs.len()
                    } else {
                        (index + 1) % tabs.len()
                    };
                    self.panel.tab = tabs[next];
                    self.panel.scroll = 0.0;
                    return (true, result);
                }
                DesktopKey::CtrlF => {
                    self.panel.search_focus = true;
                    return (true, result);
                }
                DesktopKey::CtrlZ => {
                    if self.edit.undo(board) {
                        result.board_changed = true;
                    }
                    return (true, result);
                }
                DesktopKey::Char(ch) if self.panel.search_focus => {
                    self.panel.query.push(ch.to_ascii_lowercase());
                    self.panel.scroll = 0.0;
                    return (true, result);
                }
                DesktopKey::Backspace if self.panel.search_focus => {
                    self.panel.query.pop();
                    self.panel.scroll = 0.0;
                    return (true, result);
                }
                DesktopKey::Enter if self.panel.search_focus => {
                    if self.panel.tab == PanelTab::Add {
                        let layout =
                            panel_layout(&self.panel, board, w, h, self.scale(), primary);
                        if let Some((kind, variant, _)) = layout.tiles.first().cloned() {
                            let executed = self.execute_panel_hit(
                                board,
                                PanelHit::Tile(kind, variant),
                                w,
                                h,
                                primary,
                            );
                            result.board_changed |= executed.board_changed;
                            result.actions.extend(executed.actions);
                        }
                    }
                    return (true, result);
                }
                _ => {}
            }
        }

        // Immersive edit keys.
        if self.edit.is_active() {
            match key {
                DesktopKey::CtrlZ => {
                    if self.edit.undo(board) {
                        result.board_changed = true;
                    }
                    return (true, result);
                }
                DesktopKey::Escape => {
                    if !self.edit.selection.is_empty() {
                        self.edit.select(None);
                        return (true, result);
                    }
                    if self.panel.open {
                        self.close_panel();
                        return (true, result);
                    }
                    result.actions.push(UiAction::ExitImmersive);
                    return (true, result);
                }
                _ => {}
            }
        } else if key == DesktopKey::Escape && !self.edit.selection.is_empty() {
            self.edit.select(None);
            return (true, result);
        }

        let _ = (screens, primary);
        (false, result)
    }


    pub(super) fn desktop_step(&self, from: Option<usize>, dir: i32) -> Option<usize> {
        let rows = &self.desktop_menu.rows;
        let n = rows.len();
        if n == 0 {
            return None;
        }
        let usable = |index: usize| !rows[index].disabled;
        let start = from.unwrap_or(if dir < 0 { 0 } else { usize::MAX });
        for k in 1..=n {
            let index = if dir < 0 {
                (start.wrapping_sub(k)) % n
            } else {
                (start.wrapping_add(k)) % n
            };
            if usable(index) {
                return Some(index);
            }
        }
        None
    }
}
