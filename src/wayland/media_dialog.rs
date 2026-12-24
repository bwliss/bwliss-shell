// SPDX-License-Identifier: LicenseRef-Unknown
//! Media dialog model, surface lifecycle, player actions, wheel and pointer input.

use super::*;

impl App {
    pub(super) fn media_dialog_anchor(&self) -> Option<Rect> {
        self.bar_media()?;
        let model = self.bar_hover_model();
        full_bar_layout(&model, &self.look, 0.0, None)
            .media
            .map(|rect| self.bar_rect_to_screen(rect))
    }

    pub(super) fn reset_media_dialog_position(&mut self) {
        let base = self
            .status
            .media
            .as_ref()
            .and_then(|media| media.position_ms)
            .unwrap_or(0);
        let now = Instant::now();
        if let Some(dialog) = self.media_dialog.as_mut() {
            // If an optimistic seek/restart guard is active, ignore stale
            // MPRIS poll values until the player catches up or the guard expires.
            if let Some(until) = dialog.seek_guard_until {
                if now < until {
                    let projected = dialog.position_base_ms.saturating_add(
                        now.checked_duration_since(dialog.position_base_at)
                            .map_or(0, |d| d.as_millis() as u64),
                    );
                    if projected.abs_diff(base) > 900 {
                        return;
                    }
                }
                dialog.seek_guard_until = None;
            }
            let prev_projected = dialog.position_base_ms.saturating_add(
                now.checked_duration_since(dialog.position_base_at)
                    .map_or(0, |d| d.as_millis() as u64),
            );
            // Going back (e.g. Previous restarting the same song to 0) or
            // seeking backward by >= 350ms glides seamlessly instead of
            // getting pinned to the old higher position_base_ms.
            if base + 350 < prev_projected {
                dialog.seek_glide = true;
            }
            dialog.position_base_ms = base;
            dialog.position_base_at = now;
        }
    }

    pub(super) fn sync_media_dialog_status(&mut self) {
        if self.media_dialog.is_none() {
            return;
        }
        if self.status.media.is_none() {
            self.close_media_dialog();
            return;
        }
        self.reset_media_dialog_position();
        self.dirty_media_dialog = true;
    }

    /// Paint snapshot of the currently settled track, for track-change
    /// transitions. Display strings mirror the player page's own fields
    /// (identity override included); fraction/position come from the
    /// interpolated model so progress starts from what was on screen.
    pub(super) fn track_snapshot_now(&self, now: Instant) -> Option<TrackSnapshot> {
        let dialog = self.media_dialog.as_ref()?;
        let media = self.status.media.as_ref()?;
        let title = media.title.trim();
        let title = if title.is_empty() { "Unknown" } else { title };
        let artist = media.artist.trim();
        let identity = dialog
            .controls
            .identity
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let player = identity.unwrap_or_else(|| media.player.trim());
        let player = if player.is_empty() {
            "Media player"
        } else {
            player
        };
        let palette = if self.pref_bool("mediaArtTint", true) {
            self.media_accent_rgb.map(|seed| {
                bwliss_shell::media_art::media_palette_for_asset(
                    self.motion.theme(),
                    seed,
                    self.media_art_asset.as_deref(),
                )
            })
        } else {
            None
        };
        let model = self.media_dialog_model(now);
        let (fraction, position_ms, length_ms) = match model.media.as_ref() {
            Some(item) => {
                let length = item.length_ms.unwrap_or(0);
                let position = item.position_ms.unwrap_or(0);
                let fraction = if length > 0 {
                    (position as f32 / length as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (fraction, position, length)
            }
            None => (0.0, 0, 0),
        };
        Some(TrackSnapshot {
            title: title.to_owned(),
            artist: artist.to_owned(),
            player: player.to_owned(),
            art: self.media_art_asset.clone(),
            palette,
            seed: self.media_accent_rgb,
            playing: media.status == status::PlaybackState::Playing,
            fraction,
            position_ms,
            length_ms,
        })
    }

    pub(super) fn media_dialog_model(&self, now: Instant) -> MediaDialogModel {
        let Some(dialog) = self.media_dialog.as_ref() else {
            return MediaDialogModel::new(1280.0, 800.0, None, None, None);
        };
        let mut media = self.status.media.clone();
        if let Some(item) = media.as_mut() {
            if let (Some(t), Some(length)) = (dialog.scrub, item.length_ms) {
                item.position_ms = Some((t as f64 * length as f64).round() as u64);
            } else if item.status == status::PlaybackState::Playing {
                if item.position_ms.is_some() {
                    let elapsed = now
                        .checked_duration_since(dialog.position_base_at)
                        .map_or(0, |duration| duration.as_millis() as u64);
                    // Always project from `position_base_ms` (updated in
                    // `reset_media_dialog_position` without `.max(base)`),
                    // so restarting the same song to 0 never gets stuck!
                    let position = dialog.position_base_ms.saturating_add(elapsed);
                    item.position_ms = Some(match item.length_ms {
                        Some(length) if length > 0 => position.min(length),
                        _ => position,
                    });
                }
            } else if dialog.seek_guard_until.is_some_and(|until| now < until) {
                item.position_ms = Some(match item.length_ms {
                    Some(length) if length > 0 => dialog.position_base_ms.min(length),
                    _ => dialog.position_base_ms,
                });
            }
        }
        let art_palette = if self.pref_bool("mediaArtTint", true) {
            self.media_accent_rgb.map(|seed| {
                bwliss_shell::media_art::media_palette_for_asset(
                    self.motion.theme(),
                    seed,
                    self.media_art_asset.as_deref(),
                )
            })
        } else {
            None
        };
        // Track-change wash: while a transition runs, the effective
        // palette is the per-role lerp from the outgoing track's palette
        // to the incoming one, so accents/containers/surfaces travel
        // together instead of snapping hue.
        let track_transition = dialog.anim.track.clone();
        let art_palette = match &track_transition {
            Some(tr) if self.pref_bool("mediaArtTint", true) => {
                let base = self.motion.theme().clone();
                let from = tr.from.palette.clone().unwrap_or_else(|| base.clone());
                let to = art_palette.clone().unwrap_or(base);
                Some(bwliss_shell::media_art::lerp_media_palettes(
                    &from, &to, tr.t,
                ))
            }
            _ => art_palette,
        };
        MediaDialogModel {
            wave_phase: if self.motion.reduced {
                0.0
            } else {
                now.duration_since(dialog.wave_start).as_secs_f32() * std::f32::consts::PI
            },
            record_angle: if self.motion.reduced {
                0.0
            } else {
                dialog.record_angle
            },
            wave_amp: dialog.anim.wave_amp,
            handle_h: dialog.anim.handle_h,
            play_scale: dialog.anim.play_scale,
            play_radius_t: dialog.anim.play_radius_t,
            screen_w: dialog.logical_w as f32,
            screen_h: dialog.logical_h as f32,
            anchor: self.media_dialog_anchor(),
            media: media.clone(),
            art: self.media_art_asset.clone(),
            art_palette,
            track_transition,
            panel_style_backdrop: self
                .prefs
                .extra
                .get("mediaPanelStyle")
                .and_then(serde_json::Value::as_str)
                == Some("backdrop"),
            panel_style: crate::media_dialog::MediaPanelStyle::from_preference(
                self.prefs
                    .extra
                    .get("mediaPanelStyle")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("side"),
            ),
            show_viz_strip: media.is_some() && self.look.bar.audio_meters,
            hover: dialog.hover,
            pressed: dialog.pressed,
        }
    }

    pub(super) fn media_dialog_layout_at(&self) -> Option<crate::media_dialog::MediaDialogLayout> {
        self.media_dialog.as_ref()?;
        let model = self.media_dialog_model(Instant::now());
        Some(media_dialog_layout(&model, &self.look))
    }

    pub(super) fn ensure_media_dialog_surface(&mut self) -> Result<(), String> {
        if self.media_dialog.is_some() {
            return Ok(());
        }
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-media"),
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
        let switched = self
            .renderer
            .ensure_adapter_for_surface(&wgpu_surface)
            .map_err(|err| err.to_string())?;
        if switched {
            self.rebind_bar_device();
        }
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((960, 600));
        let target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, logical_h, 1.0)
            .map_err(|err| err.to_string())?;
        let now = Instant::now();
        let playing = self
            .status
            .media
            .as_ref()
            .is_some_and(|media| media.status == status::PlaybackState::Playing);
        let fallback_name = self.status.media.as_ref().map(|m| m.player.clone());
        let controls_worker = Some(status::media_controls::MediaControlsWorker::spawn(
            None,
            fallback_name,
        ));
        self.media_dialog = Some(MediaDialogSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            hover: None,
            pressed: None,
            hover_extra: None,
            pressed_extra: None,
            scrub: None,
            wave_start: Instant::now(),
            record_angle: 0.0,
            record_tick: now,
            closing_at: None,
            anim: MediaDialogAnim::new(playing),
            position_base_ms: 0,
            position_base_at: now,
            page: MediaDialogPage::Player,
            page_slides: glint::SlideView::horizontal(MediaDialogPage::ALL.len()),
            players: Vec::new(),
            active_player: None,
            queue: None,
            wheel: status::MediaWheelAccumulator::new(),
            volume_percent: None,
            seek_preview_ms: None,
            lyrics: None,
            lyrics_track_key: String::new(),
            lyrics_scroll_lines: 0,
            lyrics_wheel_accum: 0.0,
            lyrics_manual_px: None,
            lyrics_scroll_at: None,
            lyrics_sb_hover: false,
            lyrics_sb_dragging: false,
            lyrics_sb_hover_t: 0.0,
            lyrics_sb_drag_t: 0.0,
            presented_logged: false,
            ripple: None,
            ripple_last: now,
            controls_worker,
            controls: status::MediaControls::pending(),
            controls_instance: None,
            vol_scrub: None,
            unmute_volume: 0.5,
            show_remaining: false,
            last_position_ms: None,
            last_track_key: String::new(),
            seek_glide: false,
            seek_guard_until: None,
            wave_hover_x: None,
            viz_hover: false,
            viz_hover_t: 0.0,
            last_viz_click: None,
            lyrics_line_active_t: std::collections::HashMap::new(),
            cover_open_with: None,
            eq_sheet_open: false,
            eq_sheet_t: 0.0,
            eq_worker: status::equalizer::EqWorker::spawn(),
            eq_state: status::equalizer::EqState::default(),
            eq_display_bands: [0.0; status::equalizer::EQ_BANDS],
            eq_display_preamp: 0.0,
            eq_band_hover_t: [0.0; status::equalizer::EQ_BANDS],
            eq_band_drag_t: [0.0; status::equalizer::EQ_BANDS],
            eq_preamp_hover_t: 0.0,
            eq_preamp_drag_t: 0.0,
            eq_enabled_t: 1.0,
            eq_intro_t: 1.0,
            eq_dragging_band: None,
            eq_dragging_preamp: false,
            last_eq_band_click: None,
            marquee_start: now,
            track_snapshot: None,
        });
        self.dirty_media_dialog = true;
        Ok(())
    }

    pub(super) fn destroy_media_dialog(&mut self) {
        if let Some(mut dialog) = self.media_dialog.take() {
            drop(dialog.target.take());
            drop(dialog.layer);
            eprintln!("Bwliss: media dialog closed");
        }
        status::shared_visualizer().set_consumer_active(status::VISUALIZER_CONSUMER_MEDIA, false);
        self.dirty_media_dialog = false;
        self.media_dialog_error = None;
    }

    /// Drains the shared lyrics fetcher into `lyrics_resolved`.
    pub(super) fn poll_lyrics_fetcher(&mut self) {
        let current_key = self
            .status
            .media
            .as_ref()
            .map(|media| format!("{}\u{1f}{}", media.title, media.artist));
        while let Some((key, lyrics)) = self.lyrics_fetcher.poll() {
            if current_key.as_deref() == Some(key.as_str()) {
                self.lyrics_resolved = Some((key, lyrics));
                self.dirty_media_dialog = true;
            }
        }
    }

    /// Resolved lyrics for `key` as a positioned state, requesting an
    /// off-thread resolution when none has finished for this key yet.
    pub(super) fn lyrics_for_key(
        &mut self,
        key: &str,
        media: &status::MediaStatus,
    ) -> Option<status::LyricsState> {
        self.poll_lyrics_fetcher();
        if let Some((resolved_key, lyrics)) = &self.lyrics_resolved {
            if resolved_key == key {
                return lyrics.clone().map(|parsed| {
                    let mut state = status::LyricsState::new(parsed);
                    if let Some(pos) = media.position_ms {
                        state.update(pos);
                    }
                    state
                });
            }
        }
        self.lyrics_fetcher.request(key.to_owned(), media.clone());
        None
    }

