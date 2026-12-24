// SPDX-License-Identifier: LicenseRef-Unknown
//! Options sheet, desktop menu, panel sheet and text-edit command execution.

use super::*;

#[derive(Clone, Copy)]
enum MoveEdge {
    Step(i32),
    First,
    Last,
}

impl WidgetInput {
    pub fn open_menu(
        &mut self,
        board: &mut WidgetBoard,
        uid: &str,
        anchor: (f32, f32),
    ) -> RouteResult {
        let mut result = RouteResult {
            consumed: true,
            ..Default::default()
        };
        if board.instance(uid).is_none() {
            return result;
        }
        result.board_changed = board.raise_widget(uid);
        self.edit.open_menu(Some(uid));
        match self.menu.as_mut() {
            Some(menu) if menu.uid == uid => {
                menu.open = true;
                menu.anchor = anchor;
                menu.pressed = None;
            }
            _ => {
                self.menu = Some(MenuState::new(uid.to_string(), anchor));
            }
        }
        result
    }

    pub fn close_menu(&mut self) {
        if let Some(menu) = self.menu.as_mut() {
            menu.open = false;
            menu.hover = None;
            menu.pressed = None;
        }
        self.edit.open_menu(None);
    }

    pub fn toggle_menu(
        &mut self,
        board: &mut WidgetBoard,
        uid: &str,
        anchor: (f32, f32),
    ) -> RouteResult {
        if self
            .menu
            .as_ref()
            .is_some_and(|menu| menu.open && menu.uid == uid)
        {
            self.close_menu();
            RouteResult {
                consumed: true,
                ..Default::default()
            }
        } else {
            self.open_menu(board, uid, anchor)
        }
    }

    pub fn open_panel(
        &mut self,
        board: &mut WidgetBoard,
        w: f32,
        h: f32,
        primary: &str,
    ) -> RouteResult {
        let result = RouteResult {
            consumed: true,
            ..Default::default()
        };
        self.sync_edit_screen(w, h, primary);
        self.cancel_text();
        self.close_menu();
        self.edit.select(None);
        if !self.edit.is_active() {
            self.edit.enter(board, w, h);
        }
        self.panel.open = true;
        // Open settled on the current tab; paging animates only on switches.
        self.panel
            .slides
            .snap_to(super::super::desktop::PanelState::tab_index(self.panel.tab));
        self.panel.search_focus = true;
        self.panel.query_cursor = self.panel.query.len();
        self.panel.query_anchor = self.panel.query_cursor;
        self.panel.query_history = glint::text_input::TextEditHistory::default();
        self.panel.search_select_all = false;
        self.panel.pressed = None;
        self.panel.hover = None;
        self.panel.tile_press = None;
        self.panel.ghost = None;
        result
    }

    pub fn close_panel(&mut self) {
        self.panel_search_drag = false;
        self.panel.open = false;
        self.panel.search_focus = false;
        self.panel.search_select_all = false;
        self.panel.pressed = None;
        self.panel.tile_press = None;
        if let Some(ghost) = self.panel.ghost.as_mut() {
            ghost.carried = false;
        }
    }

    pub fn open_desktop_menu(&mut self, anchor: (f32, f32), rows: Vec<DesktopRow>) {
        self.desktop_menu.open = true;
        self.desktop_menu.anchor = anchor;
        self.desktop_menu.rows = rows;
        self.desktop_menu.sync_menu();
        self.desktop_menu.lit = None;
        self.desktop_menu.pressed = None;
    }

    pub fn close_desktop_menu(&mut self) {
        self.desktop_menu.open = false;
        self.desktop_menu.lit = None;
        self.desktop_menu.pressed = None;
    }

    /// Queues a desktop-menu choice the way Lucid does: the cards fade
    /// first (durQuick + 20ms), then the action runs. A second choice
    /// before the fade flushes the first at once (`chooseLater`).
    pub(super) fn queue_desktop_action(&mut self, id: String) {
        if let Some((old, _)) = self.pending_desktop.replace((id, 140.0)) {
            self.pending_desktop_ready.push_back(old);
        }
    }

