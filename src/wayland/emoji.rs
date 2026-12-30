// SPDX-License-Identifier: MPL-2.0
//! Standalone Wayland overlay surface, spring tab motion, and.

use super::*;
use crate::render::paint::{
    emoji_picker_hit, emoji_picker_layout, emoji_picker_scene, EmojiHit, EmojiMotion,
    EmojiMotionSnapshot, EmojiPickerModel, GifBrowseTile, GifTabModel,
};
use bwliss_shell::emoji::{EmojiPickerState, EmojiTab};
use bwliss_shell::gif::{copy_gif_to_clipboard, is_fav_gif, GifLane, GifProvider};
use glint::text_input::TextEdit;

const BTN_RIGHT: u32 = 273;
const COPIED_FLASH_DURATION: Duration = Duration::from_millis(1400);

pub struct EmojiSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub pressed: Option<EmojiHit>,
    pub hover_hit: Option<EmojiHit>,
    pub pointer_pos: Option<(f32, f32)>,
    pub motion: EmojiMotion,
    pub shimmer_phase: f32,
    pub last_anim_frame: Instant,
    pub open_progress: f32,
    pub closing: bool,
    pub last_modal_tick: Instant,
    pub gif_selection_active: bool,
    pub scrollbar_drag: Option<(f32, f32)>,
}

impl App {
    pub(super) fn emoji_is_visible(&self) -> bool {
        self.emoji_surface.as_ref().is_some_and(|s| s.configured)
    }

    pub(super) fn toggle_emoji_picker(&mut self) {
        if self.hand_over(Command::EmojiToggle) {
            return;
        }
        if self.emoji_surface.as_ref().is_some_and(|s| !s.closing) {
            self.close_emoji_picker();
        } else {
            self.open_emoji_picker();
        }
    }

    pub(super) fn open_emoji_picker(&mut self) {
        self.open_emoji_picker_on(None);
    }

    pub(super) fn open_emoji_picker_on(&mut self, tab: Option<EmojiTab>) {
        let command = match tab {
            None => Command::EmojiOpen,
            Some(EmojiTab::Emoji) => Command::EmojiOpenTab("emoji".to_owned()),
            Some(EmojiTab::Kaomoji) => Command::EmojiOpenTab("kaomoji".to_owned()),
            Some(EmojiTab::Gifs) => Command::EmojiOpenTab("gifs".to_owned()),
        };
        if self.hand_over(command) {
            return;
        }
        self.close_control_centre();
        self.close_media_dialog();
        self.close_clock_dialog();
        self.close_launcher();
        self.close_overview();
        self.close_session_menu();
        self.destroy_screenshot_surface();

        self.emoji_state.reset_on_open();
        if let Some(target_tab) = tab {
            self.emoji_state.set_tab(target_tab);
        }
        if self.emoji_surface.is_none() {
            if let Err(err) = self.create_emoji_surface() {
                atomical::log_error!("Bwliss: could not create emoji picker: {err}");
                return;
            }
        }
        if let Some(surface) = self.emoji_surface.as_mut() {
            surface.pressed = None;
            surface.hover_hit = None;
            surface.pointer_pos = None;
            surface.motion = EmojiMotion::new();
            surface.shimmer_phase = 0.0;
            surface.last_anim_frame = Instant::now();
            surface.closing = false;
            surface.open_progress = if self.motion.reduced { 1.0 } else { 0.0 };
            surface.last_modal_tick = Instant::now();
            surface.gif_selection_active = false;
            surface.scrollbar_drag = None;
        }
        self.sync_emoji_motion(self.emoji_state.tab);
        self.dirty_emoji = true;
        atomical::log_prod!(
            "Bwliss: emoji picker opened ({})",
            self.emoji_state.tab.label()
        );
    }

    pub(super) fn close_emoji_picker(&mut self) {
        self.emoji_state.gifs.ddg.cancel_inflight();
        if self.motion.reduced {
            self.destroy_emoji_surface();
            return;
        }
        if let Some(surface) = self.emoji_surface.as_mut() {
            if !surface.closing {
                surface.closing = true;
                surface.pressed = None;
                surface.last_modal_tick = Instant::now();
                self.dirty_emoji = true;
            }
        }
    }

    fn destroy_emoji_surface(&mut self) {
        self.emoji_state.gifs.ddg.cancel_inflight();
        if let Some(mut surface) = self.emoji_surface.take() {
            drop(surface.target.take());
            drop(surface.layer);
            atomical::log_prod!("Bwliss: emoji picker closed");
        }
        self.dirty_emoji = false;
        self.emoji_render_error = None;
    }

    fn create_emoji_surface(&mut self) -> Result<(), String> {
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-emoji"),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();

        let (display_handle, window_handle) = raw_handles(&self.conn, layer.wl_surface());
        let wgpu_surface = self
            .renderer
            .create_surface(display_handle, window_handle)
            .map_err(|err| err.to_string())?;
        if let Ok(true) = self.renderer.ensure_adapter_for_surface(&wgpu_surface) {
            self.rebind_bar_device();
        }
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((1280, 800));
        let target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, logical_h, 1.0)
            .map_err(|err| err.to_string())?;