    pub(super) fn refresh_media_dialog_extras(&mut self) {
        let (track_key, needs_lyrics, lyrics_missing) = {
            let Some(dialog) = self.media_dialog.as_ref() else {
                return;
            };
            let track_key = self
                .status
                .media
                .as_ref()
                .map(|media| format!("{}\u{1f}{}", media.title, media.artist))
                .unwrap_or_default();
            (
                track_key.clone(),
                dialog.lyrics_track_key != track_key,
                dialog.lyrics.is_none(),
            )
        };
        self.poll_lyrics_fetcher();
        if !needs_lyrics {
            // Apply a resolution that arrived for the current track.
            let arrived = match &self.lyrics_resolved {
                Some((key, lyrics)) if *key == track_key => lyrics.clone(),
                _ => None,
            };
            if arrived.is_some() && lyrics_missing {
                let position_ms = self
                    .status
                    .media
                    .as_ref()
                    .and_then(|media| media.position_ms);
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.lyrics = arrived.map(|parsed| {
                        let mut state = status::LyricsState::new(parsed);
                        if let Some(pos) = position_ms {
                            state.update(pos);
                        }
                        state
                    });
                }
                self.dirty_media_dialog = true;
            }
            return;
        }
        let players = status::list_players();
        let mut lyrics = None;
        let mut queue = None;
        if let Some(media) = self.status.media.as_ref().cloned() {
            lyrics = self.lyrics_for_key(&track_key, &media);
        }
        if let Some(media) = self.status.media.as_ref() {
            let active_player = self
                .media_dialog
                .as_ref()
                .and_then(|dialog| dialog.active_player.clone());
            let instance = active_player.unwrap_or_else(|| media.player.clone());
            if !instance.is_empty() {
                let entries = status::query_mpris_queue(&instance);
                if !entries.is_empty() {
                    let mut model = status::QueueModel::default();
                    model.set_entries(entries);
                    model.sync_current(&media.title, &media.artist);
                    queue = Some(model);
                }
            }
        }
        if let Some(dialog) = self.media_dialog.as_mut() {
            dialog.lyrics_track_key = track_key;
            dialog.lyrics = lyrics;
            dialog.lyrics_line_active_t.clear();
            dialog.players = players;
            dialog.queue = queue;
            dialog.lyrics_scroll_lines = 0;
        }
        self.dirty_media_dialog = true;
    }

    pub(super) fn media_dialog_extras(&self, now: Instant) -> MediaDialogExtras {
        let Some(dialog) = self.media_dialog.as_ref() else {
            return MediaDialogExtras::default();
        };
        let mut extras = MediaDialogExtras::new()
            .with_page(dialog.page)
            .with_players(dialog.players.clone());
        if let Some(lyrics) = dialog.lyrics.clone() {
            extras = extras.with_lyrics(lyrics);
        } else {
            let resolved_for_track = self
                .lyrics_resolved
                .as_ref()
                .is_some_and(|(k, _)| k == &dialog.lyrics_track_key);
            extras.lyrics_loading = !resolved_for_track && self.status.media.is_some();
            extras.lyrics_loading_t = now
                .saturating_duration_since(dialog.wave_start)
                .as_secs_f32()
                / (glint::loading::STEP_MS / 1000.0);
        }
        extras.lyrics_scroll_lines = dialog.lyrics_scroll_lines;
        extras.lyrics_scroll_px = Some(dialog.anim.lyrics_scroll);
        extras.lyrics_scrollbar_alpha = if dialog.lyrics_sb_hover || dialog.lyrics_sb_dragging {
            1.0
        } else {
            dialog
                .lyrics_scroll_at
                .map(|at| {
                    let elapsed = now.saturating_duration_since(at).as_secs_f32();
                    if elapsed < 1.0 {
                        1.0
                    } else {
                        (1.0 - (elapsed - 1.0) / 0.6).clamp(0.0, 1.0)
                    }
                })
                .unwrap_or(0.0)
        };
        extras.lyrics_scrollbar_hover_t = dialog.lyrics_sb_hover_t;
        extras.lyrics_scrollbar_drag_t = dialog.lyrics_sb_drag_t;
        extras.active_player = dialog.active_player.clone();
        extras.queue = dialog.queue.clone();
        let playing = self
            .status
            .media
            .as_ref()
            .is_some_and(|media| media.status == status::PlaybackState::Playing);
        if self.look.bar.audio_meters && (playing || status::shared_visualizer().is_active()) {
            extras.visualizer = Some(status::shared_visualizer().snapshot());
        }
        extras.volume_percent = dialog
            .volume_percent
            .filter(|(_, at)| now.saturating_duration_since(*at) < Duration::from_millis(1100))
            .map(|(percent, _)| percent);
        extras.seek_preview_ms = dialog
            .seek_preview_ms
            .filter(|(_, at)| now.saturating_duration_since(*at) < Duration::from_millis(1100))
            .map(|(ms, _)| ms);
        extras.wave_hover_x = dialog.wave_hover_x;
        extras.viz_hover_t = dialog.viz_hover_t;
        extras.lyrics_line_active_t = dialog.lyrics_line_active_t.clone();
        extras.eq_sheet_t = dialog.eq_sheet_t;
        extras.hover_extra = dialog.hover_extra;
        extras.eq = dialog.eq_state.clone();
        extras.eq_display_bands = dialog.eq_display_bands;
        extras.eq_display_preamp = dialog.eq_display_preamp;
        extras.eq_band_hover_t = dialog.eq_band_hover_t;
        extras.eq_band_drag_t = dialog.eq_band_drag_t;
        extras.eq_preamp_hover_t = dialog.eq_preamp_hover_t;
        extras.eq_preamp_drag_t = dialog.eq_preamp_drag_t;
        extras.eq_enabled_t = dialog.eq_enabled_t;
        extras.eq_intro_t = dialog.eq_intro_t;
        extras.eq_dragging_band = dialog.eq_dragging_band;
        extras.eq_dragging_preamp = dialog.eq_dragging_preamp;
        extras.pressed_extra = dialog.pressed_extra;
        extras.ripple = dialog.ripple;
        extras.controls = dialog.controls.clone();
        extras.show_remaining = dialog.show_remaining;
        extras.anim = Some(dialog.anim.clone());
        let playing_now = self
            .status
            .media
            .as_ref()
            .is_some_and(|media| media.status == status::PlaybackState::Playing);
        if !self.motion.reduced && playing_now {
            let period_s = (self.look.bar_ms(900.0) / 1000.0).max(0.2);
            let t = now
                .saturating_duration_since(dialog.wave_start)
                .as_secs_f32()
                / period_s;
            let wave = (t * std::f32::consts::PI).sin().abs();
            extras.live_dot_alpha = 0.25 + 0.75 * wave;
        } else {
            extras.live_dot_alpha = 1.0;
        }
        if !self.motion.reduced && playing_now {
            if let Some(media) = self.status.media.as_ref() {
                let model_tmp = self.media_dialog_model(now);
                let layout = media_dialog_layout(&model_tmp, &self.look);
                let elapsed = now
                    .saturating_duration_since(dialog.marquee_start)
                    .as_secs_f32();
                let pause_s = self.look.bar_ms(900.0) / 1000.0;
                let scroll_t = (elapsed - pause_s).max(0.0);
                let marquee_params = |text: &str, size: f32, weight: u16| -> (f32, f32) {
                    let trimmed = text.trim();
                    if trimmed.is_empty() {
                        return (0.0, 0.0);
                    }
                    let bare = glint::desktop_widgets::text_width(trimmed, size, weight);
                    if bare <= layout.header_w {
                        return (0.0, 0.0);
                    }
                    let seg = glint::desktop_widgets::text_width(
                        &format!("{trimmed}     \u{2022}     "),
                        size,
                        weight,
                    );
                    if seg <= 1.0 {
                        return (0.0, 0.0);
                    }
                    let dur_s = (self.look.bar_ms((seg * 35.0).max(4000.0)) / 1000.0).max(1.0);
                    (seg, (scroll_t / dur_s) * seg)
                };
                let (ts, to) = marquee_params(&media.title, self.look.fs(16.0).max(13.0), 600);
                let (ars, aro) = marquee_params(&media.artist, self.look.fs(13.0).max(10.5), 420);
                extras.title_marquee_segment = ts;
                extras.title_marquee_offset = to;
                extras.artist_marquee_segment = ars;
                extras.artist_marquee_offset = aro;
            }
        }
        extras
    }

    pub(super) fn close_media_dialog(&mut self) {
        if self.motion.reduced {
            self.destroy_media_dialog();
            return;
        }
        if let Some(dialog) = self.media_dialog.as_mut() {
            if dialog.closing_at.is_none() {
                dialog.closing_at = Some(Instant::now());
                dialog
                    .layer
                    .set_keyboard_interactivity(KeyboardInteractivity::None);
                if let Ok(region) = Region::new(&self.compositor_state) {
                    dialog
                        .layer
                        .wl_surface()
                        .set_input_region(Some(region.wl_region()));
                }
            }
            self.dirty_media_dialog = true;
        } else {
            self.dirty_media_dialog = false;
        }
    }

    pub(super) fn toggle_media_dialog(&mut self) {
        if self
            .media_dialog
            .as_ref()
            .is_some_and(|d| d.closing_at.is_none())
        {
            self.close_media_dialog();
        } else {
            self.open_media_dialog();
        }
    }

    pub(super) fn open_media_dialog(&mut self) {
        self.close_control_centre();
        self.close_clock_dialog();
        self.destroy_screenshot_surface();
        if self.bar_media().is_none() {
            eprintln!("Bwliss: media dialog ignored: no active media player");
            return;
        }
        if self.media_dialog.is_none() {
            if let Err(err) = self.ensure_media_dialog_surface() {
                eprintln!("Bwliss: could not create media dialog: {err}");
                return;
            }
        }
        if let Some(dialog) = self.media_dialog.as_mut() {
            let playing = self
                .status
                .media
                .as_ref()
                .is_some_and(|media| media.status == status::PlaybackState::Playing);
            dialog.hover = None;
            dialog.pressed = None;
            dialog.hover_extra = None;
            dialog.pressed_extra = None;
            dialog.scrub = None;
            dialog.wave_start = Instant::now();
            dialog.closing_at = None;
            dialog.page = MediaDialogPage::Player;
            dialog.page_slides.snap_to(MediaDialogPage::Player.index());
            dialog.anim = MediaDialogAnim::new(playing);
            dialog.volume_percent = None;
            dialog.seek_preview_ms = None;
            dialog.lyrics_scroll_lines = 0;
            dialog.vol_scrub = None;
            dialog.marquee_start = Instant::now();
            dialog.last_position_ms = None;
            dialog.seek_glide = false;
            dialog.seek_guard_until = None;
            dialog.wave_hover_x = None;
            dialog.viz_hover = false;
            dialog.viz_hover_t = 0.0;
            dialog.last_viz_click = None;
            dialog.lyrics_line_active_t.clear();
            dialog.cover_open_with = None;
            dialog.eq_sheet_open = false;
            dialog.eq_sheet_t = 0.0;
            if let Some(worker) = dialog.controls_worker.as_ref() {
                worker.send(status::media_controls::MediaControlCommand::SetTarget {
                    pinned: dialog.active_player.clone(),
                    fallback_name: self.status.media.as_ref().map(|m| m.player.clone()),
                });
            }
        }
        self.refresh_media_dialog_extras();
        self.reset_media_dialog_position();
        self.media_dialog_progress_at = Instant::now();
        self.dirty_media_dialog = true;
        eprintln!("Bwliss: media dialog opened");
    }

    pub(super) fn set_media_dialog_page(&mut self, next: MediaDialogPage) {
        let Some(dialog) = self.media_dialog.as_mut() else {
            return;
        };
        if dialog.page == next {
            return;
        }
        dialog.page = next;
        dialog.page_slides.reduced_motion = self.motion.reduced;
        dialog.page_slides.duration = (self.look.bar_ms(320.0) / 1000.0).max(0.05);
        dialog.page_slides.set_page(next.index());
        self.dirty_media_dialog = true;
    }

    pub(super) fn media_bar_play_rect_hit(&self, x: f32, y: f32) -> bool {
        self.media_bar_control_at(x, y) == Some("play-pause")
    }

    pub(super) fn media_bar_control_at(&self, x: f32, y: f32) -> Option<&'static str> {
        let model = self.bar_model();
        model.media.as_ref()?;
        let layout = crate::render::paint::full_bar_layout_animated(
            &model,
            &self.look,
            &self.motion.bar.snapshot(),
        );
        let play = full_bar_media_play_rect(layout.media?, &self.look)?;
        if play.contains(x, y) {
            return Some("play-pause");
        }
        if self.look.bar.media_style != "controls" || y < play.y || y >= play.bottom() {
            return None;
        }
        let gap = self.look.bar_dp(2.0);
        let width = self.look.bar_dp(24.0);
        if x >= play.x - gap - width && x < play.x - gap {
            return Some(if model.media_can_previous {
                "previous"
            } else {
                ""
            });
        }
        if x >= play.right() + gap && x < play.right() + gap + width {
            return Some(if model.media_can_next { "next" } else { "" });
        }
        None
    }

    pub(super) fn export_cover_png(&self) -> Option<std::path::PathBuf> {
        fn slug(s: &str) -> String {
            let mut out = String::new();
            let mut prev_dash = false;
            for ch in s.chars() {
                if ch.is_ascii_alphanumeric() {
                    out.push(ch.to_ascii_lowercase());
                    prev_dash = false;
                } else if !prev_dash && !out.is_empty() {
                    out.push('-');
                    prev_dash = true;
                }
            }
            out.trim_matches('-').to_owned()
        }
        let asset = self.media_art_asset.as_ref()?;
        let (title, artist) = self
            .status
            .media
            .as_ref()
            .map(|m| (slug(&m.title), slug(&m.artist)))
            .unwrap_or_default();
        let song_part = if title.is_empty() { "unknown" } else { &title };
        let artist_part = if artist.is_empty() {
            "unknown"
        } else {
            &artist
        };
        let filename = format!("tmp---{song_part}--{artist_part}---cover.png");
        let path = std::path::PathBuf::from("/tmp").join(filename);
        let mut buf = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut buf);
        image::ImageEncoder::write_image(
            encoder,
            &asset.pixels,
            asset.width,
            asset.height,
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
        std::fs::write(&path, buf).ok()?;
        Some(path)
    }

    pub(super) fn open_cover_open_with(&mut self) {
        let Some(cover_path) = self.export_cover_png() else {
            return;
        };
        let default_desktop = std::process::Command::new("xdg-mime")
            .args(["query", "default", "image/png"])
            .output()
            .ok()
            .and_then(|o| {
                o.status
                    .success()
                    .then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            })
            .filter(|s| !s.is_empty());
        let mut items: Vec<CoverOpenWithItem> = Vec::new();
        if let Ok(index) = bwliss_shell::apps::AppIndex::discover() {
            let mut candidates: Vec<_> = index
                .entries
                .iter()
                .filter(|entry| {
                    let is_default = default_desktop
                        .as_deref()
                        .is_some_and(|d| entry.id.eq_ignore_ascii_case(d));
                    let is_image_viewer = entry.categories.iter().any(|c| {
                        matches!(
                            c.as_str(),
                            "Graphics" | "Viewer" | "Photography" | "RasterGraphics" | "2DGraphics"
                        )
                    });
                    is_default || is_image_viewer
                })
                .collect();
            candidates.sort_by_key(|entry| {
                let is_default = default_desktop
                    .as_deref()
                    .is_some_and(|d| entry.id.eq_ignore_ascii_case(d));
                (!is_default, entry.name.to_ascii_lowercase())
            });
            for entry in candidates {
                if items.len() >= 8 {
                    break;
                }
                let Ok(argv) = entry.launch_argv() else {
                    continue;
                };
                if argv.is_empty() {
                    continue;
                }
                let is_default = default_desktop
                    .as_deref()
                    .is_some_and(|d| entry.id.eq_ignore_ascii_case(d));
                let icon = (!entry.icon.is_empty())
                    .then(|| self.icons.load(&entry.icon, 64))
                    .flatten();
                items.push(CoverOpenWithItem {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    icon,
                    glyph: "image",
                    default: is_default,
                    target: CoverOpenWithTarget::LaunchDesktop {
                        argv,
                        desktop_id: entry.id.clone(),
                    },
                });
            }
        }
        if items.is_empty() {
            return;
        }
        if let Some(dialog) = self.media_dialog.as_mut() {
            dialog.cover_open_with = Some(CoverOpenWithState {
                items,
                cover_path,
                ui: glint::modal::OpenWithState::default(),
                layout: glint::modal::OpenWithLayout::default(),
                scroll_target: 0.0,
                progress: 0.0,
                last_tick: Instant::now(),
                closing: false,
            });
        }
        self.dirty_media_dialog = true;
    }

    pub(super) fn close_cover_open_with(&mut self) {
        if let Some(dialog) = self.media_dialog.as_mut() {
            if let Some(ow) = dialog.cover_open_with.as_mut() {
                if self.motion.reduced {
                    dialog.cover_open_with = None;
                } else {
                    ow.closing = true;
                    ow.last_tick = Instant::now();
                }
            }
        }
        self.dirty_media_dialog = true;
    }

    pub(super) fn confirm_cover_open_with(&mut self) {
        let info = self
            .media_dialog
            .as_ref()
            .and_then(|d| d.cover_open_with.as_ref())
            .and_then(|ow| {
                ow.items
                    .get(ow.ui.picked)
                    .map(|it| (it.target.clone(), ow.cover_path.clone(), ow.ui.always))
            });
        self.close_cover_open_with();
        let Some((target, cover_path, always)) = info else {
            return;
        };
        match target {
            CoverOpenWithTarget::LaunchDesktop { argv, desktop_id } => {
                if always && !desktop_id.is_empty() {
                    let _ = std::process::Command::new("xdg-mime")
                        .args(["default", &desktop_id, "image/png"])
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn();
                }
                if let Some((prog, args)) = argv.split_first() {
                    let mut cmd = std::process::Command::new(prog);
                    cmd.args(args)
                        .arg(&cover_path)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null());
                    let _ = cmd.spawn();
                }
            }
        }
        self.dirty_media_dialog = true;
    }

    pub(super) fn activate_media_dialog(&mut self, action: MediaDialogAction) {
        match action {
            MediaDialogAction::Cover => {
                if let Some(path) = self.export_cover_png() {
                    let _ = std::process::Command::new("xdg-open")
                        .arg(path)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn();
                }
            }
            MediaDialogAction::Shuffle => {
                let Some(dialog) = self.media_dialog.as_mut() else {
                    return;
                };
                if !dialog.controls.can_set_shuffle() {
                    return;
                }
                let next = !dialog.controls.shuffle.unwrap_or(false);
                dialog.controls.shuffle = Some(next);
                let sent = dialog.controls_worker.as_ref().is_some_and(|w| {
                    w.send(status::media_controls::MediaControlCommand::SetShuffle(
                        next,
                    ))
                });
                if !sent {
                    let instance = dialog.controls_instance.clone();
                    let (_, args) = status::shuffle_args(next, instance.as_deref());
                    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                    let _ = status::spawn_detached("playerctl", &refs);
                }
                self.dirty_media_dialog = true;
            }
            MediaDialogAction::Repeat => {
                let Some(dialog) = self.media_dialog.as_mut() else {
                    return;
                };
                if !dialog.controls.can_set_loop() {
                    return;
                }
                let current = dialog
                    .controls
                    .loop_status
                    .unwrap_or(status::LoopStatus::None);
                let next = current.next();
                dialog.controls.loop_status = Some(next);
                let sent = dialog.controls_worker.as_ref().is_some_and(|w| {
                    w.send(status::media_controls::MediaControlCommand::SetLoop(next))
                });
                if !sent {
                    let instance = dialog.controls_instance.clone();
                    let (_, args) = status::loop_args(next, instance.as_deref());
                    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                    let _ = status::spawn_detached("playerctl", &refs);
                }
                self.dirty_media_dialog = true;
            }
            MediaDialogAction::VolumeMute => {
                let Some(dialog) = self.media_dialog.as_mut() else {
                    return;
                };
                if !dialog.controls.can_set_volume() {
                    return;
                }
                let current = dialog.controls.volume.unwrap_or(0.0);
                let target = if current > 0.005 {
                    dialog.unmute_volume = current;
                    0.0
                } else if dialog.unmute_volume > 0.01 {
                    dialog.unmute_volume
                } else {
                    0.5
                };
                dialog.controls.volume = Some(target);
                dialog.volume_percent = Some(((target * 100.0).round() as u8, Instant::now()));
                if let Some(w) = dialog.controls_worker.as_ref() {
                    w.send(status::media_controls::MediaControlCommand::SetVolume(
                        target,
                    ));
                }
                self.dirty_media_dialog = true;
            }
            MediaDialogAction::ToggleRemaining => {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.show_remaining = !dialog.show_remaining;
                    self.dirty_media_dialog = true;
                }
            }
            MediaDialogAction::Previous => {
                if self
                    .media_dialog
                    .as_ref()
                    .is_some_and(|d| !d.controls.can_go_previous_now())
                {
                    return;
                }
                if let Some(dialog) = self.media_dialog.as_mut() {
                    // Always glide when going back: if the player restarts the
                    // same song at 0:00, both the waveform and timestamp slide
                    // smoothly back to zero instead of snapping or stalling.
                    dialog.seek_glide = true;
                }
                let sent = self
                    .media_dialog
                    .as_ref()
                    .and_then(|d| d.controls_worker.as_ref())
                    .is_some_and(|w| w.send(status::media_controls::MediaControlCommand::Previous));
                if !sent {
                    self.run_media_dialog_command("previous");
                }
                self.dirty_media_dialog = true;
            }
            MediaDialogAction::PlayPause => {
                if self.status.media.is_none()
                    || self
                        .media_dialog
                        .as_ref()
                        .is_some_and(|d| !d.controls.can_toggle_playing())
                {
                    return;
                }
                // Snapshot exact displayed position so pause/resume stays locked
                // with zero jump while waiting for MPRIS status feedback.
                let now = Instant::now();
                let current_pos = self
                    .media_dialog_model(now)
                    .media
                    .and_then(|m| m.position_ms);
                if let (Some(dialog), Some(pos)) = (self.media_dialog.as_mut(), current_pos) {
                    dialog.position_base_ms = pos;
                    dialog.position_base_at = now;
                }
                let sent = self
                    .media_dialog
                    .as_ref()
                    .and_then(|d| d.controls_worker.as_ref())
                    .is_some_and(|w| {
                        w.send(status::media_controls::MediaControlCommand::PlayPause)
                    });
                if !sent && !self.play_pause_active_media() {
                    eprintln!("Bwliss: media play/pause ignored: could not start playerctl");
                }
                self.dirty_media_dialog = true;
            }
            MediaDialogAction::Next => {
                if self
                    .media_dialog
                    .as_ref()
                    .is_some_and(|d| !d.controls.can_go_next_now())
                {
                    return;
                }
                let sent = self
                    .media_dialog
                    .as_ref()
                    .and_then(|d| d.controls_worker.as_ref())
                    .is_some_and(|w| w.send(status::media_controls::MediaControlCommand::Next));
                if !sent {
                    self.run_media_dialog_command("next");
                }
            }
            MediaDialogAction::Close | MediaDialogAction::Outside => self.close_media_dialog(),
            MediaDialogAction::Noop | MediaDialogAction::Seek | MediaDialogAction::VolumeSlider => {
            }
        }
    }

    pub(super) fn run_media_dialog_command(&mut self, command: &str) {
        if self.status.media.is_none() {
            return;
        }
        if !self.send_active_media_command(command) {
            eprintln!("Bwliss: media {command} ignored: could not start playerctl");
        }
    }

    pub(super) fn media_dialog_key(&mut self, event: &KeyEvent) {
        let Some((page, eq_open, ow_closing)) = self.media_dialog.as_ref().map(|dialog| {
            (
                dialog.page,
                dialog.eq_sheet_open,
                dialog.cover_open_with.as_ref().map(|ow| ow.closing),
            )
        }) else {
            return;
        };
        if let Some(closing) = ow_closing {
            if closing {
                return;
            }
            let key = match event.keysym {
                Keysym::Escape => Some(glint::modal::OpenWithKey::Escape),
                Keysym::Return => Some(glint::modal::OpenWithKey::Enter),
                Keysym::Up => Some(glint::modal::OpenWithKey::Up),
                Keysym::Down => Some(glint::modal::OpenWithKey::Down),
                Keysym::Home => Some(glint::modal::OpenWithKey::Home),
                Keysym::End => Some(glint::modal::OpenWithKey::End),
                Keysym::space => Some(glint::modal::OpenWithKey::Space),
                _ => event
                    .utf8
                    .as_deref()
                    .and_then(|s| s.chars().next())
                    .filter(|c| !c.is_control())
                    .map(glint::modal::OpenWithKey::Char),
            };
            if let Some(key) = key {
                let outcome = if let Some(dialog) = self.media_dialog.as_mut() {
                    if let Some(ow) = dialog.cover_open_with.as_mut() {
                        let apps: Vec<glint::modal::OpenWithApp<'_>> = ow
                            .items
                            .iter()
                            .map(|it| glint::modal::OpenWithApp {
                                id: &it.id,
                                name: &it.name,
                                icon: None,
                                glyph: it.glyph,
                                default: it.default,
                            })
                            .collect();
                        let out = ow.ui.handle_key(key, &apps);
                        let max_scroll = ow.items.len().saturating_sub(4) as f32;
                        let picked = ow.ui.picked as f32;
                        if picked < ow.scroll_target {
                            ow.scroll_target = picked;
                        } else if picked >= ow.scroll_target + 4.0 {
                            ow.scroll_target = (picked - 3.0).min(max_scroll);
                        }
                        out
                    } else {
                        glint::modal::ModalOutcome::Unhandled
                    }
                } else {
                    glint::modal::ModalOutcome::Unhandled
                };
                match outcome {
                    glint::modal::ModalOutcome::Cancel => self.close_cover_open_with(),
                    glint::modal::ModalOutcome::Confirm => self.confirm_cover_open_with(),
                    _ => self.dirty_media_dialog = true,
                }
            }
            return;
        }
        if event.keysym == Keysym::Escape {
            if eq_open {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.eq_sheet_open = false;
                }
                self.dirty_media_dialog = true;
            } else if page != MediaDialogPage::Player {
                self.set_media_dialog_page(MediaDialogPage::Player);
            } else {
                self.close_media_dialog();
            }
            return;
        }
        if event.keysym == Keysym::Tab {
            if eq_open {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.eq_sheet_open = false;
                }
                self.dirty_media_dialog = true;
                return;
            }
            let next = match page {
                MediaDialogPage::Player => MediaDialogPage::Lyrics,
                MediaDialogPage::Lyrics => MediaDialogPage::Queue,
                MediaDialogPage::Queue | MediaDialogPage::Equalizer => MediaDialogPage::Player,
            };
            self.set_media_dialog_page(next);
            self.refresh_media_dialog_extras();
            self.dirty_media_dialog = true;
            return;
        }
        if let Some(text) = event.utf8.as_deref() {
            match text {
                "e" | "E" => {
                    if eq_open {
                        if let Some(dialog) = self.media_dialog.as_mut() {
                            dialog.eq_sheet_open = false;
                        }
                    } else {
                        self.activate_media_extra(MediaDialogExtraAction::OpenEqualizer);
                    }
                    self.dirty_media_dialog = true;
                    return;
                }
                "l" | "L" => {
                    let next = if page == MediaDialogPage::Lyrics {
                        MediaDialogPage::Player
                    } else {
                        MediaDialogPage::Lyrics
                    };
                    self.set_media_dialog_page(next);
                    self.refresh_media_dialog_extras();
                    self.dirty_media_dialog = true;
                    return;
                }
                "q" | "Q" => {
                    let next = if page == MediaDialogPage::Queue {
                        MediaDialogPage::Player
                    } else {
                        MediaDialogPage::Queue
                    };
                    self.set_media_dialog_page(next);
                    self.refresh_media_dialog_extras();
                    self.dirty_media_dialog = true;
                    return;
                }
                "s" | "S" => {
                    self.activate_media_dialog(MediaDialogAction::Shuffle);
                    return;
                }
                "r" | "R" => {
                    self.activate_media_dialog(MediaDialogAction::Repeat);
                    return;
                }
                "m" | "M" => {
                    self.activate_media_dialog(MediaDialogAction::VolumeMute);
                    return;
                }
                _ => {}
            }
        }
        if page == MediaDialogPage::Lyrics {
            if matches!(event.keysym, Keysym::Up | Keysym::Down) {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    let synced = dialog
                        .lyrics
                        .as_ref()
                        .is_none_or(|state| state.lyrics.synced);
                    if !synced {
                        let delta = if event.keysym == Keysym::Down {
                            1isize
                        } else {
                            -1
                        };
                        let max_scroll = dialog
                            .lyrics
                            .as_ref()
                            .map_or(0, |state| state.lyrics.lines.len().saturating_sub(1));
                        dialog.lyrics_scroll_lines = dialog
                            .lyrics_scroll_lines
                            .saturating_add_signed(delta)
                            .min(max_scroll);
                        self.dirty_media_dialog = true;
                    }
                }
                return;
            }
        }
        let action = match event.keysym {
            Keysym::space | Keysym::Return => MediaDialogAction::PlayPause,
            Keysym::Left => MediaDialogAction::Previous,
            Keysym::Right => MediaDialogAction::Next,
            _ => return,
        };
        self.activate_media_dialog(action);
    }

    pub(super) fn active_media_instance(&self) -> Option<String> {
        self.active_media_instance_pinned(None)
    }

    pub(super) fn active_media_instance_pinned(&self, pinned: Option<&str>) -> Option<String> {
        let players = status::list_players();
        if players.is_empty() {
            return None;
        }
        let pinned = pinned.map(str::to_owned).or_else(|| {
            self.media_dialog
                .as_ref()
                .and_then(|d| d.active_player.clone())
        });
        if let Some(index) = status::select_active_player(&players, pinned.as_deref()) {
            return Some(players[index].instance.clone());
        }
        let name = self.status.media.as_ref()?.player.clone();
        players
            .iter()
            .find(|p| p.name == name || p.instance == name)
            .map(|p| p.instance.clone())
    }

    pub(super) fn send_active_media_command(&self, command: &str) -> bool {
        match self.active_media_instance() {
            Some(instance) => status::send_media_command_for(&instance, command),
            None => status::send_media_command(command),
        }
    }

    pub(super) fn play_pause_active_media(&self) -> bool {
        match self.active_media_instance() {
            Some(instance) => status::media_play_pause_for(&instance),
            None => status::media_play_pause(),
        }
    }

    pub(super) fn media_dialog_cycle_player(&mut self, direction: i32) {
        if let Some(dialog) = self.media_dialog.as_mut() {
            if dialog.players.is_empty() {
                return;
            }
            let current =
                status::select_active_player(&dialog.players, dialog.active_player.as_deref())
                    .unwrap_or(0) as i32;
            let len = dialog.players.len() as i32;
            let next = ((current + direction) % len + len) % len;
            let instance = dialog.players[next as usize].instance.clone();
            dialog.active_player = Some(instance.clone());
            if let Some(w) = dialog.controls_worker.as_ref() {
                w.send(status::media_controls::MediaControlCommand::SetTarget {
                    pinned: Some(instance.clone()),
                    fallback_name: None,
                });
            }
            if self.status_service.select_player(Some(&instance)) {
                self.refresh_media_dialog_extras();
                self.dirty_media_dialog = true;
            }
        }
    }

    pub(super) fn media_dialog_wheel(&mut self, x: f32, y: f32, vertical: (f32, f32)) {
        let (notches, scroll_lines) = vertical;
        let Some(dialog) = self.media_dialog.as_ref() else {
            return;
        };
        if !panel_pointer_settled(
            dialog.wave_start,
            dialog.closing_at,
            Instant::now(),
            &self.look,
            self.motion.reduced,
        ) {
            return;
        }
        if let Some(ow) = dialog.cover_open_with.as_ref() {
            if ow.closing {
                return;
            }
            let max_scroll = ow.items.len().saturating_sub(4) as f32;
            if max_scroll > 0.0 {
                let delta = notches * 0.75;
                if let Some(dialog) = self.media_dialog.as_mut() {
                    if let Some(ow) = dialog.cover_open_with.as_mut() {
                        ow.scroll_target = (ow.scroll_target + delta).clamp(0.0, max_scroll);
                    }
                }
                self.dirty_media_dialog = true;
            }
            return;
        }
        if dialog.eq_sheet_open {
            let Some(layout) = self.media_dialog_layout_at() else {
                return;
            };
            let eq_layout = crate::media_dialog::eq_view_layout(&layout, &self.look);
            let step = (notches * 0.5).clamp(-3.0, 3.0);
            if step.abs() < 0.05 {
                return;
            }
            if let Some(dialog) = self.media_dialog.as_mut() {
                if let Some(band_idx) = eq_layout.band_slots.iter().position(|r| r.contains(x, y)) {
                    let next = (dialog.eq_state.bands[band_idx] + step)
                        .clamp(status::equalizer::EQ_MIN_DB, status::equalizer::EQ_MAX_DB);
                    dialog.eq_state.bands[band_idx] = (next * 2.0).round() * 0.5;
                    dialog.eq_state.preset = dialog.eq_state.matched_preset_name().to_owned();
                    dialog
                        .eq_worker
                        .send(status::equalizer::EqCommand::ApplyDebounced(
                            dialog.eq_state.clone(),
                        ));
                    self.dirty_media_dialog = true;
                    return;
                }
                if eq_layout.preamp_hit.contains(x, y) || eq_layout.preamp_row.contains(x, y) {
                    let next = (dialog.eq_state.preamp_db + step)
                        .clamp(status::equalizer::EQ_MIN_DB, status::equalizer::EQ_MAX_DB);
                    dialog.eq_state.preamp_db = (next * 2.0).round() * 0.5;
                    dialog
                        .eq_worker
                        .send(status::equalizer::EqCommand::ApplyDebounced(
                            dialog.eq_state.clone(),
                        ));
                    self.dirty_media_dialog = true;
                }
            }
            return;
        }
        if dialog.page == MediaDialogPage::Lyrics {
            let now = Instant::now();
            let synced = dialog
                .lyrics
                .as_ref()
                .is_none_or(|state| state.lyrics.synced);
            if synced {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    // Natural-scroll-aligned pixel scrolling for both wheel
                    // and touchpad deltas on synced lyrics; auto-resumes
                    // following playback after 4s of inactivity.
                    let delta_px = notches * self.look.dp(48.0);
                    if delta_px.abs() > 0.01 {
                        let base = dialog.lyrics_manual_px.unwrap_or(dialog.anim.lyrics_scroll);
                        let next = (base + delta_px).max(0.0);
                        dialog.lyrics_manual_px = Some(next);
                        dialog.lyrics_scroll_at = Some(now);
                        self.dirty_media_dialog = true;
                    }
                }
            } else {
                let max_scroll = dialog
                    .lyrics
                    .as_ref()
                    .map_or(0, |state| state.lyrics.lines.len().saturating_sub(1));
                if let Some(dialog) = self.media_dialog.as_mut() {
                    // Accumulate fractional notches: touchpad micro-
                    // events used to step a whole line each (or none).
                    let (steps, remainder) =
                        glint::scroll::accumulate_steps(dialog.lyrics_wheel_accum, notches);
                    dialog.lyrics_wheel_accum = remainder;
                    if steps != 0 {
                        dialog.lyrics_scroll_lines = dialog
                            .lyrics_scroll_lines
                            .saturating_add_signed(-(steps as isize))
                            .min(max_scroll);
                    }
                    dialog.lyrics_scroll_at = Some(now);
                    self.dirty_media_dialog = true;
                }
            }
            return;
        }
        let Some(layout) = self.media_dialog_layout_at() else {
            return;
        };
        let now = Instant::now();
        let over_progress = y >= layout.progress.y - self.look.dp(12.0)
            && y <= layout.progress.bottom() + self.look.dp(18.0);
        let _ = x;
        let _ = scroll_lines;
        if over_progress {
            let can_seek = self
                .media_dialog
                .as_ref()
                .is_some_and(|d| d.controls.can_seek_now());
            if !can_seek {
                return;
            }
            let (position, length) = self
                .status
                .media
                .as_ref()
                .map(|m| (m.position_ms.unwrap_or(0), m.length_ms))
                .unwrap_or((0, None));
            let result = self.media_dialog.as_mut().and_then(|dialog| {
                status::wheel_seek_step(&mut dialog.wheel, notches, position, length)
            });
            if let Some((target, command)) = result {
                let sent = self
                    .media_dialog
                    .as_ref()
                    .and_then(|d| d.controls_worker.as_ref())
                    .is_some_and(|w| {
                        w.send(status::media_controls::MediaControlCommand::SeekMs(target))
                    });
                if sent || status::send_wheel_command(command) {
                    if !sent {
                        self.status_service.seek(target as f64 / 1000.0);
                    }
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.seek_preview_ms = Some((target, now));
                        dialog.position_base_ms = target;
                        dialog.position_base_at = now;
                        dialog.seek_glide = true;
                        dialog.seek_guard_until = Some(now + Duration::from_millis(650));
                    }
                }
                self.dirty_media_dialog = true;
            }
        } else if let Some(player_vol) = self
            .media_dialog
            .as_ref()
            .filter(|d| d.controls.can_set_volume())
            .and_then(|d| d.controls.volume)
        {
            let current = (player_vol.clamp(0.0, 1.0) * 100.0).round() as u8;
            let command = self
                .media_dialog
                .as_mut()
                .and_then(|dialog| status::wheel_volume_step(&mut dialog.wheel, notches, current));
            if let Some(status::WheelCommand::PlayerVolume(percent)) = command {
                let next_vol = f64::from(percent.min(100)) / 100.0;
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.controls.volume = Some(next_vol);
                    if next_vol > 0.01 {
                        dialog.unmute_volume = next_vol;
                    }
                    dialog.volume_percent = Some((percent, now));
                    if let Some(w) = dialog.controls_worker.as_ref() {
                        w.send(status::media_controls::MediaControlCommand::SetVolume(
                            next_vol,
                        ));
                    }
                }
                self.dirty_media_dialog = true;
            }
        } else {
            let current = self
                .status
                .audio
                .as_ref()
                .map_or(50, |audio| audio.volume_percent.min(100));
            let command = self
                .media_dialog
                .as_mut()
                .and_then(|dialog| status::wheel_volume_step(&mut dialog.wheel, notches, current));
            if let Some(command) = command {
                let percent = match command {
                    status::WheelCommand::PlayerVolume(percent)
                    | status::WheelCommand::SinkVolume(percent) => percent,
                    _ => current,
                };
                let mut sent = status::send_wheel_command(command);
                if !sent {
                    sent = status::send_wheel_command(status::WheelCommand::SinkVolume(percent));
                }
                if sent {
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.volume_percent = Some((percent, now));
                    }
                    self.dirty_media_dialog = true;
                }
            }
        }
    }

    pub(super) fn activate_media_extra(&mut self, action: MediaDialogExtraAction) {
        match action {
            MediaDialogExtraAction::None => {}
            MediaDialogExtraAction::Back => {
                if self.media_dialog.as_ref().is_some_and(|d| d.eq_sheet_open) {
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.eq_sheet_open = false;
                        dialog.pressed_extra = None;
                        dialog.hover_extra = None;
                    }
                    self.dirty_media_dialog = true;
                } else {
                    self.set_media_dialog_page(MediaDialogPage::Player);
                }
            }
            MediaDialogExtraAction::OpenLyrics => {
                self.set_media_dialog_page(MediaDialogPage::Lyrics);
                self.refresh_media_dialog_extras();
            }
            MediaDialogExtraAction::OpenQueue => {
                self.set_media_dialog_page(MediaDialogPage::Queue);
                self.refresh_media_dialog_extras();
            }
            MediaDialogExtraAction::OpenEqualizer => {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.eq_sheet_open = true;
                    dialog.eq_intro_t = if self.motion.reduced { 1.0 } else { 0.0 };
                    dialog
                        .eq_worker
                        .send(status::equalizer::EqCommand::EnsureRunning);
                }
                self.dirty_media_dialog = true;
            }
            MediaDialogExtraAction::EqToggleEnabled => {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.eq_state.enabled = !dialog.eq_state.enabled;
                    dialog
                        .eq_worker
                        .send(status::equalizer::EqCommand::ApplyNow(
                            dialog.eq_state.clone(),
                        ));
                }
                self.dirty_media_dialog = true;
            }
            MediaDialogExtraAction::EqReset => {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog
                        .eq_state
                        .apply_preset(&status::equalizer::BUILTIN_PRESETS[0]);
                    dialog
                        .eq_worker
                        .send(status::equalizer::EqCommand::ApplyNow(
                            dialog.eq_state.clone(),
                        ));
                }
                self.dirty_media_dialog = true;
            }
            MediaDialogExtraAction::EqOpenEasyEffects => {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog
                        .eq_worker
                        .send(status::equalizer::EqCommand::OpenEasyEffectsUi);
                }
            }
            MediaDialogExtraAction::EqPreset(idx) => {
                if let Some(preset) = status::equalizer::BUILTIN_PRESETS.get(idx) {
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.eq_state.apply_preset(preset);
                        dialog
                            .eq_worker
                            .send(status::equalizer::EqCommand::ApplyNow(
                                dialog.eq_state.clone(),
                            ));
                    }
                    self.dirty_media_dialog = true;
                }
            }
            MediaDialogExtraAction::EqBand(_) | MediaDialogExtraAction::EqPreamp => {}
            MediaDialogExtraAction::SeekLyricMs(ms) => {
                if self.status_service.seek(ms as f64 / 1000.0) {
                    let now = Instant::now();
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.position_base_ms = ms;
                        dialog.position_base_at = now;
                        dialog.seek_glide = true;
                        dialog.seek_guard_until = Some(now + Duration::from_millis(650));
                        if let Some(lyrics) = dialog.lyrics.as_mut() {
                            lyrics.update(ms);
                        }
                    }
                }
                self.dirty_media_dialog = true;
            }
            MediaDialogExtraAction::CyclePlayer => {
                self.media_dialog_cycle_player(1);
            }
            MediaDialogExtraAction::SelectPlayer(index) => {
                let instance = self
                    .media_dialog
                    .as_ref()
                    .and_then(|dialog| dialog.players.get(index))
                    .map(|player| player.instance.clone());
                if let Some(instance) = instance {
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.active_player = Some(instance.clone());
                        if let Some(w) = dialog.controls_worker.as_ref() {
                            w.send(status::media_controls::MediaControlCommand::SetTarget {
                                pinned: Some(instance.clone()),
                                fallback_name: None,
                            });
                        }
                    }
                    if self.status_service.select_player(Some(&instance)) {
                        self.refresh_media_dialog_extras();
                    }
                    self.dirty_media_dialog = true;
                }
            }
            MediaDialogExtraAction::SelectQueueEntry(_index) => {
                self.dirty_media_dialog = true;
            }
        }
    }

    pub(super) fn media_dialog_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let Some(surface) = self.media_dialog.as_ref() else {
            return;
        };
        if !surface.configured {
            return;
        }
        // Ignore input while closing or entering, matching the
        // notification surface's `input_settled` gate. Toggling
        // from the bar still interrupts either animation.
        if !panel_pointer_settled(
            surface.wave_start,
            surface.closing_at,
            Instant::now(),
            &self.look,
            self.motion.reduced,
        ) {
            return;
        }
        let (x, y) = (position.0 as f32, position.1 as f32);
        let Some(layout) = self.media_dialog_layout_at() else {
            return;
        };
        let now = Instant::now();
        // Centered OpenWith popup (triggered by clicking the album cover) takes priority.
        if let Some(ow) = self
            .media_dialog
            .as_ref()
            .and_then(|d| d.cover_open_with.as_ref())
        {
            if ow.closing {
                return;
            }
            match kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        if let Some(ow) = dialog.cover_open_with.as_mut() {
                            let new_hover = ow
                                .layout
                                .rows
                                .iter()
                                .position(|r| r.w > 0.5 && r.h > 0.5 && r.contains(x, y));
                            let new_confirm = ow.layout.confirm.is_some_and(|r| r.contains(x, y));
                            let new_cancel = ow.layout.cancel.is_some_and(|r| r.contains(x, y));
                            let new_always = ow.layout.always.is_some_and(|r| r.contains(x, y));
                            if ow.ui.hover != new_hover
                                || ow.ui.hover_confirm != new_confirm
                                || ow.ui.hover_cancel != new_cancel
                                || ow.ui.hover_always != new_always
                            {
                                ow.ui.hover = new_hover;
                                ow.ui.hover_confirm = new_confirm;
                                ow.ui.hover_cancel = new_cancel;
                                ow.ui.hover_always = new_always;
                                self.dirty_media_dialog = true;
                            }
                        }
                    }
                }
                PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                    enum OwAct {
                        None,
                        Close,
                        Confirm,
                        ToggleAlways,
                        Pick(usize),
                    }
                    let act = {
                        let ow = self
                            .media_dialog
                            .as_ref()
                            .unwrap()
                            .cover_open_with
                            .as_ref()
                            .unwrap();
                        if ow.layout.cancel.is_some_and(|r| r.contains(x, y))
                            || !ow.layout.card.contains(x, y)
                        {
                            OwAct::Close
                        } else if ow.layout.confirm.is_some_and(|r| r.contains(x, y)) {
                            OwAct::Confirm
                        } else if ow.layout.always.is_some_and(|r| r.contains(x, y)) {
                            OwAct::ToggleAlways
                        } else if let Some(idx) = ow
                            .layout
                            .rows
                            .iter()
                            .position(|r| r.w > 0.5 && r.h > 0.5 && r.contains(x, y))
                        {
                            OwAct::Pick(idx)
                        } else {
                            OwAct::None
                        }
                    };
                    match act {
                        OwAct::Close => self.close_cover_open_with(),
                        OwAct::Confirm => self.confirm_cover_open_with(),
                        OwAct::ToggleAlways => {
                            if let Some(dialog) = self.media_dialog.as_mut() {
                                if let Some(ow) = dialog.cover_open_with.as_mut() {
                                    ow.ui.always = !ow.ui.always;
                                }
                            }
                            self.dirty_media_dialog = true;
                        }
                        OwAct::Pick(idx) => {
                            let same = self
                                .media_dialog
                                .as_ref()
                                .and_then(|d| d.cover_open_with.as_ref())
                                .is_some_and(|ow| ow.ui.picked == idx);
                            if let Some(dialog) = self.media_dialog.as_mut() {
                                if let Some(ow) = dialog.cover_open_with.as_mut() {
                                    ow.ui.picked = idx;
                                }
                            }
                            if same {
                                self.confirm_cover_open_with();
                            } else {
                                self.dirty_media_dialog = true;
                            }
                        }
                        OwAct::None => {}
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let notches = glint::scroll::axis_notches(
                        vertical.absolute,
                        vertical.discrete,
                        vertical.value120,
                    );
                    self.media_dialog_wheel(x, y, (notches, 0.0));
                }
                _ => {}
            }
            return;
        }
        let (page, eq_open) = self
            .media_dialog
            .as_ref()
            .map_or((MediaDialogPage::Player, false), |dialog| {
                (dialog.page, dialog.eq_sheet_open)
            });
        let extras = self.media_dialog_extras(now);
        let extra_hit = if eq_open {
            crate::media_dialog::hit_eq_sheet(&layout, &self.look, x, y)
        } else {
            hit_media_dialog_extras(&layout, &extras, &self.look, x, y)
        };
        let mut hit = hit_media_dialog_with_controls(&layout, &extras.controls, &self.look, x, y);
        if eq_open && hit != MediaDialogAction::Outside {
            hit = MediaDialogAction::Noop;
        } else if extra_hit != MediaDialogExtraAction::None
            || (page != MediaDialogPage::Player
                && hit != MediaDialogAction::Outside
                && hit != MediaDialogAction::Close)
        {
            hit = MediaDialogAction::Noop;
        }
        let length = self
            .status
            .media
            .as_ref()
            .and_then(|m| m.length_ms)
            .unwrap_or(0);
        if length == 0 && hit == MediaDialogAction::Seek {
            hit = MediaDialogAction::Noop;
        }
        let over_viz = !eq_open
            && page == MediaDialogPage::Player
            && layout.viz_strip.is_some_and(|r| {
                x >= r.x - self.look.dp(6.0)
                    && x <= r.right() + self.look.dp(6.0)
                    && y >= r.y - self.look.dp(4.0)
                    && y <= r.bottom() + self.look.dp(4.0)
            });
        let fraction = crate::render::slider::fraction_at(layout.progress, self.look.dp(4.0), x);
        let vol_fraction =
            crate::render::slider::fraction_at(layout.volume_slider, self.look.dp(4.0), x) as f64;
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if eq_open {
                    let eq_layout = crate::media_dialog::eq_view_layout(&layout, &self.look);
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        if let Some(band_idx) = dialog.eq_dragging_band {
                            let db =
                                crate::media_dialog::eq_db_at_y(eq_layout.band_tracks[band_idx], y);
                            if (dialog.eq_state.bands[band_idx] - db).abs() > 0.01 {
                                dialog.eq_state.bands[band_idx] = db;
                                dialog.eq_display_bands[band_idx] = db;
                                dialog.eq_state.preset =
                                    dialog.eq_state.matched_preset_name().to_owned();
                                dialog.eq_worker.send(
                                    status::equalizer::EqCommand::ApplyDebounced(
                                        dialog.eq_state.clone(),
                                    ),
                                );
                            }
                            self.dirty_media_dialog = true;
                            return;
                        }
                        if dialog.eq_dragging_preamp {
                            let db = crate::media_dialog::eq_preamp_at_x(eq_layout.preamp_track, x);
                            if (dialog.eq_state.preamp_db - db).abs() > 0.01 {
                                dialog.eq_state.preamp_db = db;
                                dialog.eq_display_preamp = db;
                                dialog.eq_worker.send(
                                    status::equalizer::EqCommand::ApplyDebounced(
                                        dialog.eq_state.clone(),
                                    ),
                                );
                            }
                            self.dirty_media_dialog = true;
                            return;
                        }
                    }
                }
                if page == MediaDialogPage::Lyrics {
                    let body = crate::media_dialog::page_body_rect(&layout, &self.look);
                    let in_sb = x >= body.right() - self.look.dp(14.0)
                        && x <= body.right() + self.look.dp(10.0)
                        && y >= body.y
                        && y <= body.bottom();
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.lyrics_sb_hover = in_sb || dialog.lyrics_sb_dragging;
                        if dialog.lyrics_sb_dragging {
                            let frac = ((y - body.y) / body.h.max(1.0)).clamp(0.0, 1.0);
                            if let Some(state) = dialog.lyrics.as_ref() {
                                let est_h = (state.lyrics.lines.len() as f32 * self.look.dp(42.0)
                                    - body.h)
                                    .max(0.0);
                                dialog.lyrics_manual_px = Some(frac * est_h);
                                dialog.lyrics_scroll_lines =
                                    ((frac * (state.lyrics.lines.len().saturating_sub(1)) as f32)
                                        .round()) as usize;
                            }
                            dialog.lyrics_scroll_at = Some(now);
                            self.dirty_media_dialog = true;
                            return;
                        }
                    }
                }
                let hover = hit.is_control().then_some(hit);
                let hover_extra = (extra_hit != MediaDialogExtraAction::None).then_some(extra_hit);
                if let Some(dialog) = self.media_dialog.as_mut() {
                    if dialog.viz_hover != over_viz {
                        dialog.viz_hover = over_viz;
                        self.dirty_media_dialog = true;
                    }
                    if hit == MediaDialogAction::Seek || dialog.scrub.is_some() {
                        dialog.wave_hover_x = Some(x);
                        self.dirty_media_dialog = true;
                    } else if dialog.wave_hover_x.take().is_some() {
                        self.dirty_media_dialog = true;
                    }
                    if dialog.scrub.is_some() {
                        dialog.scrub = Some(fraction);
                        self.dirty_media_dialog = true;
                    }
                    if dialog.vol_scrub.is_some() && dialog.controls.can_set_volume() {
                        let clamped = vol_fraction.clamp(0.0, 1.0);
                        dialog.vol_scrub = Some(clamped);
                        dialog.controls.volume = Some(clamped);
                        dialog.volume_percent = Some(((clamped * 100.0).round() as u8, now));
                        if let Some(w) = dialog.controls_worker.as_ref() {
                            w.send(status::media_controls::MediaControlCommand::SetVolume(
                                clamped,
                            ));
                        }
                        self.dirty_media_dialog = true;
                    }
                    if dialog.hover != hover || dialog.hover_extra != hover_extra {
                        dialog.hover = hover;
                        dialog.hover_extra = hover_extra;
                        self.dirty_media_dialog = true;
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    if dialog.eq_dragging_band.take().is_some() || dialog.eq_dragging_preamp {
                        dialog.eq_dragging_preamp = false;
                        dialog
                            .eq_worker
                            .send(status::equalizer::EqCommand::ApplyNow(
                                dialog.eq_state.clone(),
                            ));
                    }
                    dialog.scrub = None;
                    dialog.vol_scrub = None;
                    dialog.wave_hover_x = None;
                    dialog.viz_hover = false;
                    dialog.lyrics_sb_hover = false;
                    dialog.lyrics_sb_dragging = false;
                    let changed = dialog.hover.take().is_some()
                        | dialog.pressed.take().is_some()
                        | dialog.hover_extra.take().is_some()
                        | dialog.pressed_extra.take().is_some();
                    if changed {
                        self.dirty_media_dialog = true;
                    }
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_RIGHT => {
                if !eq_open && layout.cover.contains(x, y) {
                    self.open_cover_open_with();
                    return;
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if eq_open {
                    let eq_layout = crate::media_dialog::eq_view_layout(&layout, &self.look);
                    if let Some(band_idx) =
                        eq_layout.band_slots.iter().position(|r| r.contains(x, y))
                    {
                        if let Some(dialog) = self.media_dialog.as_mut() {
                            let is_dbl =
                                dialog.last_eq_band_click.is_some_and(|(prev_i, prev_at)| {
                                    prev_i == band_idx
                                        && now.saturating_duration_since(prev_at)
                                            < Duration::from_millis(350)
                                });
                            if is_dbl {
                                dialog.last_eq_band_click = None;
                                dialog.eq_state.bands[band_idx] = 0.0;
                                dialog.eq_state.preset =
                                    dialog.eq_state.matched_preset_name().to_owned();
                                dialog
                                    .eq_worker
                                    .send(status::equalizer::EqCommand::ApplyNow(
                                        dialog.eq_state.clone(),
                                    ));
                            } else {
                                dialog.last_eq_band_click = Some((band_idx, now));
                                let db = crate::media_dialog::eq_db_at_y(
                                    eq_layout.band_tracks[band_idx],
                                    y,
                                );
                                dialog.eq_dragging_band = Some(band_idx);
                                dialog.eq_state.bands[band_idx] = db;
                                dialog.eq_display_bands[band_idx] = db;
                                dialog.eq_state.preset =
                                    dialog.eq_state.matched_preset_name().to_owned();
                                dialog.eq_worker.send(
                                    status::equalizer::EqCommand::ApplyDebounced(
                                        dialog.eq_state.clone(),
                                    ),
                                );
                            }
                            self.dirty_media_dialog = true;
                        }
                        return;
                    }
                    if eq_layout.preamp_hit.contains(x, y) {
                        if let Some(dialog) = self.media_dialog.as_mut() {
                            let db = crate::media_dialog::eq_preamp_at_x(eq_layout.preamp_track, x);
                            dialog.eq_dragging_preamp = true;
                            dialog.eq_state.preamp_db = db;
                            dialog.eq_display_preamp = db;
                            dialog
                                .eq_worker
                                .send(status::equalizer::EqCommand::ApplyDebounced(
                                    dialog.eq_state.clone(),
                                ));
                            self.dirty_media_dialog = true;
                        }
                        return;
                    }
                }
                if over_viz {
                    let opened_eq = if let Some(dialog) = self.media_dialog.as_mut() {
                        let is_dbl = dialog.last_viz_click.is_some_and(|at| {
                            now.saturating_duration_since(at) < Duration::from_millis(360)
                        });
                        if is_dbl {
                            dialog.last_viz_click = None;
                            true
                        } else {
                            dialog.last_viz_click = Some(now);
                            false
                        }
                    } else {
                        false
                    };
                    if opened_eq {
                        self.activate_media_extra(MediaDialogExtraAction::OpenEqualizer);
                    }
                    return;
                }
                if page == MediaDialogPage::Lyrics {
                    let body = crate::media_dialog::page_body_rect(&layout, &self.look);
                    if x >= body.right() - self.look.dp(14.0)
                        && x <= body.right() + self.look.dp(10.0)
                        && y >= body.y
                        && y <= body.bottom()
                    {
                        if let Some(dialog) = self.media_dialog.as_mut() {
                            dialog.lyrics_sb_dragging = true;
                            dialog.lyrics_sb_hover = true;
                            let frac = ((y - body.y) / body.h.max(1.0)).clamp(0.0, 1.0);
                            if let Some(state) = dialog.lyrics.as_ref() {
                                let est_h = (state.lyrics.lines.len() as f32 * self.look.dp(42.0)
                                    - body.h)
                                    .max(0.0);
                                dialog.lyrics_manual_px = Some(frac * est_h);
                                dialog.lyrics_scroll_lines =
                                    ((frac * (state.lyrics.lines.len().saturating_sub(1)) as f32)
                                        .round()) as usize;
                            }
                            dialog.lyrics_scroll_at = Some(now);
                            self.dirty_media_dialog = true;
                        }
                        return;
                    }
                }
                if extra_hit != MediaDialogExtraAction::None {
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.hover = None;
                        dialog.pressed = None;
                        dialog.hover_extra = Some(extra_hit);
                        dialog.pressed_extra = Some(extra_hit);
                        if page == MediaDialogPage::Player {
                            let (lyrics, queue) =
                                crate::media_dialog::player_page_buttons(&layout, &self.look);
                            let rect = match extra_hit {
                                MediaDialogExtraAction::OpenLyrics => Some(lyrics),
                                MediaDialogExtraAction::OpenQueue => Some(queue),
                                MediaDialogExtraAction::CyclePlayer => Some(layout.source_chip),
                                _ => None,
                            };
                            if let Some(rect) = rect {
                                dialog.ripple = MediaRippleHit::Extra(extra_hit).start(
                                    (x - rect.x, y - rect.y),
                                    self.motion.reduced,
                                    self.look.ms(1000.0) / 1000.0,
                                );
                                dialog.ripple_last = Instant::now();
                            }
                        }
                        self.dirty_media_dialog = true;
                    }
                    return;
                }
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.hover = hit.is_control().then_some(hit);
                    dialog.pressed = Some(hit);
                    dialog.hover_extra = None;
                    dialog.pressed_extra = None;
                    dialog.scrub = (hit == MediaDialogAction::Seek).then_some(fraction);
                    if hit == MediaDialogAction::VolumeSlider && dialog.controls.can_set_volume() {
                        let clamped = vol_fraction.clamp(0.0, 1.0);
                        dialog.vol_scrub = Some(clamped);
                        dialog.controls.volume = Some(clamped);
                        if clamped > 0.01 {
                            dialog.unmute_volume = clamped;
                        }
                        dialog.volume_percent = Some(((clamped * 100.0).round() as u8, now));
                        if let Some(w) = dialog.controls_worker.as_ref() {
                            w.send(status::media_controls::MediaControlCommand::SetVolume(
                                clamped,
                            ));
                        }
                    }
                    {
                        let rect = match hit {
                            MediaDialogAction::Shuffle => Some(layout.shuffle),
                            MediaDialogAction::Previous => Some(layout.previous),
                            MediaDialogAction::PlayPause => Some(layout.play),
                            MediaDialogAction::Next => Some(layout.next),
                            MediaDialogAction::Repeat => Some(layout.repeat),
                            MediaDialogAction::VolumeMute => Some(layout.volume_mute),
                            MediaDialogAction::Close => Some(layout.close),
                            _ => None,
                        };
                        if let Some(rect) = rect {
                            dialog.ripple = MediaRippleHit::Action(hit).start(
                                (x - rect.x, y - rect.y),
                                self.motion.reduced,
                                self.look.ms(1000.0) / 1000.0,
                            );
                            dialog.ripple_last = Instant::now();
                        }
                    }
                    self.dirty_media_dialog = true;
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    if dialog.eq_dragging_band.take().is_some() || dialog.eq_dragging_preamp {
                        dialog.eq_dragging_preamp = false;
                        dialog
                            .eq_worker
                            .send(status::equalizer::EqCommand::ApplyNow(
                                dialog.eq_state.clone(),
                            ));
                        self.dirty_media_dialog = true;
                        return;
                    }
                    if dialog.lyrics_sb_dragging {
                        dialog.lyrics_sb_dragging = false;
                        dialog.lyrics_scroll_at = Some(now);
                        self.dirty_media_dialog = true;
                        return;
                    }
                }
                let pressed_extra = self
                    .media_dialog
                    .as_mut()
                    .and_then(|dialog| dialog.pressed_extra.take());
                if extra_hit != MediaDialogExtraAction::None {
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.pressed = None;
                        dialog.hover_extra = Some(extra_hit);
                        self.dirty_media_dialog = true;
                    }
                    if pressed_extra == Some(extra_hit) {
                        self.activate_media_extra(extra_hit);
                    }
                    return;
                }
                if page != MediaDialogPage::Player
                    && (hit == MediaDialogAction::Outside || hit == MediaDialogAction::Close)
                {
                    self.close_media_dialog();
                    return;
                }
                let pressed = self
                    .media_dialog
                    .as_mut()
                    .and_then(|dialog| dialog.pressed.take());
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.hover = hit.is_control().then_some(hit);
                    dialog.hover_extra = None;
                    dialog.vol_scrub = None;
                    if dialog.scrub.take().is_some() && length > 0 && dialog.controls.can_seek_now()
                    {
                        let target_ms = (fraction as f64 * length as f64).round() as u64;
                        let sent = dialog.controls_worker.as_ref().is_some_and(|w| {
                            w.send(status::media_controls::MediaControlCommand::SeekMs(
                                target_ms,
                            ))
                        });
                        if !sent {
                            self.status_service.seek(target_ms as f64 / 1000.);
                        }
                        dialog.position_base_ms = target_ms;
                        dialog.position_base_at = now;
                        dialog.last_position_ms = Some(target_ms);
                        dialog.seek_guard_until = Some(now + Duration::from_millis(650));
                        if let Some(lyrics) = dialog.lyrics.as_mut() {
                            lyrics.update(target_ms);
                        }
                    }
                    self.dirty_media_dialog = true;
                }
                if let Some(pressed) = pressed {
                    if pressed == hit {
                        self.activate_media_dialog(hit);
                    }
                }
            }
            PointerEventKind::Axis { vertical, .. } => {
                let notches = glint::scroll::axis_notches(
                    vertical.absolute,
                    vertical.discrete,
                    vertical.value120,
                );
                self.media_dialog_wheel(x, y, (notches, 0.0));
            }
            _ => {}
        }
    }

    pub(super) fn render_media_dialog(&mut self) {
        let (configured, wave_start, closing_at, page_slides) = match self.media_dialog.as_ref() {
            Some(surface) => (
                surface.configured,
                surface.wave_start,
                surface.closing_at,
                surface.page_slides.clone(),
            ),
            None => {
                self.dirty_media_dialog = false;
                return;
            }
        };
        if !configured {
            return;
        }
        let now = Instant::now();
        self.refresh_media_dialog_extras();
        let mut eq_animating = false;
        if let Some(dialog) = self.media_dialog.as_mut() {
            while let Some(evt) = dialog.eq_worker.poll() {
                match evt {
                    status::equalizer::EqEvent::Status(st) => {
                        dialog.eq_state.status = st;
                    }
                    status::equalizer::EqEvent::LoadedState(loaded) => {
                        dialog.eq_state = loaded;
                        dialog.eq_display_bands = dialog.eq_state.bands;
                        dialog.eq_display_preamp = dialog.eq_state.preamp_db;
                        dialog.eq_enabled_t = if dialog.eq_state.enabled { 1.0 } else { 0.0 };
                    }
                }
            }
            let ease = if self.motion.reduced { 1.0 } else { 0.24 };
            let glow_ease = if self.motion.reduced { 1.0 } else { 0.28 };
            for i in 0..status::equalizer::EQ_BANDS {
                let target_db = dialog.eq_state.bands[i];
                let diff = target_db - dialog.eq_display_bands[i];
                if diff.abs() > 0.01 && dialog.eq_dragging_band != Some(i) {
                    dialog.eq_display_bands[i] += diff * ease;
                    eq_animating = true;
                } else {
                    dialog.eq_display_bands[i] = target_db;
                }
                let h_tgt = if dialog.hover_extra == Some(MediaDialogExtraAction::EqBand(i))
                    || dialog.eq_dragging_band == Some(i)
                {
                    1.0
                } else {
                    0.0
                };
                let d_tgt = if dialog.eq_dragging_band == Some(i) {
                    1.0
                } else {
                    0.0
                };
                if (h_tgt - dialog.eq_band_hover_t[i]).abs() > 0.005 {
                    dialog.eq_band_hover_t[i] += (h_tgt - dialog.eq_band_hover_t[i]) * glow_ease;
                    eq_animating = true;
                } else {
                    dialog.eq_band_hover_t[i] = h_tgt;
                }
                if (d_tgt - dialog.eq_band_drag_t[i]).abs() > 0.005 {
                    dialog.eq_band_drag_t[i] += (d_tgt - dialog.eq_band_drag_t[i]) * glow_ease;
                    eq_animating = true;
                } else {
                    dialog.eq_band_drag_t[i] = d_tgt;
                }
            }
            let p_diff = dialog.eq_state.preamp_db - dialog.eq_display_preamp;
            if p_diff.abs() > 0.01 && !dialog.eq_dragging_preamp {
                dialog.eq_display_preamp += p_diff * ease;
                eq_animating = true;
            } else {
                dialog.eq_display_preamp = dialog.eq_state.preamp_db;
            }
            let ph_tgt = if dialog.hover_extra == Some(MediaDialogExtraAction::EqPreamp)
                || dialog.eq_dragging_preamp
            {
                1.0
            } else {
                0.0
            };
            let pd_tgt = if dialog.eq_dragging_preamp { 1.0 } else { 0.0 };
            if (ph_tgt - dialog.eq_preamp_hover_t).abs() > 0.005 {
                dialog.eq_preamp_hover_t += (ph_tgt - dialog.eq_preamp_hover_t) * glow_ease;
                eq_animating = true;
            } else {
                dialog.eq_preamp_hover_t = ph_tgt;
            }
            if (pd_tgt - dialog.eq_preamp_drag_t).abs() > 0.005 {
                dialog.eq_preamp_drag_t += (pd_tgt - dialog.eq_preamp_drag_t) * glow_ease;
                eq_animating = true;
            } else {
                dialog.eq_preamp_drag_t = pd_tgt;
            }
            let en_tgt = if dialog.eq_state.enabled { 1.0 } else { 0.0 };
            if (en_tgt - dialog.eq_enabled_t).abs() > 0.005 {
                dialog.eq_enabled_t += (en_tgt - dialog.eq_enabled_t) * ease;
                eq_animating = true;
            } else {
                dialog.eq_enabled_t = en_tgt;
            }
            if (1.0 - dialog.eq_intro_t).abs() > 0.005 {
                dialog.eq_intro_t +=
                    (1.0 - dialog.eq_intro_t) * (if self.motion.reduced { 1.0 } else { 0.16 });
                eq_animating = true;
            } else {
                dialog.eq_intro_t = 1.0;
            }
            let vh_tgt = if dialog.viz_hover { 1.0 } else { 0.0 };
            if (vh_tgt - dialog.viz_hover_t).abs() > 0.005 {
                dialog.viz_hover_t += (vh_tgt - dialog.viz_hover_t) * glow_ease;
                eq_animating = true;
            } else {
                dialog.viz_hover_t = vh_tgt;
            }
            let sheet_tgt = if dialog.eq_sheet_open { 1.0 } else { 0.0 };
            let sheet_diff = sheet_tgt - dialog.eq_sheet_t;
            let sheet_eps = if dialog.eq_sheet_open { 0.004 } else { 0.008 };
            if sheet_diff.abs() > sheet_eps {
                let rate = if self.motion.reduced {
                    1.0
                } else if dialog.eq_sheet_open {
                    0.22
                } else {
                    0.34
                };
                dialog.eq_sheet_t += sheet_diff * rate;
                eq_animating = true;
            } else {
                dialog.eq_sheet_t = sheet_tgt;
            }
            if let Some(ow) = dialog.cover_open_with.as_mut() {
                let dt = glint::modal::modal_dt(
                    now.saturating_duration_since(ow.last_tick).as_secs_f32(),
                    self.look.motion_scale,
                    self.motion.reduced,
                );
                ow.last_tick = now;
                let open = !ow.closing;
                ow.progress = glint::modal::advance_modal(ow.progress, open, dt);
                eq_animating |= ow.progress != if open { 1.0 } else { 0.0 };
                let at = if ow.ui.always { 1.0 } else { 0.0 };
                if (at - ow.ui.always_t).abs() > 0.005 {
                    ow.ui.always_t +=
                        (at - ow.ui.always_t) * (if self.motion.reduced { 1.0 } else { 0.26 });
                    eq_animating = true;
                } else {
                    ow.ui.always_t = at;
                }
                let pick_diff = ow.ui.picked as f32 - ow.ui.pick_pos;
                if pick_diff.abs() > 0.005 {
                    ow.ui.pick_pos += pick_diff * (if self.motion.reduced { 1.0 } else { 0.28 });
                    eq_animating = true;
                } else {
                    ow.ui.pick_pos = ow.ui.picked as f32;
                }
                let scroll_diff = ow.scroll_target - ow.ui.scroll_rows;
                if scroll_diff.abs() > 0.002 {
                    ow.ui.scroll_rows +=
                        scroll_diff * (if self.motion.reduced { 1.0 } else { 0.25 });
                    eq_animating = true;
                } else {
                    ow.ui.scroll_rows = ow.scroll_target;
                }
                let ht = if ow.ui.hover.is_some() { 1.0 } else { 0.0 };
                if (ht - ow.ui.hover_t).abs() > 0.01 {
                    ow.ui.hover_t += (ht - ow.ui.hover_t) * 0.28;
                    eq_animating = true;
                } else {
                    ow.ui.hover_t = ht;
                }
                if ow.closing && ow.progress == 0.0 {
                    dialog.cover_open_with = None;
                }
            }
        }
        let model = self.media_dialog_model(now);
        // Smoothly ease per-line active weight for lyrics dim-out (white -> dimmed).
        if let Some(dialog) = self.media_dialog.as_mut() {
            if let (Some(lyrics), Some(media)) = (dialog.lyrics.as_ref(), model.media.as_ref()) {
                if lyrics.lyrics.synced {
                    let pos = media.position_ms.unwrap_or(0);
                    let cur = lyrics.current_index;
                    let fade_step = if self.motion.reduced { 1.0 } else { 0.14 };
                    for (idx, entry) in lyrics.lyrics.lines.iter().enumerate() {
                        let still_singing = pos >= entry.start_ms
                            && entry
                                .words
                                .iter()
                                .chain(entry.bg_words.iter())
                                .map(|w| w.end_ms)
                                .max()
                                .is_some_and(|end| pos < end.saturating_add(650));
                        let active = (cur == Some(idx) || still_singing)
                            && lyrics.current_interlude.is_none();
                        let target = if active { 1.0 } else { 0.0 };
                        let val = dialog.lyrics_line_active_t.entry(idx).or_insert(target);
                        let diff = target - *val;
                        if diff.abs() > 0.005 {
                            *val += diff * fade_step;
                            eq_animating = true;
                        } else {
                            *val = target;
                        }
                    }
                }
            }
        }
        let mut extras = self.media_dialog_extras(now);
        // Advance the baked press ripple by wall-clock delta; paint reads
        // the same tween inside each parent element's rect.
        let mut ripple_active = false;
        if let Some(dialog) = self.media_dialog.as_mut() {
            let dt = now
                .saturating_duration_since(dialog.ripple_last)
                .as_secs_f32()
                .min(0.1);
            dialog.ripple_last = now;
            ripple_active = extras.advance_ripple(dt, self.motion.reduced);
            dialog.ripple = extras.ripple;
        }
        if let (Some(dialog), Some(media)) = (self.media_dialog.as_mut(), model.media.as_ref()) {
            if let Some(lyrics) = dialog.lyrics.as_mut() {
                if let Some(position) = media.position_ms {
                    lyrics.update(position);
                }
            }
        }
        let reduced = self.motion.reduced;
        let look = &self.look;
        if let Some(dialog) = self.media_dialog.as_mut() {
            let hover_target = if dialog.lyrics_sb_hover { 1.0 } else { 0.0 };
            let drag_target = if dialog.lyrics_sb_dragging { 1.0 } else { 0.0 };
            let step = (0.18f32).min(1.0);
            dialog.lyrics_sb_hover_t += (hover_target - dialog.lyrics_sb_hover_t) * step;
            dialog.lyrics_sb_drag_t += (drag_target - dialog.lyrics_sb_drag_t) * step;
            if let Some(at) = dialog.lyrics_scroll_at {
                if !dialog.lyrics_sb_dragging
                    && now.saturating_duration_since(at) > Duration::from_secs(4)
                {
                    dialog.lyrics_manual_px = None;
                }
            }
            if let Some(manual) = dialog.lyrics_manual_px {
                dialog.anim.sync_lyrics_scroll(manual, reduced, look);
            } else if let Some(lyrics) = dialog.lyrics.as_ref() {
                let target =
                    lyrics_scroll_target_for(&model, lyrics, dialog.lyrics_scroll_lines, look);
                dialog.anim.sync_lyrics_scroll(target, reduced, look);
            }
            extras.anim = Some(dialog.anim.clone());
            extras.lyrics_scroll_px = Some(dialog.anim.lyrics_scroll);
            extras.lyrics = dialog.lyrics.clone();
        }
        let (base_scene, sliding) = media_dialog_scene_with_slide(
            &model,
            self.motion.theme(),
            &self.look,
            &extras,
            &page_slides,
        );
        let slide_active = sliding.is_some();
        // Backdrop style rides the same enter/exit transform as the
        // panel content (persistent during animation, clipped to the
        // panel shape) instead of popping in only once settled.
        let backdrop_raw = crate::media_dialog::media_dialog_backdrop_scene(
            &model,
            self.motion.theme(),
            &self.look,
        );
        let media_layout = crate::media_dialog::media_dialog_layout(&model, &self.look);
        let panel_face = media_layout.panel;
        // Control-centre-style rect morph (shared with tray/clock):
        // panel rect grows from the media pill, content unscaled and
        // clipped to the morphing rect. Backdrop + overlay ride the
        // same morph rect instead of a scene-scale transform. No
        // entry overshoot here: the visible shape is clipped to the
        // settled panel below, so an overshooting rect would
        // saturate at full size mid-flight, freeze, and pop its
        // border in at the end instead of settling smoothly.
        let morph = panel_rect_morph(
            panel_face,
            media_layout.radius,
            model.anchor,
            wave_start,
            closing_at,
            now,
            &self.look,
            self.motion.reduced,
            false,
        );
        let (mut content_scene, blur_radius, entering, done_closing) = panel_rect_morph_content(
            base_scene,
            panel_face,
            media_layout.radius,
            model.anchor,
            wave_start,
            closing_at,
            now,
            &self.look,
            self.motion.reduced,
            false,
        );
        if done_closing {
            self.destroy_media_dialog();
            return;
        }
        // The visible panel shape during the morph is the morph rect
        // intersected with the settled panel: the raw morph rect
        // extends past the settled top on approach, where the dim
        // overlay does not reach — leaving an undimmed strip along
        // the top in mid-animation frames.
        let morph_clip_rect = {
            let x = morph.rect.x.max(panel_face.x);
            let y = morph.rect.y.max(panel_face.y);
            let right = morph.rect.right().min(panel_face.right());
            let bottom = morph.rect.bottom().min(panel_face.bottom());
            if right > x && bottom > y {
                Rect {
                    x,
                    y,
                    w: right - x,
                    h: bottom - y,
                }
            } else {
                morph.rect
            }
        };
        let morph_clip = [
            morph_clip_rect.x,
            morph_clip_rect.y,
            morph_clip_rect.w,
            morph_clip_rect.h,
        ];
        if entering {
            content_scene.clip = Some(morph_clip);
            // The helper redraws the panel face (and its border) at
            // the raw morph rect, whose top edge sits above the
            // settled panel for most of the flight — clipped away
            // by the intersection above, so the top border would
            // pop in only at the end. Move the face onto the
            // visible shape so the border tracks the panel edge
            // throughout the morph.
            if let Some(face_rect) = content_scene.rects.iter_mut().find(|rect| {
                (rect.x - morph.rect.x).abs() < 1.0
                    && (rect.y - morph.rect.y).abs() < 1.0
                    && (rect.w - morph.rect.w).abs() < 1.0
                    && (rect.h - morph.rect.h).abs() < 1.0
            }) {
                face_rect.x = morph_clip_rect.x;
                face_rect.y = morph_clip_rect.y;
                face_rect.w = morph_clip_rect.w;
                face_rect.h = morph_clip_rect.h;
                face_rect.radii = [morph.radius; 4];
            }
        }
        let backdrop_scene = backdrop_raw.map(|raw| {
            // The cover counts as content: it fades with
            // `content_alpha` exactly like the overlay rects and the
            // panel content, instead of riding the morph clip at full
            // alpha (which made it wipe/slide in ahead of the dim).
            // Image alpha survives the blur layer premultiplied.
            let mut faded = Scene::new([0.0; 4]);
            faded.append_transformed(&raw, (0.0, 0.0), morph.content_alpha);
            faded.blurred_clipped(
                self.look.dp(28.0),
                glint::render::BlurClip {
                    rect: morph_clip,
                    radius: morph.radius,
                    feather: 0.0,
                },
            )
        });
        // Tint/vignette/dim overlay: unscaled, faded with the content,
        // clipped to the morphing panel (rects would bury under the
        // cover image if they shared its scene).
        let backdrop_overlay = crate::media_dialog::media_dialog_backdrop_overlay_scene(
            &model,
            self.motion.theme(),
            &self.look,
        )
        .map(|mut raw| {
            // Draw the overlay at the morphing shape (not the settled
            // rect) so the dim covers exactly the visible panel —
            // no undimmed strip past the settled top edge, no
            // floating sliver in the corner cutouts.
            for rect in &mut raw.rects {
                rect.x = morph_clip_rect.x;
                rect.y = morph_clip_rect.y;
                rect.w = morph_clip_rect.w;
                rect.h = morph_clip_rect.h;
                rect.radii = [morph.radius; 4];
            }
            let mut scene = Scene::new([0.0; 4]);
            scene.append_transformed(&raw, (0.0, 0.0), morph.content_alpha);
            scene.clip = Some(morph_clip);
            scene
        });
        // With a backdrop layer carrying the transition, the panel
        // content itself stays sharp (its own transition blur would
        // be flattened away as a non-base layer anyway).
        //
        // During the morph the content is composited through the
        // rounded morph-shape mask instead of the rectangular
        // scissor clip: unscaled content at the settled corners
        // (cover tile, corner buttons) otherwise leaks into the
        // panel's corner cutouts. Skipped while a page slide is
        // being appended into this same scene (its own panel clip
        // applies then).
        let rounded_clip = entering && sliding.is_none();
        let blur_clip = glint::render::BlurClip {
            rect: morph_clip,
            radius: morph.radius,
            feather: 0.0,
        };
        let mut scene = if backdrop_scene.is_some() {
            if rounded_clip {
                content_scene.clipped_rounded(0.0, blur_clip)
            } else {
                content_scene
            }
        } else if rounded_clip {
            content_scene.clipped_rounded(blur_radius, blur_clip)
        } else {
            content_scene.blurred(blur_radius)
        };
        // Ripples are baked into the painted buttons (parent-bound); no
        // overlay pass. `ripple_active` (advanced above) keeps the dirty
        // loop alive while the tween runs.
        let use_layers = sliding.is_some() && !entering && closing_at.is_none();
        if sliding.is_some() && !use_layers {
            let content = sliding.as_ref().unwrap();
            scene.append_transformed(content, (0.0, 0.0), 1.0);
        }
        // Bottom-sheet Equalizer overlay: slides smoothly up from the bottom
        // edge of the panel with a soft scrim, clipped to the panel's rounded shape.
        let eq_sheet_t = extras.eq_sheet_t.clamp(0.0, 1.0);
        let eq_sheet_scene = (eq_sheet_t > 0.004 && !entering && closing_at.is_none()).then(|| {
            let eff_theme = model.art_palette.as_ref().unwrap_or(self.motion.theme());
            let mut sheet_overlay = Scene::new([0.0; 4]);
            sheet_overlay.round_rect(
                panel_face.x,
                panel_face.y,
                panel_face.w,
                panel_face.h,
                media_layout.radius,
                [0.0, 0.0, 0.0, 0.42 * eq_sheet_t],
            );
            let eq_scene = crate::media_dialog::media_dialog_equalizer_scene(
                &model, eff_theme, &self.look, &extras, true,
            );
            let eq_opening = self.media_dialog.as_ref().is_some_and(|d| d.eq_sheet_open);
            let eased_t = if eq_opening {
                1.0 - (1.0 - eq_sheet_t).powi(3)
            } else {
                // Closing: accelerate smoothly down instead of stalling near t=1.
                eq_sheet_t * eq_sheet_t * (3.0 - 2.0 * eq_sheet_t)
            };
            let y_off = (1.0 - eased_t) * (panel_face.h + self.look.dp(8.0));
            sheet_overlay.append_transformed(&eq_scene, (0.0, y_off), 1.0);
            sheet_overlay.clipped_rounded(
                0.0,
                glint::render::BlurClip {
                    rect: [panel_face.x, panel_face.y, panel_face.w, panel_face.h],
                    radius: media_layout.radius,
                    feather: 0.0,
                },
            )
        });
        // Centered OpenWith popup (triggered by clicking the album cover).
        let ow_scene = {
            let Some(surface) = self.media_dialog.as_mut() else {
                self.dirty_media_dialog = false;
                return;
            };
            surface.cover_open_with.as_mut().map(|ow| {
                let viewport = Rect {
                    x: 0.0,
                    y: 0.0,
                    w: surface.logical_w as f32,
                    h: surface.logical_h as f32,
                };
                let apps: Vec<glint::modal::OpenWithApp<'_>> = ow
                    .items
                    .iter()
                    .map(|it| glint::modal::OpenWithApp {
                        id: &it.id,
                        name: &it.name,
                        icon: it.icon.clone(),
                        glyph: it.glyph,
                        default: it.default,
                    })
                    .collect();
                let mut ow_scene = Scene::new([0.0; 4]);
                let mut modal_style =
                    glint::modal::ModalDialogStyle::glass(self.look.rad(26.0), self.look.dp(1.0));
                modal_style.elevation = glint::widgets::Elevation::Medium;
                let style = glint::modal::OpenWithStyle {
                    modal: modal_style,
                    title_size: self.look.fs(20.0),
                    subtitle_size: self.look.fs(12.5),
                    row_size: self.look.fs(14.5),
                    tag_size: self.look.fs(10.5),
                    always_size: self.look.fs(12.5),
                    row_h: self.look.dp(44.0),
                    icon_size: self.look.dp(24.0),
                    max_visible: 4,
                };
                let eff_theme = model.art_palette.as_ref().unwrap_or(self.motion.theme());
                let subtitle = model
                    .media
                    .as_ref()
                    .map(|m| m.title.as_str())
                    .unwrap_or("Media");
                let always_label = ow
                    .items
                    .get(ow.ui.picked)
                    .map(|it| format!("Always use {} for .png", it.name))
                    .unwrap_or_else(|| "Always use it for .png".to_owned());
                ow.layout = glint::modal::paint_open_with(
                    &mut ow_scene,
                    viewport,
                    "Open with",
                    subtitle,
                    &always_label,
                    &apps,
                    &ow.ui,
                    &style,
                    eff_theme,
                    ow.progress,
                );
                ow_scene
            })
        };
        let outcome = {
            let Some(surface) = self.media_dialog.as_mut() else {
                self.dirty_media_dialog = false;
                return;
            };
            let Some(target) = surface.target.as_mut() else {
                self.dirty_media_dialog = false;
                return;
            };
            // Layer order: clipped-blur backdrop (base), panel, sliding page,
            // bottom-sheet Equalizer, then centered OpenWith popup.
            let mut layers: Vec<&Scene> = Vec::with_capacity(6);
            if let Some(backdrop) = &backdrop_scene {
                layers.push(backdrop);
            }
            if let Some(overlay) = &backdrop_overlay {
                layers.push(overlay);
            }
            layers.push(&scene);
            if use_layers {
                layers.push(sliding.as_ref().unwrap());
            }
            if let Some(eq_sheet) = &eq_sheet_scene {
                layers.push(eq_sheet);
            }
            if let Some(ow) = &ow_scene {
                layers.push(ow);
            }
            if layers.len() > 1 {
                self.renderer.render_layers(target, &layers)
            } else {
                self.renderer.render(target, &scene)
            }
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                let anim_active = self
                    .media_dialog
                    .as_ref()
                    .is_some_and(|d| d.anim.is_animating());
                self.dirty_media_dialog =
                    entering || ripple_active || slide_active || anim_active || eq_animating;
                self.media_dialog_error = None;
                if let Some(surface) = self.media_dialog.as_mut() {
                    if !surface.presented_logged {
                        surface.presented_logged = true;
                        eprintln!("Bwliss: media dialog presented");
                    }
                }
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.media_dialog_error.as_deref() != Some(message.as_str()) {
                    eprintln!("Bwliss: media dialog render failed: {message}");
                    self.media_dialog_error = Some(message);
                }
                self.dirty_media_dialog = false;
            }
        }
    }

    pub(super) fn set_media_dialog_scale(&mut self, scale: f64) {
        if let Some(dialog) = self.media_dialog.as_mut() {
            if (dialog.scale - scale).abs() < f64::EPSILON {
                return;
            }
            dialog.scale = scale;
            let buffer_scale = scale.round().max(1.0) as i32;
            dialog.layer.wl_surface().set_buffer_scale(buffer_scale);
            let (w, h) = (dialog.logical_w, dialog.logical_h);
            let device = self.renderer.device();
            if let Some(target) = dialog.target.as_mut() {
                target.resize(device, w, h, scale);
            }
            self.dirty_media_dialog = true;
        }
    }
}
