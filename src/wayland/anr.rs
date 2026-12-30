// SPDX-License-Identifier: MPL-2.0
//! Layer-shell overlay and input handling for window-attached unresponsive prompts.

use super::*;
use crate::anr_ui::{build_anr_scene, AnrHit, AnrPromptData};

pub(super) fn display_app_name(app_id: &str, title: &str) -> String {
    if !app_id.trim().is_empty() {
        app_id.trim().rsplit('.').next().unwrap_or(app_id).to_owned()
    } else if !title.trim().is_empty() {
        title.trim().to_owned()
    } else {
        "Application".to_owned()
    }
}

impl App {
    pub(super) fn handle_atomical_anr_clients(&mut self, entries: Vec<AnrPromptData>) {
        if !part::owns(Part::Overlays) {
            return;
        }
        let changed = self.anr_state.sync(entries);
        if changed {
            if self.anr_state.has_open() && self.anr_surface.is_none() {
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
            .set_keyboard_interactivity(KeyboardInteractivity::None);
        if let Ok(region) = Region::new(&self.compositor_state) {
            surface
                .layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }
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

    fn update_anr_input_region(&self) {
        let Some(surface) = self.anr_surface.as_ref() else {
            return;
        };
        if let Ok(region) = Region::new(&self.compositor_state) {
            for (x, y, w, h) in self.anr_state.input_rects() {
                region.add(x, y, w, h);
            }
            surface
                .layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
            surface.layer.wl_surface().commit();
        }
    }

    pub(super) fn anr_trigger(&mut self, client_id: u64, action: AnrHit) {
        match action {
            AnrHit::Wait => {
                let _ = self.send_shm_command(atomical::ShmCommand::anr_wait_client(client_id));
                self.anr_state.dismiss(client_id);
                self.dirty_anr = true;
            }
            AnrHit::ForceQuit => {
                let _ = self.send_shm_command(atomical::ShmCommand::kill_client(client_id));
                self.anr_state.dismiss(client_id);
                self.dirty_anr = true;
            }
            AnrHit::Card => {}
        }
    }

    pub(super) fn anr_key(&mut self, event: &KeyEvent) {
        let Some((px, py)) = self.last_pointer else {
            return;
        };
        let Some((client_id, _)) = self.anr_state.hit_test(px as f32, py as f32) else {
            return;
        };
        match event.keysym {
            Keysym::Escape | Keysym::w | Keysym::W => self.anr_trigger(client_id, AnrHit::Wait),
            Keysym::Return | Keysym::KP_Enter => {
                if let Some(focused) = self.anr_state.card_mut(client_id).map(|c| c.focused) {
                    self.anr_trigger(client_id, focused);
                }
            }
            Keysym::Tab | Keysym::ISO_Left_Tab | Keysym::Left | Keysym::Right => {
                if let Some(card) = self.anr_state.card_mut(client_id) {
                    card.focused = match card.focused {
                        AnrHit::Wait => AnrHit::ForceQuit,
                        _ => AnrHit::Wait,
                    };
                    self.dirty_anr = true;
                }
            }
            _ => {}
        }
    }

    pub(super) fn anr_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let (px, py) = (position.0 as f32, position.1 as f32);
        let hit = self.anr_state.hit_test(px, py);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                let mut changed = false;
                for card in &mut self.anr_state.cards {
                    let next = match hit {
                        Some((id, h)) if id == card.data.client_id && matches!(h, AnrHit::Wait | AnrHit::ForceQuit) => {
                            Some(h)
                        }
                        _ => None,
                    };
                    if next != card.hover {
                        card.hover = next;
                        if let Some(h) = next {
                            card.focused = h;
                        }
                        changed = true;
                    }
                }
                if changed {
                    self.dirty_anr = true;
                }
            }
            PointerEventKind::Leave { .. } => {
                let mut changed = false;
                for card in &mut self.anr_state.cards {
                    if card.hover.take().is_some() {
                        changed = true;
                    }
                }
                if changed {
                    self.dirty_anr = true;
                }
            }
            PointerEventKind::Press { button: BTN_LEFT, .. } => {
                self.anr_state.pressed = hit;
                if let Some((client_id, action)) = hit {
                    if let Some(card) = self.anr_state.card_mut(client_id) {
                        if action == AnrHit::Wait {
                            let r = card.wait_rect;
                            card.push_ripple(r, (px, py), r.h * 0.5);
                        } else if action == AnrHit::ForceQuit {
                            let r = card.quit_rect;
                            card.push_ripple(r, (px, py), r.h * 0.5);
                        }
                    }
                }
                self.dirty_anr = true;
            }
            PointerEventKind::Release { button: BTN_LEFT, .. } => {
                let pressed = self.anr_state.pressed.take();
                if let (Some((pid, phit)), Some((rid, rhit))) = (pressed, hit) {
                    if pid == rid && phit == rhit && matches!(rhit, AnrHit::Wait | AnrHit::ForceQuit) {
                        self.anr_trigger(rid, rhit);
                    }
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
        let dock_icons = &self.dock_icons;
        let palette = *self.motion.theme();
        let scene = build_anr_scene(
            &mut self.anr_state,
            width,
            height,
            &palette,
            &self.look,
            |d| {
                let key = d.app_id.to_ascii_lowercase();
                dock_icons
                    .get(&key)
                    .or_else(|| {
                        dock_icons
                            .iter()
                            .find(|(k, _)| {
                                k.eq_ignore_ascii_case(&d.app_id)
                                    || k.eq_ignore_ascii_case(&d.app_name)
                            })
                            .map(|(_, v)| v)
                    })
                    .and_then(|cached| cached.asset.clone())
            },
        );
        self.update_anr_input_region();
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
