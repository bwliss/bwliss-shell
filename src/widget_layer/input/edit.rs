// SPDX-License-Identifier: LicenseRef-Unknown
//! Immersive edit-mode state, selection and widget mutation glue.

use super::*;

impl WidgetInput {

    // ------------------------------------------------------------------
    // Lucid edit mode glue (additive; wayland enables and routes pointers)
    // ------------------------------------------------------------------

    pub fn edit_state(&self) -> &WidgetEditState {
        &self.edit
    }


    pub fn edit_state_mut(&mut self) -> &mut WidgetEditState {
        &mut self.edit
    }


    pub fn edit_active(&self) -> bool {
        self.edit.is_active()
    }


    pub fn enable_edit_mode(&mut self, board: &WidgetBoard, screen_w: f32, screen_h: f32) {
        self.edit.enter(board, screen_w, screen_h);
        self.cancel();
        self.hover = None;
        self.hover_widget = None;
    }


    pub fn disable_edit_mode(&mut self, _board: &mut WidgetBoard) -> bool {
        self.edit.exit()
    }


    pub fn set_edit_mode(
        &mut self,
        active: bool,
        board: &mut WidgetBoard,
        screen_w: f32,
        screen_h: f32,
    ) -> bool {
        if active {
            self.enable_edit_mode(board, screen_w, screen_h);
            true
        } else {
            self.disable_edit_mode(board)
        }
    }


    pub fn edit_select(&mut self, board: &mut WidgetBoard, uid: Option<&str>) -> bool {
        let valid = uid.filter(|uid| board.instance(uid).is_some());
        if let Some(uid) = valid {
            if let Some(inst) = board.instance(uid) {
                if inst.pinned || self.edit.lock_all {
                    return self.edit.select(None);
                }
            }
        }
        self.edit.select(valid)
    }


    pub fn edit_configure(&mut self, uid: Option<&str>) -> bool {
        self.edit.configure(uid)
    }


    pub fn edit_hit(
        &self,
        board: &WidgetBoard,
        x: f32,
        y: f32,
        screen_w: f32,
        screen_h: f32,
    ) -> EditHit {
        self.edit.hit_test(board, x, y, screen_w, screen_h, 1.0)
    }


    pub fn edit_press(
        &mut self,
        board: &mut WidgetBoard,
        x: f32,
        y: f32,
        screen_w: f32,
        screen_h: f32,
    ) -> EditHit {
        self.edit
            .begin_pointer(board, x, y, screen_w, screen_h, 1.0)
    }


    pub fn edit_motion(&mut self, board: &mut WidgetBoard, x: f32, y: f32) -> bool {
        self.edit.pointer_motion(board, x, y)
    }


    pub fn edit_release(&mut self, board: &WidgetBoard) -> bool {
        self.edit.pointer_release(board)
    }


    pub fn edit_add_widget(
        &mut self,
        board: &mut WidgetBoard,
        kind: WidgetKind,
        variant: &str,
        x: f32,
        y: f32,
        screen_name: &str,
    ) -> Option<String> {
        self.edit
            .add_widget(board, kind, variant, x, y, screen_name)
    }


    pub fn edit_remove_widget(&mut self, board: &mut WidgetBoard, uid: &str) -> bool {
        self.edit.remove_widget(board, uid)
    }


    pub fn edit_set_variant(&mut self, board: &mut WidgetBoard, uid: &str, variant: &str) -> bool {
        board.set_variant(uid, variant)
    }


    pub fn edit_set_zoom(&mut self, board: &mut WidgetBoard, uid: &str, zoom: f32) -> bool {
        board.set_zoom(uid, zoom)
    }


    pub fn edit_set_pinned(&mut self, board: &mut WidgetBoard, uid: &str, pinned: bool) -> bool {
        board.set_pinned(uid, pinned)
    }


    pub fn edit_set_option(
        &mut self,
        board: &mut WidgetBoard,
        uid: &str,
        key: &str,
        value: &str,
    ) -> bool {
        board.set_option(uid, key, value)
    }


    pub fn edit_save(&mut self, board: &WidgetBoard) -> Result<PathBuf, String> {
        self.edit.save(board)
    }


    pub fn edit_save_to(
        &mut self,
        board: &WidgetBoard,
        path: &std::path::Path,
    ) -> Result<(), String> {
        self.edit.save_to(board, path)
    }


    pub fn edit_toggle_snap(&mut self) -> bool {
        let next = !self.edit.snap_enabled;
        self.edit.set_snap_enabled(next);
        true
    }


    pub fn edit_toggle_lock_all(&mut self) -> bool {
        let next = !self.edit.lock_all;
        self.edit.set_lock_all(next);
        true
    }


    pub fn edit_revert(&mut self, board: &mut WidgetBoard) -> bool {
        self.edit.revert(board)
    }


    pub fn edit_guides(&self) -> Option<(Option<f32>, Option<f32>)> {
        if !self.edit.is_active() {
            return None;
        }
        (self.edit.guide_x.is_some() || self.edit.guide_y.is_some())
            .then_some((self.edit.guide_x, self.edit.guide_y))
    }

    pub(super) fn sync_edit_screen(&mut self, w: f32, h: f32, primary: &str) {
        self.edit.screen_w = w;
        self.edit.screen_h = h;
        self.edit.set_screen_name(primary);
    }

    /// Records the surface size for fullscreen input-region geometry
    /// without routing through a pointer/key event (the glue calls
    /// this at build time so the desktop-field grab has correct
    /// dimensions from the first frame).
    pub fn set_screen_size(&mut self, w: f32, h: f32, primary: &str) {
        self.sync_edit_screen(w, h, primary);
    }


    pub(super) fn edited(board: &mut WidgetBoard) {
        board.preset.clear();
    }


    pub(super) fn flash_spot(&mut self, uid: String) {
        self.spot_uid = Some(uid);
        self.spot_timer = 1.1;
        self.spot_row = None;
    }
}
