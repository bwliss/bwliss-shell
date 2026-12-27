// SPDX-License-Identifier: MPL-2.0
//! Layer-shell overlay and input handling for the unresponsive-window prompt.

use super::*;
use crate::anr_ui::{build_anr_scene, AnrHit, AnrPromptData};

impl App {
    pub(super) fn handle_atomical_anr(&mut self, ev: &atomical::AnrEvent) {
        if ev.active == 0 {
            if self.anr_state.open {
                self.anr_state.dismiss();
                self.dirty_anr = true;
            }
            return;
        }
        let app_id = ev.app_id_str().to_owned();
        let title = ev.title_str().to_owned();
        let app_name = if !app_id.trim().is_empty() {
            app_id.trim().rsplit('.').next().unwrap_or(&app_id).to_owned()
        } else if !title.trim().is_empty() {
            title.trim().to_owned()
        } else {
            "Application".to_owned()
        };
        let data = AnrPromptData {
            client_id: ev.client_id,
            pid: ev.pid,
            elapsed_secs: ev.elapsed_secs,
            title,
            app_id,
            app_name,
        };
        let changed = self.anr_state.data.as_ref() != Some(&data) || !self.anr_state.open;
        if changed {
            self.anr_state.show(data);
            if self.anr_surface.is_none() {
                if let Err(err) = self.ensure_anr_surface() {
                    atomical::log_error!("Bwliss: could not create ANR prompt surface: {err}");
                    return;
                }
            }
            self.dirty_anr = true;
        }
    }

    pub(super) fn ensure_anr_surface(&mut self) -> Result<(), String> {
        if self.anr_surface.is_some() {
            return Ok(());
        }
        let surface = self.create_full_overlay_surface("bwliss-anr")?;
        surface
            .layer
            .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        surface.layer.commit();
        self.anr_surface = Some(surface);
        self.dirty_anr = true;
        Ok(())
    }

    pub(super) fn destroy_anr_surface(&mut self) {
        if let Some(surface) = self.anr_surface.take() {
            Self::destroy_full_overlay(surface);
        }
        self.dirty_anr = false;
    }

    pub(super) fn anr_trigger(&mut self, action: AnrHit) {
        let Some(client_id) = self.anr_state.data.as_ref().map(|d| d.client_id) else {
            self.anr_state.dismiss();
            self.dirty_anr = true;
            return;
        };
        match action {
            AnrHit::Wait | AnrHit::Backdrop => {
                let _ = self.send_shm_command(atomical::ShmCommand::anr_wait_client(client_id));
                self.anr_state.dismiss();
                self.dirty_anr = true;
            }
            AnrHit::ForceQuit => {
                let _ = self.send_shm_command(atomical::ShmCommand::kill_client(client_id));
                self.anr_state.dismiss();
                self.dirty_anr = true;
            }
            AnrHit::Card => {}
        }
    }

    pub(super) fn anr_key(&mut self, event: &KeyEvent) {
        if !self.anr_state.open {
            return;
        }
        match event.keysym {
            Keysym::Escape | Keysym::w | Keysym::W => self.anr_trigger(AnrHit::Wait),
            Keysym::Return | Keysym::KP_Enter => self.anr_trigger(self.anr_state.focused),
            Keysym::Tab | Keysym::ISO_Left_Tab | Keysym::Left | Keysym::Right => {
                self.anr_state.focused = match self.anr_state.focused {
                    AnrHit::Wait => AnrHit::ForceQuit,
                    _ => AnrHit::Wait,
                };
                self.dirty_anr = true;
            }
            _ => {}
        }
    }

    pub(super) fn anr_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let (px, py) = (position.0 as f32, position.1 as f32);
        let hit = self.anr_state.hit_test(px, py);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                let next = match hit {
                    AnrHit::Wait | AnrHit::ForceQuit => Some(hit),
                    _ => None,
                };
                if next != self.anr_state.hover {
                    self.anr_state.hover = next;
                    if let Some(h) = next {
                        self.anr_state.focused = h;
                    }
                    self.dirty_anr = true;
                }
            }
            PointerEventKind::Leave { .. } => {
                if self.anr_state.hover.take().is_some() {
                    self.dirty_anr = true;
                }
            }
            PointerEventKind::Press { button: BTN_LEFT, .. } => {
                self.anr_state.pressed = Some(hit);
                if hit == AnrHit::Wait {
                    let r = self.anr_state.wait_rect;
                    self.anr_state.push_ripple(r, (px, py), r.h * 0.5);
                } else if hit == AnrHit::ForceQuit {
                    let r = self.anr_state.quit_rect;
                    self.anr_state.push_ripple(r, (px, py), r.h * 0.5);
                }
                self.dirty_anr = true;
            }
            PointerEventKind::Release { button: BTN_LEFT, .. } => {
                let pressed = self.anr_state.pressed.take();
                if pressed == Some(hit) && matches!(hit, AnrHit::Wait | AnrHit::ForceQuit | AnrHit::Backdrop) {
                    self.anr_trigger(hit);
                }
                self.dirty_anr = true;
            }
            _ => {}
        }
    }

    pub(super) fn render_anr(&mut self) {
        let (configured, width, height) = match self.anr_surface.as_ref() {
            Some(s) => (s.configured, s.logical_w as f32, s.logical_h as f32),
            None => {
                self.dirty_anr = false;
                return;
            }
        };
        if !configured {
            return;
        }
        if !self.anr_state.is_visible() {
            self.destroy_anr_surface();
            return;
        }
        let icon = self.anr_state.data.as_ref().and_then(|d| {
            let key = d.app_id.to_ascii_lowercase();
            self.dock_icons
                .get(&key)
                .or_else(|| {
                    self.dock_icons
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(&d.app_id) || k.eq_ignore_ascii_case(&d.app_name))
                        .map(|(_, v)| v)
                })
                .and_then(|cached| cached.asset.clone())
        });
        let palette = *self.motion.theme();
        let scene = build_anr_scene(&mut self.anr_state, width, height, &palette, &self.look, icon.as_ref());
        let Some(target) = self.anr_surface.as_mut().and_then(|s| s.target.as_mut()) else {
            return;
        };
        match self.renderer.render(target, &scene) {
            Ok(RenderOutcome::Presented) => {
                self.dirty_anr = self.anr_state.animating();
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                atomical::log_error!("Bwliss: ANR prompt render failed: {err}");
                self.dirty_anr = false;
            }
        }
    }
}