    pub(super) fn commit_text(&mut self, board: &mut WidgetBoard, result: &mut RouteResult) {
        let Some((uid, text)) = self.text_edit.take() else {
            return;
        };
        self.text_kind = TextFieldKind::GithubUser;
        self.text_press = false;
        self.text_drag = false;
        self.text_edit_cursor = 0;
        self.text_edit_anchor = 0;
        self.text_edit_history = glint::text_input::TextEditHistory::default();
        let user = text.trim().to_string();
        if !user.is_empty() && board.set_option(&uid, "user", &user) {
            result.board_changed = true;
            let committed = board
                .instance(&uid)
                .map(|inst| inst.opts.user.clone())
                .unwrap_or(user);
            result
                .actions
                .push(UiAction::GithubUserCommitted(committed));
        }
        self.edit.configure(None);
    }

    /// Ends the live field edit without saving (discard).
    pub(super) fn end_text(&mut self) {
        if self.text_edit.take().is_some() {
            self.text_press = false;
            self.text_drag = false;
            self.text_kind = TextFieldKind::GithubUser;
            self.text_edit_cursor = 0;
            self.text_edit_anchor = 0;
            self.text_edit_history = glint::text_input::TextEditHistory::default();
            self.text_edit_history = glint::text_input::TextEditHistory::default();
            self.edit.configure(None);
        }
    }

    /// Clicking away discards the typed name (Lucid clears `editUid`).
    pub(super) fn cancel_text(&mut self) {
        self.end_text();
    }

    pub(super) fn field_action(&self) -> WidgetAction {
        match self.text_kind {
            TextFieldKind::GithubUser => WidgetAction::GithubEditUser,
            TextFieldKind::Notes => WidgetAction::NotesEdit,
            TextFieldKind::TodoAdd => WidgetAction::TodoAdd,
        }
    }