        self.emoji_surface = Some(EmojiSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            pressed: None,
            hover_hit: None,
            pointer_pos: None,
            motion: EmojiMotion::new(),
            shimmer_phase: 0.0,
            last_anim_frame: Instant::now(),
            open_progress: 0.0,
            closing: false,
            last_modal_tick: Instant::now(),
            gif_selection_active: false,
            scrollbar_drag: None,
        });
        Ok(())
    }

    fn sync_emoji_motion(&mut self, prev_tab: EmojiTab) {
        let Some(model) = self.emoji_model() else {
            return;
        };
        let layout = emoji_picker_layout(&model);
        let tabs = EmojiTab::visible_tabs(model.has_kaomoji);
        let order_before = tabs.iter().position(|t| *t == prev_tab).unwrap_or(0);
        let order_after = tabs.iter().position(|t| *t == model.tab).unwrap_or(0);
        let tab_rect = layout.tab_rect(model.tab);
        let cat_cx = if !model.tab.is_gif() && !model.searching {
            layout.rail_items.get(model.category).map(|r| r.cx())
        } else {
            None
        };
        let reduced = self.motion.reduced;
        if let Some(surface) = self.emoji_surface.as_mut() {
            surface.motion.sync_targets(
                model.tab,
                tab_rect,
                cat_cx,
                order_before,
                order_after,
                reduced,
            );
        }
    }

    fn switch_emoji_tab(&mut self, next: EmojiTab) {
        let prev = self.emoji_state.tab;
        if prev == next {
            return;
        }
        self.emoji_state.set_tab(next);
        if let Some(surface) = self.emoji_surface.as_mut() {
            surface.hover_hit = None;
            surface.pressed = None;
        }
        self.sync_emoji_motion(prev);
        self.dirty_emoji = true;
    }

    fn request_visible_gif_previews(&mut self, provider: GifProvider) {
        let lane = self.emoji_state.gifs.state(provider).lane;
        let to_fetch: Vec<(String, Option<String>)> = if lane == GifLane::Browse {
            let mut list = Vec::new();
            if let Some(e) = self.emoji_state.prefs.fav_gifs.first() {
                list.push((e.preview_url.clone(), e.local_path.clone()));
            }
            if let Some(e) = self.emoji_state.gifs.state(provider).trending.first() {
                list.push((e.preview_url.clone(), e.local_path.clone()));
            }
            if let Some(e) = self.emoji_state.prefs.recent_gifs.first() {
                list.push((e.preview_url.clone(), e.local_path.clone()));
            }
            if let Some(e) = self.emoji_state.gifs.local_gifs.first() {
                list.push((e.preview_url.clone(), e.local_path.clone()));
            }
            for cat in self
                .emoji_state
                .gifs
                .state(provider)
                .categories
                .iter()
                .take(12)
            {
                if !cat.preview_url.is_empty() {
                    list.push((cat.preview_url.clone(), None));
                }
            }
            list
        } else {
            self.emoji_state
                .gifs
                .state(provider)
                .active_entries(
                    &self.emoji_state.prefs.fav_gifs,
                    &self.emoji_state.prefs.recent_gifs,
                    &self.emoji_state.gifs.local_gifs,
                )
                .iter()
                .take(24)
                .map(|e| (e.preview_url.clone(), e.local_path.clone()))
                .collect()
        };
        for (url, local_path) in to_fetch {
            self.emoji_state
                .gifs
                .request_preview(&url, local_path.as_deref());
        }
    }

    pub(super) fn emoji_model(&mut self) -> Option<EmojiPickerModel> {
        let (
            width,
            height,
            hover_hit,
            shimmer_phase,
            motion_snap,
            open_progress,
            gif_selection_active,
            results_elapsed,
        ) = {
            let s = self.emoji_surface.as_ref()?;
            (
                s.logical_w as f32,
                s.logical_h as f32,
                s.hover_hit,
                s.shimmer_phase,
                s.motion
                    .initialized
                    .then(|| EmojiMotionSnapshot::from(&s.motion)),
                s.open_progress,
                s.gif_selection_active,
                s.motion.gif_results_elapsed,
            )
        };
        let elapsed_ms = self.emoji_state.gifs.anim_epoch.elapsed().as_millis() as u64;
        let reduced = self.motion.reduced;
        let state: &mut EmojiPickerState = &mut self.emoji_state;
        let last_copied_glyph = state
            .last_copied
            .as_ref()
            .and_then(|(glyph, at)| (at.elapsed() < COPIED_FLASH_DURATION).then(|| glyph.clone()));
        let last_copied_label = state.last_copied_label;
        let tab = state.tab;
        let has_kaomoji = !state.registry.kaomoji.is_empty();

        let gif = tab.gif_provider().map(|provider| {
            let pst = state.gifs.state(provider);
            let lane = pst.lane;
            let entries = pst
                .active_entries(
                    &state.prefs.fav_gifs,
                    &state.prefs.recent_gifs,
                    &state.gifs.local_gifs,
                )
                .to_vec();
            let previews = entries
                .iter()
                .map(|e| {
                    state
                        .gifs
                        .previews
                        .get(&e.preview_url)
                        .map(|p| p.frame_at(elapsed_ms, reduced))
                })
                .collect();
            let fav_flags: Vec<bool> = entries
                .iter()
                .map(|e| is_fav_gif(&state.prefs.fav_gifs, e))
                .collect();
            let fav_progress: Vec<f32> = entries
                .iter()
                .zip(fav_flags.iter().copied())
                .map(|(e, is_fav)| {
                    self.emoji_surface
                        .as_ref()
                        .map(|s| s.motion.fav_progress(e.key(), is_fav))
                        .unwrap_or(if is_fav { 1.0 } else { 0.0 })
                })
                .collect();
            let fav_hover: Vec<f32> = entries
                .iter()
                .map(|e| {
                    self.emoji_surface
                        .as_ref()
                        .map(|s| s.motion.star_hover_progress(e.key()))
                        .unwrap_or(0.0)
                })
                .collect();
            let fav_press: Vec<f32> = entries
                .iter()
                .map(|e| {
                    self.emoji_surface
                        .as_ref()
                        .map(|s| s.motion.star_press_progress(e.key()))
                        .unwrap_or(0.0)
                })
                .collect();

            let preview_for = |url: &str| {
                state
                    .gifs
                    .previews
                    .get(url)
                    .map(|p| p.frame_at(elapsed_ms, reduced))
            };
            let mut browse_tiles = vec![
                GifBrowseTile {
                    lane: GifLane::Favourites,
                    label: "Favourites".to_owned(),
                    search_term: None,
                    count: Some(state.prefs.fav_gifs.len()),
                    preview: state
                        .prefs
                        .fav_gifs
                        .first()
                        .and_then(|e| preview_for(&e.preview_url)),
                },
                GifBrowseTile {
                    lane: GifLane::Trending,
                    label: "Trending GIFs".to_owned(),
                    search_term: None,
                    count: (!pst.trending.is_empty()).then_some(pst.trending.len()),
                    preview: pst
                        .trending
                        .first()
                        .and_then(|e| preview_for(&e.preview_url)),
                },
                GifBrowseTile {
                    lane: GifLane::Recents,
                    label: "Recents".to_owned(),
                    search_term: None,
                    count: Some(state.prefs.recent_gifs.len()),
                    preview: state
                        .prefs
                        .recent_gifs
                        .first()
                        .and_then(|e| preview_for(&e.preview_url)),
                },
                GifBrowseTile {
                    lane: GifLane::Local,
                    label: "Local".to_owned(),
                    search_term: None,
                    count: Some(state.gifs.local_gifs.len()),
                    preview: state
                        .gifs
                        .local_gifs
                        .first()
                        .and_then(|e| preview_for(&e.preview_url)),
                },
            ];
            for cat in pst.categories.iter().take(12) {
                browse_tiles.push(GifBrowseTile {
                    lane: GifLane::Search,
                    label: cat.label.clone(),
                    search_term: Some(cat.term.clone()),
                    count: None,
                    preview: preview_for(&cat.preview_url),
                });
            }

            GifTabModel {
                provider,
                lane,
                loading: pst.loading,
                error: pst.error.clone(),
                entries,
                previews,
                fav_flags,
                fav_progress,
                fav_hover,
                fav_press,
                browse_tiles,
                categories: pst.categories.clone(),
                selected: pst.selected,
                selected_active: gif_selection_active,
                scroll_offset: pst.scroll_offset,
                gif_dir_label: state.gifs.config.gif_dir.to_string_lossy().into_owned(),
                shimmer_phase,
                results_elapsed,
            }
        });

        let category = state.category;
        let category_count = state.category_count();
        let searching = state.searching();
        let caption = if tab.is_gif() {
            String::new()
        } else {
            state.caption()
        };
        let items = if tab.is_gif() {
            Vec::new()
        } else {
            state.items().to_vec()
        };
        let fav_flags: Vec<bool> = items
            .iter()
            .map(|item| state.prefs.is_fav(tab, &item.glyph))
            .collect();
        let selected = state.selected;
        let current_idx = state.hover.unwrap_or(selected);
        let current = items.get(current_idx).cloned();
        let current_is_fav = current
            .as_ref()
            .is_some_and(|item| state.prefs.is_fav(tab, &item.glyph));
        let current_has_tones = tab == EmojiTab::Emoji
            && current.as_ref().is_some_and(|item| {
                state
                    .registry
                    .find_by_glyph(&item.glyph)
                    .is_some_and(|rec| rec.tones.is_some())
            });
        let hover = hover_hit.or_else(|| state.hover.map(EmojiHit::Cell));
        let (footer_fav_hover, footer_fav_press) = self
            .emoji_surface
            .as_ref()
            .map(|s| {
                (
                    s.motion.star_hover_progress("__footer__"),
                    s.motion.star_press_progress("__footer__"),
                )
            })
            .unwrap_or((0.0, 0.0));

        Some(EmojiPickerModel {
            width,
            height,
            tab,
            has_kaomoji,
            category,
            category_count,
            searching,
            caption,
            query: state.query.clone(),
            query_cursor: state.query_cursor,
            query_anchor: state.query_anchor,
            caret_visible: state.query_history.blink_visible_at(unix_millis_now()),
            items,
            fav_flags,
            selected,
            hover,
            scroll_offset: state.scroll_offset,
            current,
            current_is_fav,
            current_has_tones,
            footer_fav_hover,
            footer_fav_press,
            skin_tone: state.prefs.skin_tone,
            last_copied_glyph,
            last_copied_label,
            gif,
            motion: motion_snap,
            open_progress,
        })
    }

    pub(super) fn tick_emoji_picker(&mut self, now: Instant, dt: f32) {
        if !self.emoji_is_visible() {
            return;
        }
        if self.emoji_state.gifs.tick(now) {
            self.sync_gif_results_reveal();
            self.dirty_emoji = true;
        }
        if let Some(provider) = self.emoji_state.tab.gif_provider() {
            self.request_visible_gif_previews(provider);
        }
        if self.emoji_state.query_history.tick_blink(unix_millis_now()) {
            self.dirty_emoji = true;
        }
        if let Some((_, at)) = &self.emoji_state.last_copied {
            if now.saturating_duration_since(*at) >= COPIED_FLASH_DURATION {
                self.emoji_state.last_copied = None;
                self.dirty_emoji = true;
            }
        }
        let reduced = self.motion.reduced;
        let gif_loading = self
            .emoji_state
            .tab
            .gif_provider()
            .is_some_and(|p| self.emoji_state.gifs.state(p).loading);
        let gif_anim = !reduced
            && self.emoji_state.tab.is_gif()
            && self.emoji_state.gifs.has_animating_previews();
        let mut should_destroy = false;
        if let Some(surface) = self.emoji_surface.as_mut() {
            let modal_dt = glint::modal::modal_dt(
                now.saturating_duration_since(surface.last_modal_tick)
                    .as_secs_f32(),
                self.look.motion_scale,
                reduced,
            );
            surface.last_modal_tick = now;
            let open = !surface.closing;
            let next_progress = glint::modal::advance_modal(surface.open_progress, open, modal_dt);
            if (next_progress - surface.open_progress).abs() > f32::EPSILON {
                surface.open_progress = next_progress;
                self.dirty_emoji = true;
            }
            if surface.closing && surface.open_progress == 0.0 {
                should_destroy = true;
            }
            if surface.motion.step(dt) {
                self.dirty_emoji = true;
            }
            if gif_loading && !reduced {
                surface.shimmer_phase += dt;
                self.dirty_emoji = true;
            }
            if gif_anim
                && now.saturating_duration_since(surface.last_anim_frame)
                    >= Duration::from_millis(50)
            {
                surface.last_anim_frame = now;
                self.dirty_emoji = true;
            }
        }
        if should_destroy {
            self.destroy_emoji_surface();
        }
    }

    pub(super) fn render_emoji_picker(&mut self) {
        let configured = self.emoji_surface.as_ref().is_some_and(|s| s.configured);
        if !configured {
            return;
        }
        let Some(model) = self.emoji_model() else {
            return;
        };
        let scene = emoji_picker_scene(&model, self.motion.theme(), &self.look);
        let outcome = self.emoji_surface.as_mut().and_then(|surface| {
            surface
                .target
                .as_mut()
                .map(|target| self.renderer.render(target, &scene))
        });
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_emoji = false;
                self.emoji_render_error = None;
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => {
                let message = err.to_string();
                if self.emoji_render_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: emoji picker render failed: {message}");
                    self.emoji_render_error = Some(message);
                }
            }
        }
    }

    fn emoji_activate(&mut self, index: usize, close_after: bool) {
        let Some(item) = self.emoji_state.items().get(index).cloned() else {
            return;
        };
        let glyph = item.glyph;
        self.clipboard_copy_text(&glyph);
        self.emoji_state.record_copy(&glyph);
        atomical::log_prod!("Bwliss: copied emoji {glyph}");
        if close_after {
            self.close_emoji_picker();
        } else {
            self.dirty_emoji = true;
        }
    }

    fn gif_activate(&mut self, provider: GifProvider, index: usize, close_after: bool) {
        let entry = self
            .emoji_state
            .gifs
            .state(provider)
            .active_entries(
                &self.emoji_state.prefs.fav_gifs,
                &self.emoji_state.prefs.recent_gifs,
                &self.emoji_state.gifs.local_gifs,
            )
            .get(index)
            .cloned();
        let Some(entry) = entry else {
            return;
        };
        match copy_gif_to_clipboard(&entry) {
            Ok(label) => {
                let static_label: &'static str = if label == "GIF copied" {
                    "GIF copied"
                } else {
                    "Link copied"
                };
                atomical::log_prod!(
                    "Bwliss: {static_label} ({}) {}",
                    entry.provider_badge(),
                    entry.key()
                );
                self.emoji_state.record_gif_copy(entry, static_label);
                if close_after {
                    self.close_emoji_picker();
                } else {
                    self.dirty_emoji = true;
                }
            }
            Err(err) => {
                self.emoji_state.gifs.state_mut(provider).error = Some(err);
                self.dirty_emoji = true;
            }
        }
    }

    fn emoji_ensure_selected_visible(&mut self) {
        let Some(model) = self.emoji_model() else {
            return;
        };
        let layout = emoji_picker_layout(&model);
        self.emoji_state.scroll_offset =
            layout.scroll_for_index(self.emoji_state.selected, self.emoji_state.scroll_offset);
    }

    fn sync_gif_star_interaction(&mut self) {
        let (hover_hit, pressed_hit, dragging_sb) = match self.emoji_surface.as_ref() {
            Some(s) => (s.hover_hit, s.pressed, s.scrollbar_drag.is_some()),
            None => return,
        };
        let key_for = |hit: Option<EmojiHit>| -> Option<String> {
            match hit {
                Some(EmojiHit::FavToggle) => Some("__footer__".to_owned()),
                Some(EmojiHit::GifItemFav(idx)) => {
                    let provider = self.emoji_state.tab.gif_provider()?;
                    self.emoji_state
                        .gifs
                        .state(provider)
                        .active_entries(
                            &self.emoji_state.prefs.fav_gifs,
                            &self.emoji_state.prefs.recent_gifs,
                            &self.emoji_state.gifs.local_gifs,
                        )
                        .get(idx)
                        .map(|e| e.key().to_owned())
                }
                _ => None,
            }
        };
        let hover_key = key_for(hover_hit);
        let press_key = key_for(pressed_hit);
        let sb_hover = hover_hit == Some(EmojiHit::Scrollbar);
        let reduced = self.motion.reduced;
        if let Some(surface) = self.emoji_surface.as_mut() {
            surface
                .motion
                .sync_star_interaction(hover_key.as_deref(), press_key.as_deref(), reduced);
            surface
                .motion
                .sync_scrollbar_interaction(sb_hover, dragging_sb, reduced);
        }
    }

    fn toggle_gif_fav_animated(&mut self, entry: bwliss_shell::gif::GifEntry) {
        let key = entry.key().to_owned();
        let now_fav = self.emoji_state.toggle_gif_fav(&entry);
        let reduced = self.motion.reduced;
        if let Some(surface) = self.emoji_surface.as_mut() {
            surface.motion.set_gif_fav_target(&key, now_fav, reduced);
        }
        self.dirty_emoji = true;
    }

    fn sync_gif_results_reveal(&mut self) {
        let Some(provider) = self.emoji_state.tab.gif_provider() else {
            return;
        };
        let pst = self.emoji_state.gifs.state(provider);
        let lane = pst.lane;
        let entries = pst.active_entries(
            &self.emoji_state.prefs.fav_gifs,
            &self.emoji_state.prefs.recent_gifs,
            &self.emoji_state.gifs.local_gifs,
        );
        let count = entries.len();
        let first_key = entries.first().map(|e| e.key().to_owned()).unwrap_or_default();
        let reduced = self.motion.reduced;
        if let Some(surface) = self.emoji_surface.as_mut() {
            surface
                .motion
                .sync_gif_results_sig(lane, count, &first_key, reduced);
        }
    }

    fn gif_ensure_selected_visible(&mut self, provider: GifProvider) {
        let Some(model) = self.emoji_model() else {
            return;
        };
        let layout = emoji_picker_layout(&model);
        let selected = self.emoji_state.gifs.state(provider).selected;
        if let Some(card) = layout.gif_cards.iter().find(|c| c.index == selected) {
            let st = self.emoji_state.gifs.state_mut(provider);
            let top = card.rect.y - layout.grid.y;
            let bottom = card.rect.bottom() - layout.grid.y;
            let mut scroll = st.scroll_offset.clamp(0.0, layout.max_scroll);
            if top < scroll {
                scroll = top;
            } else if bottom > scroll + layout.grid.h {
                scroll = (bottom - layout.grid.h).max(0.0);
            }
            st.scroll_offset = scroll.clamp(0.0, layout.max_scroll);
        }
    }

    pub(super) fn emoji_key(&mut self, event: &KeyEvent) {
        if self.emoji_surface.as_ref().is_some_and(|s| s.closing) {
            return;
        }
        let has_kaomoji = !self.emoji_state.registry.kaomoji.is_empty();
        if let Some(provider) = self.emoji_state.tab.gif_provider() {
            self.gif_key(provider, event, has_kaomoji);
            return;
        }
        let cols = match self.emoji_state.tab {
            EmojiTab::Kaomoji => crate::render::paint::KAOMOJI_COLS as isize,
            _ => crate::render::paint::EMOJI_COLS as isize,
        };
        match event.keysym {
            Keysym::Escape => {
                self.close_emoji_picker();
                return;
            }
            Keysym::Return | Keysym::KP_Enter => {
                let idx = self.emoji_state.selected;
                let close_after = !self.shift_pressed && !self.ctrl_pressed;
                self.emoji_activate(idx, close_after);
                return;
            }
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                let delta = if self.shift_pressed || event.keysym == Keysym::ISO_Left_Tab {
                    -1
                } else {
                    1
                };
                let next = self.emoji_state.tab.step(delta, has_kaomoji);
                self.switch_emoji_tab(next);
                return;
            }
            Keysym::Up => {
                self.emoji_state.move_selection(-cols);
                self.emoji_ensure_selected_visible();
                self.dirty_emoji = true;
                return;
            }
            Keysym::Down => {
                self.emoji_state.move_selection(cols);
                self.emoji_ensure_selected_visible();
                self.dirty_emoji = true;
                return;
            }
            Keysym::Page_Up => {
                self.emoji_state.move_selection(-cols * 4);
                self.emoji_ensure_selected_visible();
                self.dirty_emoji = true;
                return;
            }
            Keysym::Page_Down => {
                self.emoji_state.move_selection(cols * 4);
                self.emoji_ensure_selected_visible();
                self.dirty_emoji = true;
                return;
            }
            Keysym::Left if self.emoji_state.query.is_empty() => {
                self.emoji_state.move_selection(-1);
                self.emoji_ensure_selected_visible();
                self.dirty_emoji = true;
                return;
            }
            Keysym::Right if self.emoji_state.query.is_empty() => {
                self.emoji_state.move_selection(1);
                self.emoji_ensure_selected_visible();
                self.dirty_emoji = true;
                return;
            }
            Keysym::d | Keysym::D if self.ctrl_pressed => {
                if let Some(item) = self.emoji_state.current_item() {
                    self.emoji_state.toggle_fav(&item.glyph);
                    self.dirty_emoji = true;
                }
                return;
            }
            _ => {}
        }

        let mut edit = TextEdit::from_parts_with_history(
            self.emoji_state.query.clone(),
            self.emoji_state.query_cursor,
            self.emoji_state.query_anchor,
            self.emoji_state.query_history.clone(),
        );
        if let Some(outcome) = self.apply_text_input_event(&mut edit, event, Some(64)) {
            if outcome.handled {
                let history = edit.history();
                let (text, cursor, anchor) = edit.into_parts();
                self.emoji_state.query_history = history;
                self.emoji_state.sync_query_edit(text, cursor, anchor);
                self.dirty_emoji = true;
            }
        }
    }

    fn gif_key(&mut self, provider: GifProvider, event: &KeyEvent, has_kaomoji: bool) {
        match event.keysym {
            Keysym::Escape => {
                if self.emoji_state.gifs.state(provider).lane != GifLane::Browse {
                    self.emoji_state.set_query(String::new());
                    let st = self.emoji_state.gifs.state_mut(provider);
                    st.cancel_inflight();
                    st.lane = GifLane::Browse;
                    st.scroll_offset = 0.0;
                    let reduced = self.motion.reduced;
                    if let Some(surface) = self.emoji_surface.as_mut() {
                        surface.gif_selection_active = false;
                        surface.motion.trigger_lane_slide(false, reduced);
                    }
                    self.sync_gif_results_reveal();
                    self.dirty_emoji = true;
                } else {
                    self.close_emoji_picker();
                }
                return;
            }
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                let delta = if self.shift_pressed || event.keysym == Keysym::ISO_Left_Tab {
                    -1
                } else {
                    1
                };
                let next = self.emoji_state.tab.step(delta, has_kaomoji);
                self.switch_emoji_tab(next);
                return;
            }
            Keysym::Return | Keysym::KP_Enter => {
                let lane = self.emoji_state.gifs.state(provider).lane;
                if lane == GifLane::Search
                    && self
                        .emoji_state
                        .gifs
                        .state(provider)
                        .pending_search
                        .is_some()
                {
                    let q = self.emoji_state.query.clone();
                    self.emoji_state.gifs.spawn_search_now(provider, q);
                    self.dirty_emoji = true;
                    return;
                }
                if lane != GifLane::Browse {
                    let sel = self.emoji_state.gifs.state(provider).selected;
                    let close_after = !self.shift_pressed && !self.ctrl_pressed;
                    self.gif_activate(provider, sel, close_after);
                }
                return;
            }
            Keysym::Up | Keysym::Down | Keysym::Left | Keysym::Right => {
                let count = self
                    .emoji_state
                    .gifs
                    .state(provider)
                    .active_entries(
                        &self.emoji_state.prefs.fav_gifs,
                        &self.emoji_state.prefs.recent_gifs,
                        &self.emoji_state.gifs.local_gifs,
                    )
                    .len();
                if count > 0
                    && !(matches!(event.keysym, Keysym::Left | Keysym::Right)
                        && !self.emoji_state.query.is_empty())
                {
                    let delta = match event.keysym {
                        Keysym::Left => -1,
                        Keysym::Right => 1,
                        Keysym::Up => -2,
                        _ => 2,
                    };
                    let st = self.emoji_state.gifs.state_mut(provider);
                    st.selected =
                        (st.selected as isize + delta).clamp(0, count as isize - 1) as usize;
                    if let Some(surface) = self.emoji_surface.as_mut() {
                        surface.gif_selection_active = true;
                    }
                    self.gif_ensure_selected_visible(provider);
                    self.dirty_emoji = true;
                    return;
                }
            }
            Keysym::d | Keysym::D if self.ctrl_pressed => {
                let entry = self
                    .emoji_state
                    .gifs
                    .state(provider)
                    .active_entries(
                        &self.emoji_state.prefs.fav_gifs,
                        &self.emoji_state.prefs.recent_gifs,
                        &self.emoji_state.gifs.local_gifs,
                    )
                    .get(self.emoji_state.gifs.state(provider).selected)
                    .cloned();
                if let Some(entry) = entry {
                    self.toggle_gif_fav_animated(entry);
                }
                return;
            }
            _ => {}
        }

        let mut edit = TextEdit::from_parts_with_history(
            self.emoji_state.query.clone(),
            self.emoji_state.query_cursor,
            self.emoji_state.query_anchor,
            self.emoji_state.query_history.clone(),
        );
        if let Some(outcome) = self.apply_text_input_event(&mut edit, event, Some(80)) {
            if outcome.handled {
                let history = edit.history();
                let (text, cursor, anchor) = edit.into_parts();
                let changed = text != self.emoji_state.query;
                self.emoji_state.query_history = history;
                self.emoji_state
                    .sync_query_edit(text.clone(), cursor, anchor);
                if changed {
                    if let Some(surface) = self.emoji_surface.as_mut() {
                        surface.gif_selection_active = false;
                    }
                    self.emoji_state.gifs.schedule_search(provider, text);
                    self.sync_gif_results_reveal();
                }
                self.dirty_emoji = true;
            }
        }
    }

    pub(super) fn emoji_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        if self.emoji_surface.as_ref().is_some_and(|s| s.closing) {
            return;
        }
        let (x, y) = (position.0 as f32, position.1 as f32);
        let Some(model) = self.emoji_model() else {
            return;
        };
        let hit = emoji_picker_hit(&model, x, y);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let Some((start_y, start_scroll)) =
                    self.emoji_surface.as_ref().and_then(|s| s.scrollbar_drag)
                {
                    let layout = emoji_picker_layout(&model);
                    if let (Some(track), Some(thumb)) = (
                        crate::render::paint::scrollbar_track(&layout),
                        crate::render::paint::scrollbar_thumb(&layout, start_scroll),
                    ) {
                        let travel = (track.h - thumb.h).max(1.0);
                        let next_scroll = (start_scroll + (y - start_y) * (layout.max_scroll / travel))
                            .clamp(0.0, layout.max_scroll);
                        if let Some(provider) = self.emoji_state.tab.gif_provider() {
                            self.emoji_state.gifs.state_mut(provider).scroll_offset = next_scroll;
                        } else {
                            self.emoji_state.scroll_offset = next_scroll;
                        }
                        self.dirty_emoji = true;
                    }
                    return;
                }
                let next_cell = match hit {
                    EmojiHit::Cell(idx) => Some(idx),
                    _ => None,
                };
                let mut changed = false;
                if let Some(surface) = self.emoji_surface.as_mut() {
                    surface.pointer_pos = Some((x, y));
                    if matches!(hit, EmojiHit::GifItem(_) | EmojiHit::GifItemFav(_)) {
                        surface.gif_selection_active = false;
                    }
                    if surface.hover_hit != Some(hit) {
                        surface.hover_hit = Some(hit);
                        changed = true;
                    }
                }
                if self.emoji_state.hover != next_cell {
                    self.emoji_state.hover = next_cell;
                    changed = true;
                }
                if changed {
                    self.sync_gif_star_interaction();
                    self.dirty_emoji = true;
                }
            }
            PointerEventKind::Leave { .. } => {
                let mut changed = self.emoji_state.hover.take().is_some();
                if let Some(surface) = self.emoji_surface.as_mut() {
                    changed |= surface.hover_hit.take().is_some();
                }
                if changed {
                    self.sync_gif_star_interaction();
                    self.dirty_emoji = true;
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if hit == EmojiHit::Scrollbar {
                    let layout = emoji_picker_layout(&model);
                    let cur_scroll = if let Some(provider) = self.emoji_state.tab.gif_provider() {
                        self.emoji_state.gifs.state(provider).scroll_offset
                    } else {
                        self.emoji_state.scroll_offset
                    }
                    .clamp(0.0, layout.max_scroll);
                    let start_scroll = if let (Some(track), Some(thumb)) = (
                        crate::render::paint::scrollbar_track(&layout),
                        crate::render::paint::scrollbar_thumb(&layout, cur_scroll),
                    ) {
                        if thumb.contains(x, y) {
                            cur_scroll
                        } else {
                            let travel = (track.h - thumb.h).max(1.0);
                            let jumped = (((y - thumb.h * 0.5) - track.y) / travel)
                                .clamp(0.0, 1.0)
                                * layout.max_scroll;
                            if let Some(provider) = self.emoji_state.tab.gif_provider() {
                                self.emoji_state.gifs.state_mut(provider).scroll_offset = jumped;
                            } else {
                                self.emoji_state.scroll_offset = jumped;
                            }
                            jumped
                        }
                    } else {
                        cur_scroll
                    };
                    if let Some(surface) = self.emoji_surface.as_mut() {
                        surface.pressed = Some(hit);
                        surface.scrollbar_drag = Some((y, start_scroll));
                    }
                    self.sync_gif_star_interaction();
                    self.dirty_emoji = true;
                    return;
                }
                if let Some(surface) = self.emoji_surface.as_mut() {
                    surface.pressed = Some(hit);
                }
                self.sync_gif_star_interaction();
                if matches!(hit, EmojiHit::GifItemFav(_) | EmojiHit::FavToggle) {
                    self.dirty_emoji = true;
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_RIGHT => match hit {
                EmojiHit::Cell(idx) => {
                    if let Some(item) = self.emoji_state.items().get(idx).cloned() {
                        self.emoji_state.toggle_fav(&item.glyph);
                        self.dirty_emoji = true;
                    }
                }
                EmojiHit::GifItem(idx) | EmojiHit::GifItemFav(idx) => {
                    if let Some(provider) = self.emoji_state.tab.gif_provider() {
                        let entry = self
                            .emoji_state
                            .gifs
                            .state(provider)
                            .active_entries(
                                &self.emoji_state.prefs.fav_gifs,
                                &self.emoji_state.prefs.recent_gifs,
                                &self.emoji_state.gifs.local_gifs,
                            )
                            .get(idx)
                            .cloned();
                        if let Some(entry) = entry {
                            self.toggle_gif_fav_animated(entry);
                        }
                    }
                }
                EmojiHit::Category(0) => {
                    self.emoji_state.clear_recents();
                    self.dirty_emoji = true;
                }
                _ => {}
            },
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let was_dragging = self
                    .emoji_surface
                    .as_mut()
                    .and_then(|s| s.scrollbar_drag.take())
                    .is_some();
                let pressed = self.emoji_surface.as_mut().and_then(|s| s.pressed.take());
                self.sync_gif_star_interaction();
                if was_dragging {
                    self.dirty_emoji = true;
                    return;
                }
                if pressed == Some(hit) {
                    match hit {
                        EmojiHit::Outside | EmojiHit::Close => self.close_emoji_picker(),
                        EmojiHit::Tab(tab) => self.switch_emoji_tab(tab),
                        EmojiHit::ClearSearch => {
                            self.emoji_state.set_query(String::new());
                            if let Some(provider) = self.emoji_state.tab.gif_provider() {
                                self.emoji_state
                                    .gifs
                                    .schedule_search(provider, String::new());
                            }
                            self.dirty_emoji = true;
                        }
                        EmojiHit::Category(cat) => {
                            let prev = self.emoji_state.tab;
                            self.emoji_state.set_category(cat);
                            self.sync_emoji_motion(prev);
                            self.dirty_emoji = true;
                        }
                        EmojiHit::Cell(idx) => {
                            self.emoji_state.selected = idx;
                            self.emoji_activate(idx, true);
                        }
                        EmojiHit::SkinTone(tone) => {
                            self.emoji_state.set_skin_tone(tone);
                            self.dirty_emoji = true;
                        }
                        EmojiHit::FavToggle => {
                            if let Some(provider) = self.emoji_state.tab.gif_provider() {
                                let sel = self.emoji_state.gifs.state(provider).selected;
                                let entry = self
                                    .emoji_state
                                    .gifs
                                    .state(provider)
                                    .active_entries(
                                        &self.emoji_state.prefs.fav_gifs,
                                        &self.emoji_state.prefs.recent_gifs,
                                        &self.emoji_state.gifs.local_gifs,
                                    )
                                    .get(sel)
                                    .cloned();
                                if let Some(entry) = entry {
                                    self.toggle_gif_fav_animated(entry);
                                }
                            } else if let Some(item) = self.emoji_state.current_item() {
                                self.emoji_state.toggle_fav(&item.glyph);
                                self.dirty_emoji = true;
                            }
                        }
                        EmojiHit::GifBack => {
                            if let Some(provider) = self.emoji_state.tab.gif_provider() {
                                self.emoji_state.set_query(String::new());
                                let st = self.emoji_state.gifs.state_mut(provider);
                                st.cancel_inflight();
                                st.lane = GifLane::Browse;
                                st.scroll_offset = 0.0;
                                let reduced = self.motion.reduced;
                                if let Some(surface) = self.emoji_surface.as_mut() {
                                    surface.gif_selection_active = false;
                                    surface.motion.trigger_lane_slide(false, reduced);
                                }
                                self.sync_gif_results_reveal();
                                self.dirty_emoji = true;
                            }
                        }
                        EmojiHit::GifLane(lane) => {
                            if let Some(provider) = self.emoji_state.tab.gif_provider() {
                                let prev_lane = self.emoji_state.gifs.state(provider).lane;
                                let st = self.emoji_state.gifs.state_mut(provider);
                                st.lane = lane;
                                st.selected = 0;
                                st.scroll_offset = 0.0;
                                st.error = None;
                                if lane == GifLane::Local {
                                    self.emoji_state.gifs.spawn_local_scan();
                                } else if lane == GifLane::Trending
                                    && !self.emoji_state.gifs.state(provider).trending_loaded
                                {
                                    self.emoji_state.gifs.spawn_trending(provider);
                                }
                                if prev_lane != lane {
                                    let forward = lane != GifLane::Browse;
                                    let reduced = self.motion.reduced;
                                    if let Some(surface) = self.emoji_surface.as_mut() {
                                        surface.gif_selection_active = false;
                                        surface.motion.trigger_lane_slide(forward, reduced);
                                    }
                                }
                                self.sync_gif_results_reveal();
                                self.dirty_emoji = true;
                            }
                        }
                        EmojiHit::GifRetry => {
                            if let Some(provider) = self.emoji_state.tab.gif_provider() {
                                let lane = self.emoji_state.gifs.state(provider).lane;
                                if lane == GifLane::Search {
                                    let q = self.emoji_state.query.clone();
                                    self.emoji_state.gifs.spawn_search_now(provider, q);
                                } else {
                                    self.emoji_state.gifs.spawn_trending(provider);
                                }
                                self.dirty_emoji = true;
                            }
                        }
                        EmojiHit::GifBrowseTile(idx) => {
                            if let Some(provider) = self.emoji_state.tab.gif_provider() {
                                if let Some(tile) =
                                    model.gif.as_ref().and_then(|g| g.browse_tiles.get(idx))
                                {
                                    if let Some(term) = &tile.search_term {
                                        self.emoji_state.set_query(term.clone());
                                        self.emoji_state
                                            .gifs
                                            .spawn_search_now(provider, term.clone());
                                    } else {
                                        let st = self.emoji_state.gifs.state_mut(provider);
                                        st.lane = tile.lane;
                                        st.selected = 0;
                                        st.scroll_offset = 0.0;
                                        if tile.lane == GifLane::Local {
                                            self.emoji_state.gifs.spawn_local_scan();
                                        } else if tile.lane == GifLane::Trending
                                            && !self
                                                .emoji_state
                                                .gifs
                                                .state(provider)
                                                .trending_loaded
                                        {
                                            self.emoji_state.gifs.spawn_trending(provider);
                                        }
                                    }
                                    let reduced = self.motion.reduced;
                                    if let Some(surface) = self.emoji_surface.as_mut() {
                                        surface.gif_selection_active = false;
                                        surface.motion.trigger_lane_slide(true, reduced);
                                    }
                                    self.sync_gif_results_reveal();
                                    self.dirty_emoji = true;
                                }
                            }
                        }
                        EmojiHit::GifItemFav(idx) => {
                            if let Some(provider) = self.emoji_state.tab.gif_provider() {
                                let entry = self
                                    .emoji_state
                                    .gifs
                                    .state(provider)
                                    .active_entries(
                                        &self.emoji_state.prefs.fav_gifs,
                                        &self.emoji_state.prefs.recent_gifs,
                                        &self.emoji_state.gifs.local_gifs,
                                    )
                                    .get(idx)
                                    .cloned();
                                if let Some(entry) = entry {
                                    self.toggle_gif_fav_animated(entry);
                                }
                            }
                        }
                        EmojiHit::GifItem(idx) => {
                            if let Some(provider) = self.emoji_state.tab.gif_provider() {
                                self.emoji_state.gifs.state_mut(provider).selected = idx;
                                self.gif_activate(provider, idx, true);
                            }
                        }
                        EmojiHit::Panel | EmojiHit::Scrollbar => {}
                    }
                }
            }
            PointerEventKind::Axis { vertical, .. } => {
                if !matches!(hit, EmojiHit::Outside) {
                    let layout = emoji_picker_layout(&model);
                    let notches = glint::scroll::axis_notches(
                        vertical.absolute,
                        vertical.discrete,
                        vertical.value120,
                    );
                    let delta = glint::scroll::scroll_px(notches, layout.grid.h);
                    if delta.abs() > 0.1 {
                        if let Some(provider) = self.emoji_state.tab.gif_provider() {
                            let st = self.emoji_state.gifs.state_mut(provider);
                            st.scroll_offset =
                                (st.scroll_offset + delta).clamp(0.0, layout.max_scroll);
                        } else {
                            self.emoji_state.scroll_offset = (self.emoji_state.scroll_offset
                                + delta)
                                .clamp(0.0, layout.max_scroll);
                        }
                        self.dirty_emoji = true;
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn set_emoji_scale(&mut self, scale: f64) {
        if let Some(surface) = self.emoji_surface.as_mut() {
            let (w, h) = (surface.logical_w, surface.logical_h);
            if (surface.scale - scale).abs() < f64::EPSILON
                && viewport_current_maps(&self.surface_viewports, &self.viewport_applied, surface.layer.wl_surface(), w, h)
            {
                return;
            }
            surface.scale = scale;
            apply_buffer_scale_maps(&self.surface_viewports, &mut self.viewport_applied, surface.layer.wl_surface(), w, h, scale);
            let device = self.renderer.device();
            if let Some(target) = surface.target.as_mut() {
                target.resize(device, w, h, scale);
            }
        }
        self.dirty_emoji = true;
    }
}