    /// Saves the Notes buffer now (per keystroke; Lucid debounces 500ms).
    pub(super) fn commit_notes_keystroke(
        &mut self,
        board: &mut WidgetBoard,
        result: &mut RouteResult,
    ) {
        let Some((uid, text)) = self.text_edit.clone() else {
            return;
        };
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|dur| dur.as_millis())
            .unwrap_or(0);
        let mut changed = board.set_option(&uid, "text", &text);
        changed |= board.set_option(&uid, "edited", &now_ms.to_string());
        result.board_changed |= changed;
    }

    /// Todo adder Enter: appends the trimmed draft, clears it, stays open.
    pub(super) fn add_todo_draft(&mut self, board: &mut WidgetBoard, result: &mut RouteResult) {
        let Some((uid, draft)) = self.text_edit.clone() else {
            return;
        };
        let text = draft.trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some(inst) = board.instance(&uid).cloned() else {
            return;
        };
        if inst.opts.todo_items.len() >= MAX_TODO_ITEMS {
            return;
        }
        let mut next = inst.opts.todo_items.clone();
        next.push(TodoItem {
            text: text.chars().take(MAX_TODO_TEXT).collect(),
            done: false,
        });
        let encoded = todo_items_to_opt(&next);
        if board.set_option(&uid, "items", &encoded) {
            result.board_changed = true;
            if let Some((_, buffer)) = self.text_edit.as_mut() {
                buffer.clear();
            }
            self.text_edit_cursor = 0;
            self.text_edit_anchor = 0;
            self.text_edit_history = glint::text_input::TextEditHistory::default();
        }
    }

    /// Press outside the live field, per Lucid field: GitHub discards,
    /// Notes keeps what was typed, Todo keeps its session on card presses
    /// (and drops the draft on bare-desktop presses).
    pub(super) fn text_press_outside(
        &mut self,
        board: &mut WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        result: &mut RouteResult,
    ) {
        match self.text_kind {
            TextFieldKind::GithubUser => self.cancel_text(),
            TextFieldKind::Notes => {
                self.commit_notes_keystroke(board, result);
                self.end_text();
            }
            TextFieldKind::TodoAdd => {
                let on_card = self.context_target(x, y).is_some()
                    || !matches!(self.edit.hit_test(board, x, y, w, h, 1.0), EditHit::Empty);
                if !on_card {
                    self.cancel_text();
                }
            }
        }
    }

    pub(super) fn focus_text(&mut self, uid: String, initial: String) {
        self.focus_field(TextFieldKind::GithubUser, uid, initial);
    }

    pub(super) fn focus_field(&mut self, kind: TextFieldKind, uid: String, initial: String) {
        self.text_kind = kind;
        self.text_drag = false;
        self.text_edit_cursor = initial.len();
        self.text_edit_anchor = self.text_edit_cursor;
        self.text_edit_history = glint::text_input::TextEditHistory::default();
        self.text_edit = Some((uid.clone(), initial));
        self.edit.configure(Some(&uid));
    }

    pub(super) fn badge_at(
        &self,
        board: &WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> Option<String> {
        if !self.panel.open {
            return None;
        }
        for layout in board.layouts(w, h, 1.0).iter().rev() {
            let (bx, by, size) = remove_badge_rect(layout.x, layout.y);
            if x >= bx && x <= bx + size && y >= by && y <= by + size {
                return Some(layout.uid.clone());
            }
        }
        None
    }

    pub(super) fn toolbar_at(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        can_undo: bool,
        changed: bool,
    ) -> Option<ToolbarTool> {
        let layout = toolbar_layout(
            w,
            h,
            self.scale(),
            self.bar_bottom,
            self.top_clear,
            self.bottom_clear,
            can_undo,
            changed,
        );
        layout
            .tools
            .iter()
            .zip(&layout.disabled)
            .find(|((_, rect), _)| rect.contains(x, y))
            .map(|((tool, _), _)| *tool)
    }

    pub(super) fn board_changed_since(&self, board: &WidgetBoard, drag: &PressDrag) -> bool {
        match board.instance(&drag.uid) {
            Some(inst) => {
                inst.wx != drag.home_wx
                    || inst.wy != drag.home_wy
                    || inst.bw != drag.home_bw
                    || inst.bh != drag.home_bh
            }
            None => true,
        }
    }

    pub(super) fn restore_stashed(&mut self, board: &mut WidgetBoard, uid: &str) {
        let Some(inst) = board.instance(uid).cloned() else {
            return;
        };
        let Some(index) = board.stash.iter().position(|entry| {
            entry
                .get("type")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|kind| kind == inst.kind.as_str())
        }) else {
            return;
        };
        let entry = board.stash[index].clone();
        let opts = entry.get("opts").cloned().unwrap_or_default();
        let mut used = false;
        for key in ["user", "text", "items"] {
            let Some(value) = opts.get(key).cloned() else {
                continue;
            };
            let text = match &value {
                serde_json::Value::String(text) => text.clone(),
                serde_json::Value::Bool(flag) => flag.to_string(),
                serde_json::Value::Number(number) => number.to_string(),
                other => serde_json::to_string(other).unwrap_or_default(),
            };
            if board.set_option(uid, key, &text) {
                used = true;
            }
        }
        if used {
            board.stash.remove(index);
        }
    }

    pub(super) fn add_card(
        &mut self,
        board: &mut WidgetBoard,
        kind: WidgetKind,
        variant: &str,
        screen_x: f32,
        screen_y: f32,
        w: f32,
        h: f32,
    ) -> Option<String> {
        self.sync_edit_screen(w, h, "");
        let uid = self
            .edit
            .add_widget(board, kind, variant, screen_x, screen_y, "")?;
        self.restore_stashed(board, &uid);
        Some(uid)
    }

    pub(super) fn execute_menu_hit(
        &mut self,
        board: &mut WidgetBoard,
        hit: MenuHit,
        w: f32,
        h: f32,
        primary: &str,
    ) -> RouteResult {
        let mut result = RouteResult {
            consumed: true,
            ..Default::default()
        };
        let Some(menu) = self.menu.clone() else {
            return result;
        };
        let uid = menu.uid.clone();
        let before = board.clone();
        let mut changed = false;
        let mut undo = false;
        match hit {
            MenuHit::Close => {
                self.close_menu();
            }
            MenuHit::Lock => {
                if board.toggle_pinned(&uid) {
                    changed = true;
                    undo = true;
                    let locked_now = board
                        .instance(&uid)
                        .is_some_and(|inst| inst.pinned || self.edit.lock_all);
                    if locked_now {
                        self.edit.set_selected(&uid, false);
                        if self.edit.selected.as_deref() == Some(uid.as_str()) {
                            self.edit.select(None);
                        }
                    }
                }
            }
            MenuHit::Variant(id) => {
                changed = board.set_variant(&uid, &id);
                undo = changed;
            }
            MenuHit::Tone(tone) => {
                changed = board.set_option(&uid, "tone", tone.as_str());
                undo = changed;
            }
            MenuHit::Zoom(zoom) => {
                changed = board.set_zoom(&uid, zoom);
                undo = changed;
            }
            MenuHit::FullWidth => {
                self.sync_edit_screen(w, h, primary);
                changed = self.edit.fill_width(board, &uid);
                undo = changed;
            }
            MenuHit::ResetSize => {
                changed = board.reset_size(&uid);
                undo = changed;
            }
            MenuHit::Bool(key) => {
                let current = board
                    .instance(&uid)
                    .and_then(|inst| inst.option_value(&key));
                let next = !matches!(current, Some(OptionValue::Bool(true)));
                changed = board.set_option(&uid, &key, &next.to_string());
                undo = changed;
            }
            MenuHit::Choice(key, value) => {
                changed = board.set_option(&uid, &key, &value);
                undo = changed;
            }
            MenuHit::Screen(name) => {
                changed = board.set_screen_name(&uid, &name);
                undo = changed;
            }
            MenuHit::Duplicate => {
                if board.instances.len() < MAX_WIDGETS {
                    if let Some(inst) = board.instance(&uid).cloned() {
                        let (fw, fh) = inst.kind.fresh_size(&inst.variant, board.laid_scale);
                        let ss = if inst.kind.is_resizable_variant(&inst.variant) {
                            1.0
                        } else {
                            board.laid_scale
                        };
                        let (bx, by) = free_spot(
                            board,
                            fw * ss,
                            fh * ss,
                            w,
                            h,
                            self.top_clear,
                            self.bottom_clear,
                            None,
                        );
                        let fit = screen_fit_scale(w, h);
                        if let Some(new_uid) =
                            self.add_card(board, inst.kind, &inst.variant, bx * fit, by * fit, w, h)
                        {
                            changed = true;
                            undo = true;
                            self.flash_spot(new_uid);
                        }
                    }
                }
                self.close_menu();
            }
            MenuHit::Remove => {
                if self.edit.remove_widget(board, &uid) {
                    changed = true;
                    undo = true;
                }
                self.close_menu();
            }
        }
        if changed {
            if undo {
                self.edit.record_undo(&before);
            }
            Self::edited(board);
            result.board_changed = true;
        }
        result
    }

    pub(super) fn execute_panel_hit(
        &mut self,
        board: &mut WidgetBoard,
        hit: PanelHit,
        w: f32,
        h: f32,
        primary: &str,
    ) -> RouteResult {
        let mut result = RouteResult {
            consumed: true,
            ..Default::default()
        };
        let before = board.clone();
        match hit {
            PanelHit::Scrollbar => {
                // Drag already moved the scroll; release is a no-op.
                self.panel.pressed = None;
            }
            PanelHit::Close | PanelHit::Done => {
                self.close_panel();
            }
            PanelHit::Search => {
                self.panel.search_focus = true;
                self.panel.query_cursor = self.panel.query.len();
                self.panel.query_anchor = self.panel.query_cursor;
                self.panel.search_select_all = false;
                self.panel.pressed = None;
            }
            PanelHit::Tab(tab) => {
                self.panel.switch_tab(tab);
                self.panel.pressed = None;
            }
            PanelHit::Chip(id) => {
                let picked = if id == "all" {
                    None
                } else {
                    WidgetKind::parse(&id)
                };
                let next = if self.panel.category == picked && picked.is_some() {
                    None
                } else {
                    picked
                };
                self.panel.begin_chip_transition(next);
                self.panel.category = next;
                self.panel.pressed = None;
            }
            PanelHit::Tile(kind, variant) => {
                let (fw, fh) = kind.fresh_size(&variant, board.laid_scale);
                let ss = if kind.is_resizable_variant(&variant) {
                    1.0
                } else {
                    board.laid_scale
                };
                let layout = panel_layout(&self.panel, board, w, h, self.scale(), primary);
                let avoid = (
                    layout.sheet.x,
                    layout.sheet.y,
                    layout.sheet.w,
                    layout.sheet.h,
                );
                let (bx, by) = free_spot(
                    board,
                    fw * ss,
                    fh * ss,
                    w,
                    h,
                    self.top_clear,
                    self.bottom_clear,
                    Some(avoid),
                );
                let fit = screen_fit_scale(w, h);
                if let Some(new_uid) =
                    self.add_card(board, kind, &variant, bx * fit, by * fit, w, h)
                {
                    Self::edited(board);
                    self.edit.record_undo(&before);
                    self.flash_spot(new_uid);
                    result.board_changed = true;
                }
                self.panel.pressed = None;
            }
            PanelHit::Row(uid) => {
                let already = self.menu_uid() == Some(uid.as_str());
                if !already {
                    if let Some(layout) = WidgetEditState::layout_screen(board, &uid, w, h) {
                        let anchor = (layout.x + layout.w * 0.5, layout.y + layout.h * 0.5);
                        let opened = self.open_menu(board, &uid, anchor);
                        result.board_changed |= opened.board_changed;
                    }
                }
                self.panel.pressed = None;
            }
            PanelHit::RowLock(uid) => {
                if board.toggle_pinned(&uid) {
                    Self::edited(board);
                    self.edit.record_undo(&before);
                    result.board_changed = true;
                }
                self.panel.pressed = None;
            }
            PanelHit::RowRemove(uid) => {
                if self.edit.remove_widget(board, &uid) {
                    Self::edited(board);
                    self.edit.record_undo(&before);
                    result.board_changed = true;
                }
                self.panel.pressed = None;
            }
            PanelHit::Behavior(key) => {
                let index = [
                    "widgetsSnap",
                    "widgetsPinAll",
                    "widgetsAbove",
                    "widgetsHideFullscreen",
                ]
                .iter()
                .position(|candidate| *candidate == key.as_str());
                if let Some(index) = index {
                    self.behaviors[index] = !self.behaviors[index];
                    match index {
                        0 => self.edit.set_snap_enabled(self.behaviors[0]),
                        1 => self.edit.set_lock_all(self.behaviors[1]),
                        _ => {}
                    }
                    result.actions.push(UiAction::BehaviorToggle(
                        [
                            "widgetsSnap",
                            "widgetsPinAll",
                            "widgetsAbove",
                            "widgetsHideFullscreen",
                        ][index],
                    ));
                }
                self.panel.pressed = None;
            }
            PanelHit::RemoveAll => {
                if self.panel.clear_armed {
                    self.panel.clear_armed = false;
                    if board.preset.is_empty()
                        && board
                            .instances
                            .iter()
                            .any(|inst| inst.screen_name.is_empty() || inst.screen_name == primary)
                    {
                        board.last = snapshot_cards(board, primary);
                    }
                    let uids: Vec<String> = board
                        .instances
                        .iter()
                        .filter(|inst| inst.screen_name.is_empty() || inst.screen_name == primary)
                        .map(|inst| inst.uid.clone())
                        .collect();
                    let mut changed = false;
                    for uid in &uids {
                        changed |= self.edit.remove_widget(board, uid);
                    }
                    if changed {
                        Self::edited(board);
                        self.edit.record_undo(&before);
                        result.board_changed = true;
                    }
                } else {
                    self.panel.clear_armed = true;
                    self.panel.clear_timer = 3.0;
                }
                self.panel.pressed = None;
            }
            PanelHit::Settings => {
                self.close_panel();
                result.actions.push(UiAction::OpenSettings("widgets"));
            }
            PanelHit::LayoutSave => {
                let cards = snapshot_cards(board, primary);
                if !cards.is_empty() {
                    let name = if self.panel.query.is_empty() {
                        format!("Layout {}", board.saved.len() + 1)
                    } else {
                        self.panel.query.clone()
                    };
                    let mut n = board.saved.len() + 1;
                    let id = loop {
                        let candidate = format!("layout-{n}");
                        if !board.saved.iter().any(|entry| {
                            entry.get("id").and_then(serde_json::Value::as_str)
                                == Some(candidate.as_str())
                        }) {
                            break candidate;
                        }
                        n += 1;
                    };
                    let saved_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|dur| dur.as_millis() as i64)
                        .unwrap_or(0);
                    board
                        .saved
                        .push(make_user_preset(&id, &name, saved_ms, cards));
                    self.edit.record_undo(&before);
                    result.board_changed = true;
                }
                self.panel.pressed = None;
            }
            PanelHit::LayoutLast => {
                let cards = preset_cards(&board.last.clone());
                self.apply_preset(board, &cards, "", w, h, primary, &before, &mut result);
                self.panel.pressed = None;
            }
            PanelHit::LayoutPreset(id) => {
                if let Some(preset) = builtin_preset(&id) {
                    let converted: Vec<_> = preset
                        .cards
                        .iter()
                        .map(|card| super::super::desktop::PresetCard {
                            kind: card.kind,
                            variant: card.variant.to_string(),
                            wx: card.x,
                            wy: card.y,
                            bw: card.w,
                            bh: card.h,
                            zoom: card.zoom,
                            pinned: card.pinned,
                            opts: serde_json::Value::Object(Default::default()),
                            stretch: card.stretch,
                        })
                        .collect();
                    self.apply_preset(
                        board,
                        &converted,
                        preset.id,
                        w,
                        h,
                        primary,
                        &before,
                        &mut result,
                    );
                } else if let Some(entry) = board
                    .saved
                    .iter()
                    .find(|entry| {
                        entry.get("id").and_then(serde_json::Value::as_str) == Some(id.as_str())
                    })
                    .cloned()
                {
                    let entries = entry
                        .get("cards")
                        .and_then(serde_json::Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let cards = preset_cards(&entries);
                    self.apply_preset(board, &cards, &id, w, h, primary, &before, &mut result);
                }
                self.panel.pressed = None;
            }
            PanelHit::LayoutDelete(id) => {
                let name = board
                    .saved
                    .iter()
                    .find(|entry| {
                        entry.get("id").and_then(serde_json::Value::as_str) == Some(id.as_str())
                    })
                    .and_then(|entry| entry.get("name").and_then(serde_json::Value::as_str))
                    .unwrap_or("layout")
                    .to_string();
                self.panel.doomed = Some((id, name));
                self.panel.pressed = None;
            }
            PanelHit::LayoutDeleteKeep => {
                self.panel.doomed = None;
                self.panel.pressed = None;
            }
            PanelHit::LayoutDeleteDrop => {
                if let Some((id, _)) = self.panel.doomed.take() {
                    let before_len = board.saved.len();
                    board.saved.retain(|entry| {
                        entry.get("id").and_then(serde_json::Value::as_str) != Some(id.as_str())
                    });
                    if board.saved.len() != before_len {
                        self.edit.record_undo(&before);
                        result.board_changed = true;
                    }
                }
                self.panel.pressed = None;
            }
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_preset(
        &mut self,
        board: &mut WidgetBoard,
        cards: &[super::super::desktop::PresetCard],
        preset_id: &str,
        w: f32,
        h: f32,
        primary: &str,
        before: &WidgetBoard,
        result: &mut RouteResult,
    ) {
        if board.preset.is_empty()
            && board
                .instances
                .iter()
                .any(|inst| inst.screen_name.is_empty() || inst.screen_name == primary)
        {
            board.last = snapshot_cards(board, primary);
        }
        let fit = screen_fit_scale(w, h);
        let board_w = w / if fit.is_finite() && fit > 0.0 {
            fit
        } else {
            1.0
        };
        let placed = apply_layout(board, cards, primary, board_w);
        board.preset = preset_id.to_string();
        if placed > 0 {
            self.edit.record_undo(before);
            result.board_changed = true;
        }
        self.edit
            .selection
            .retain(|uid| board.instance(uid).is_some());
        if self
            .edit
            .selected
            .clone()
            .is_some_and(|uid| board.instance(&uid).is_none())
        {
            self.edit.select(None);
        }
        if self
            .menu_uid()
            .is_some_and(|uid| board.instance(uid).is_none())
        {
            self.close_menu();
        }
    }

    pub(super) fn undo_desktop_edit(&mut self, board: &mut WidgetBoard, result: &mut RouteResult) {
        if self.surface_undo_at > self.edit.last_undo_at() {
            result.actions.push(UiAction::SurfaceUndo);
        } else if self.edit.undo(board) {
            result.board_changed = true;
        }
    }

    pub(super) fn execute_toolbar(
        &mut self,
        board: &mut WidgetBoard,
        tool: ToolbarTool,
        w: f32,
        h: f32,
        primary: &str,
    ) -> RouteResult {
        let mut result = RouteResult {
            consumed: true,
            ..Default::default()
        };
        match tool {
            ToolbarTool::Bar | ToolbarTool::Dock => {
                let page = if tool == ToolbarTool::Bar {
                    "bar"
                } else {
                    "dock"
                };
                self.close_panel();
                result.actions.push(UiAction::SurfaceOptions(page));
            }
            ToolbarTool::Widgets => {
                let opened = self.open_panel(board, w, h, primary);
                result.board_changed |= opened.board_changed;
                result.actions.extend(opened.actions);
            }
            ToolbarTool::Wallpaper => {
                result.actions.push(UiAction::LauncherQuery(">wallpaper"));
            }
            ToolbarTool::Undo => self.undo_desktop_edit(board, &mut result),
            ToolbarTool::Revert => {
                if self.surface_changed {
                    result.actions.push(UiAction::SurfaceRevert);
                }
                if self.edit.revert(board) {
                    result.board_changed = true;
                }
            }
            ToolbarTool::Done => {
                result.actions.push(UiAction::ExitImmersive);
            }
        }
        result
    }

    pub(super) fn panel_hit_at(
        &self,
        layout: &super::super::desktop::PanelLayout,
        x: f32,
        y: f32,
    ) -> Option<PanelHit> {
        if layout.close_btn.contains(x, y) {
            return Some(PanelHit::Close);
        }
        if layout.done_btn.contains(x, y) {
            return Some(PanelHit::Done);
        }
        if layout.settings_btn.contains(x, y) {
            return Some(PanelHit::Settings);
        }
        if layout.search.contains(x, y) {
            return Some(PanelHit::Search);
        }
        for (tab, rect) in &layout.tabs {
            if rect.contains(x, y) {
                return Some(PanelHit::Tab(*tab));
            }
        }
        if self.panel.tab == PanelTab::Layouts && self.panel.doomed.is_some() {
            if let Some(confirm) = layout.layout_confirm {
                if confirm.contains(x, y) {
                    let half = confirm.w * 0.5;
                    return Some(if x < confirm.x + half {
                        PanelHit::LayoutDeleteKeep
                    } else {
                        PanelHit::LayoutDeleteDrop
                    });
                }
            }
            return None;
        }
        if layout.content_h > layout.panes.h + 0.5 && layout.scrollbar.contains(x, y) {
            return Some(PanelHit::Scrollbar);
        }
        match self.panel.tab {
            PanelTab::Add => {
                for (id, rect) in &layout.chips {
                    if rect.contains(x, y) {
                        return Some(PanelHit::Chip(id.clone()));
                    }
                }
                for (kind, variant, rect) in &layout.tiles {
                    if rect.contains(x, y) {
                        return Some(PanelHit::Tile(*kind, variant.clone()));
                    }
                }
            }
            PanelTab::Placed => {
                if layout.remove_all.is_some_and(|rect| rect.contains(x, y)) {
                    return Some(PanelHit::RemoveAll);
                }
                for (uid, row, lock, remove) in &layout.rows {
                    if lock.contains(x, y) {
                        return Some(PanelHit::RowLock(uid.clone()));
                    }
                    if remove.contains(x, y) {
                        return Some(PanelHit::RowRemove(uid.clone()));
                    }
                    if row.contains(x, y) {
                        return Some(PanelHit::Row(uid.clone()));
                    }
                }
                for (key, row, _) in &layout.behaviors {
                    if row.contains(x, y) {
                        return Some(PanelHit::Behavior(key.clone()));
                    }
                }
            }
            PanelTab::Layouts => {
                if layout.layout_save.is_some_and(|rect| rect.contains(x, y)) {
                    return Some(PanelHit::LayoutSave);
                }
                if layout.layout_last.is_some_and(|rect| rect.contains(x, y)) {
                    return Some(PanelHit::LayoutLast);
                }
                let del = self.dp(32.0);
                for (id, rect) in &layout.layouts {
                    if builtin_preset(id).is_none()
                        && x >= rect.right() - del
                        && x <= rect.right()
                        && y >= rect.y
                        && y <= rect.y + del
                    {
                        return Some(PanelHit::LayoutDelete(id.clone()));
                    }
                    if rect.contains(x, y) {
                        return Some(PanelHit::LayoutPreset(id.clone()));
                    }
                }
            }
        }
        None
    }

    pub(super) fn menu_layout_for(
        &self,
        board: &WidgetBoard,
        w: f32,
        h: f32,
        screens: &[String],
        primary: &str,
    ) -> Option<super::super::desktop::MenuLayout> {
        let menu = self.menu.as_ref()?;
        let inst = board.instance(&menu.uid)?;
        Some(menu_layout(
            inst,
            menu.anchor,
            w,
            h,
            self.scale(),
            screens,
            primary,
            menu.reveal.value,
            menu.scroll,
        ))
    }

    /// Keyboard navigation for the options sheet: moves the lit target
    /// (shared with pointer hover, so paint highlights it) and reveals it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn menu_move(
        &mut self,
        board: &WidgetBoard,
        w: f32,
        h: f32,
        screens: &[String],
        primary: &str,
        dir: i32,
    ) {
        self.menu_edge(board, w, h, screens, primary, MoveEdge::Step(dir));
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn menu_home(
        &mut self,
        board: &WidgetBoard,
        w: f32,
        h: f32,
        screens: &[String],
        primary: &str,
    ) {
        self.menu_edge(board, w, h, screens, primary, MoveEdge::First);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn menu_end(
        &mut self,
        board: &WidgetBoard,
        w: f32,
        h: f32,
        screens: &[String],
        primary: &str,
    ) {
        self.menu_edge(board, w, h, screens, primary, MoveEdge::Last);
    }

    #[allow(clippy::too_many_arguments)]
    fn menu_edge(
        &mut self,
        board: &WidgetBoard,
        w: f32,
        h: f32,
        screens: &[String],
        primary: &str,
        edge: MoveEdge,
    ) {
        let Some(layout) = self.menu_layout_for(board, w, h, screens, primary) else {
            return;
        };
        let hits = super::super::desktop::menu_hits(&layout);
        if hits.is_empty() {
            return;
        }
        let full = board.instances.len() >= MAX_WIDGETS;
        let usable = |hit: &MenuHit| !(full && *hit == MenuHit::Duplicate);
        let n = hits.len() as i64;
        let current = self
            .menu
            .as_ref()
            .and_then(|menu| menu.hover.clone())
            .and_then(|hover| hits.iter().position(|(hit, _)| *hit == hover));
        let target: Option<usize> = match edge {
            MoveEdge::First => (0..hits.len()).find(|i| usable(&hits[*i].0)),
            MoveEdge::Last => (0..hits.len()).rev().find(|i| usable(&hits[*i].0)),
            MoveEdge::Step(dir) => {
                let start: i64 = match current {
                    Some(at) => at as i64,
                    None => {
                        if dir < 0 {
                            0
                        } else {
                            n - 1
                        }
                    }
                };
                (1..=n)
                    .map(|k| (start + dir as i64 * k).rem_euclid(n) as usize)
                    .find(|i| usable(&hits[*i].0))
            }
        };
        let Some(index) = target else {
            return;
        };
        let (hit, rect) = hits[index].clone();
        let max_scroll = (layout.content_h - layout.visible_h).max(0.0);
        if let Some(menu) = self.menu.as_mut() {
            let cur = menu.scroll.clamp(0.0, max_scroll);
            let top = layout.card.y + layout.pad;
            let bottom = layout.card.bottom() - layout.pad;
            let mut scroll = cur;
            if rect.y < top {
                scroll = cur - (top - rect.y);
            } else if rect.bottom() > bottom {
                scroll = cur + (rect.bottom() - bottom);
            }
            menu.scroll = scroll.clamp(0.0, max_scroll);
            menu.hover = Some(hit);
        }
    }

    /// Discards any live text edit (used when immersive edit finishes).
    pub fn cancel_text_now(&mut self) -> RouteResult {
        self.cancel_text();
        RouteResult::default()
    }
}
