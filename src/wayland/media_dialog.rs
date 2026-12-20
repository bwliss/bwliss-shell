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

    pub(super) fn media_dialog_model(&self, now: Instant) -> MediaDialogModel {
        let Some(dialog) = self.media_dialog.as_ref() else {
            return MediaDialogModel::new(1280.0, 800.0, None, None, None);
        };
        let mut media = self.status.media.clone();
        if let Some(item) = media.as_mut() {
            if let (Some(t), Some(length)) = (dialog.scrub, item.length_ms) {
                item.position_ms = Some((t as f64 * length as f64).round() as u64);
            } else if item.status == status::PlaybackState::Playing {
                if let Some(base) = item.position_ms {
                    let elapsed = now
                        .checked_duration_since(dialog.position_base_at)
                        .map_or(0, |duration| duration.as_millis() as u64);
                    let position = dialog.position_base_ms.max(base).saturating_add(elapsed);
                    item.position_ms = Some(match item.length_ms {
                        Some(length) if length > 0 => position.min(length),
                        _ => position,
                    });
                }
            }
        }
        MediaDialogModel {
            wave_phase: if self.motion.reduced {
                0.0
            } else {
                now.duration_since(dialog.wave_start).as_secs_f32() * std::f32::consts::PI
            },
            wave_amp: dialog.anim.wave_amp,
            handle_h: dialog.anim.handle_h,
            play_scale: dialog.anim.play_scale,
            play_radius_t: dialog.anim.play_radius_t,
            screen_w: dialog.logical_w as f32,
            screen_h: dialog.logical_h as f32,
            anchor: self.media_dialog_anchor(),
            media,
            art: self.media_art_asset.clone(),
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
        self.media_dialog = Some(MediaDialogSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            hover: None,
            pressed: None,
            scrub: None,
            wave_start: Instant::now(),
            closing_at: None,
            anim: MediaDialogAnim::new(playing),
            position_base_ms: 0,
            position_base_at: now,
            page: MediaDialogPage::Player,
            page_pos: 0.0,
            page_from: 0.0,
            page_slide_elapsed: 0.0,
            players: Vec::new(),
            active_player: None,
            queue: None,
            wheel: status::MediaWheelAccumulator::new(),
            volume_percent: None,
            seek_preview_ms: None,
            lyrics: None,
            lyrics_track_key: String::new(),
            lyrics_scroll_lines: 0,
            presented_logged: false,
            ripple: None,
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
        status::shared_visualizer().set_active(false);
        self.dirty_media_dialog = false;
        self.media_dialog_error = None;
    }

    pub(super) fn refresh_media_dialog_extras(&mut self) {
        let Some(dialog) = self.media_dialog.as_ref() else {
            return;
        };
        let track_key = self
            .status
            .media
            .as_ref()
            .map(|media| format!("{}\u{1f}{}", media.title, media.artist))
            .unwrap_or_default();
        let needs_lyrics = dialog.lyrics_track_key != track_key;
        if !needs_lyrics {
            return;
        }
        let players = status::list_players();
        let mut lyrics = None;
        let mut queue = None;
        if let Some(media) = self.status.media.as_ref() {
            let url = if media.title.is_empty() {
                String::new()
            } else {
                ProcessCommand::new("playerctl")
                    .args(["metadata", "--format", "{{xesam:url}}"])
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .output()
                    .ok()
                    .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
                    .unwrap_or_default()
            };
            let path = url
                .strip_prefix("file://")
                .map(PathBuf::from)
                .or_else(|| (!url.is_empty()).then(|| PathBuf::from(&url)));
            if let Some(path) = path.as_ref().filter(|path| path.is_file()) {
                if let Some(parsed) = status::load_lyrics(path) {
                    let mut state = status::LyricsState::new(parsed);
                    if let Some(pos) = media.position_ms {
                        state.update(pos);
                    }
                    lyrics = Some(state);
                }
            }
        }
        if let Some(media) = self.status.media.as_ref() {
            let instance = dialog
                .active_player
                .clone()
                .unwrap_or_else(|| media.player.clone());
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
        }
        extras.lyrics_scroll_lines = dialog.lyrics_scroll_lines;
        extras.active_player = dialog.active_player.clone();
        extras.queue = dialog.queue.clone();
        let playing = self
            .status
            .media
            .as_ref()
            .is_some_and(|media| media.status == status::PlaybackState::Playing);
        if playing || status::shared_visualizer().is_active() {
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
            dialog.scrub = None;
            dialog.wave_start = Instant::now();
            dialog.closing_at = None;
            dialog.page = MediaDialogPage::Player;
            dialog.page_pos = 0.0;
            dialog.page_from = 0.0;
            dialog.page_slide_elapsed = 0.0;
            dialog.anim = MediaDialogAnim::new(playing);
            dialog.volume_percent = None;
            dialog.seek_preview_ms = None;
            dialog.lyrics_scroll_lines = 0;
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
        dialog.page_from = dialog.page_pos;
        dialog.page = next;
        if self.motion.reduced {
            dialog.page_pos = next.index() as f32;
            dialog.page_slide_elapsed = 0.0;
        } else {
            dialog.page_slide_elapsed = 0.0;
        }
        self.dirty_media_dialog = true;
    }

    pub(super) fn media_bar_play_rect_hit(&self, x: f32, y: f32) -> bool {
        if self.bar_media().is_none() {
            return false;
        }
        let model = self.bar_hover_model();
        let layout = full_bar_layout(&model, &self.look, 0.0, None);
        layout
            .media
            .and_then(|pill| full_bar_media_play_rect(pill, &self.look))
            .is_some_and(|rect| rect.contains(x, y))
    }

    pub(super) fn activate_media_dialog(&mut self, action: MediaDialogAction) {
        match action {
            MediaDialogAction::Previous => self.run_media_dialog_command("previous"),
            MediaDialogAction::PlayPause => {
                if self.status.media.is_none() {
                    return;
                }
                if !self.play_pause_active_media() {
                    eprintln!("Bwliss: media play/pause ignored: could not start playerctl");
                }
            }
            MediaDialogAction::Next => self.run_media_dialog_command("next"),
            MediaDialogAction::Close | MediaDialogAction::Outside => self.close_media_dialog(),
            MediaDialogAction::Noop | MediaDialogAction::Seek => {}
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
        let Some(page) = self.media_dialog.as_ref().map(|dialog| dialog.page) else {
            return;
        };
        if event.keysym == Keysym::Escape {
            if page != MediaDialogPage::Player {
                self.set_media_dialog_page(MediaDialogPage::Player);
            } else {
                self.close_media_dialog();
            }
            return;
        }
        if event.keysym == Keysym::Tab {
            let next = match page {
                MediaDialogPage::Player => MediaDialogPage::Lyrics,
                MediaDialogPage::Lyrics => MediaDialogPage::Queue,
                MediaDialogPage::Queue => MediaDialogPage::Player,
            };
            self.set_media_dialog_page(next);
            self.refresh_media_dialog_extras();
            self.dirty_media_dialog = true;
            return;
        }
        if let Some(text) = event.utf8.as_deref() {
            match text {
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
                        dialog.lyrics_scroll_lines =
                            dialog.lyrics_scroll_lines.saturating_add_signed(delta);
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
        let pinned = pinned
            .map(str::to_owned)
            .or_else(|| self.media_dialog.as_ref().and_then(|d| d.active_player.clone()));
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
            let current = status::select_active_player(
                &dialog.players,
                dialog.active_player.as_deref(),
            )
            .unwrap_or(0) as i32;
            let len = dialog.players.len() as i32;
            let next = ((current + direction) % len + len) % len;
            let instance = dialog.players[next as usize].instance.clone();
            dialog.active_player = Some(instance.clone());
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
        if dialog.page == MediaDialogPage::Lyrics {
            let synced = dialog
                .lyrics
                .as_ref()
                .is_none_or(|state| state.lyrics.synced);
            if !synced {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    let delta = if notches > 0.0 { -1isize } else { 1isize };
                    dialog.lyrics_scroll_lines =
                        dialog.lyrics_scroll_lines.saturating_add_signed(delta);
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
                if status::send_wheel_command(command) {
                    self.status_service.seek(target as f64 / 1000.0);
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.seek_preview_ms = Some((target, now));
                        dialog.position_base_ms = target;
                        dialog.position_base_at = now;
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
            let command = self.media_dialog.as_mut().and_then(|dialog| {
                status::wheel_volume_step(&mut dialog.wheel, notches, current)
            });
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
                self.set_media_dialog_page(MediaDialogPage::Player);
            }
            MediaDialogExtraAction::OpenLyrics => {
                self.set_media_dialog_page(MediaDialogPage::Lyrics);
                self.refresh_media_dialog_extras();
            }
            MediaDialogExtraAction::OpenQueue => {
                self.set_media_dialog_page(MediaDialogPage::Queue);
                self.refresh_media_dialog_extras();
            }
            MediaDialogExtraAction::SeekLyricMs(ms) => {
                if self.status_service.seek(ms as f64 / 1000.0) {
                    if let Some(dialog) = self.media_dialog.as_mut() {
                        dialog.position_base_ms = ms;
                        dialog.position_base_at = Instant::now();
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
        let (x, y) = (position.0 as f32, position.1 as f32);
        let Some(layout) = self.media_dialog_layout_at() else {
            return;
        };
        let now = Instant::now();
        let page = self
            .media_dialog
            .as_ref()
            .map_or(MediaDialogPage::Player, |dialog| dialog.page);
        let extras = self.media_dialog_extras(now);
        let extra_hit = hit_media_dialog_extras(&layout, &extras, &self.look, x, y);
        let mut hit = hit_media_dialog(&layout, x, y);
        if extra_hit != MediaDialogExtraAction::None {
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
        let fraction = crate::render::slider::fraction_at(layout.progress, self.look.dp(4.0), x);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                let hover = hit.is_control().then_some(hit);
                if let Some(dialog) = self.media_dialog.as_mut() {
                    if dialog.scrub.is_some() {
                        dialog.scrub = Some(fraction);
                        self.dirty_media_dialog = true;
                    }
                    if dialog.hover != hover {
                        dialog.hover = hover;
                        self.dirty_media_dialog = true;
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.scrub = None;
                    let changed = dialog.hover.take().is_some() | dialog.pressed.take().is_some();
                    if changed {
                        self.dirty_media_dialog = true;
                    }
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if extra_hit != MediaDialogExtraAction::None {
                    return;
                }
                if let Some(dialog) = self.media_dialog.as_mut() {
                    dialog.hover = hit.is_control().then_some(hit);
                    dialog.pressed = Some(hit);
                    dialog.scrub = (hit == MediaDialogAction::Seek).then_some(fraction);
                    if !self.motion.reduced {
                        let rect = match hit {
                            MediaDialogAction::Previous => Some(layout.previous),
                            MediaDialogAction::PlayPause => Some(layout.play),
                            MediaDialogAction::Next => Some(layout.next),
                            MediaDialogAction::Close => Some(layout.close),
                            _ => None,
                        };
                        if let Some(rect) = rect {
                            dialog.ripple = Some(MaterialRipple::new(rect, (x, y), rect.h * 0.5));
                        }
                    }
                    self.dirty_media_dialog = true;
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                if extra_hit != MediaDialogExtraAction::None {
                    self.activate_media_extra(extra_hit);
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
                    if dialog.scrub.take().is_some() && length > 0 {
                        self.status_service
                            .seek(fraction as f64 * length as f64 / 1000.);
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
                let notches = if vertical.value120 != 0 {
                    vertical.value120 as f32 / 120.0
                } else if vertical.discrete != 0 {
                    vertical.discrete as f32
                } else {
                    vertical.absolute as f32 / 32.0
                };
                self.media_dialog_wheel(x, y, (notches, 0.0));
            }
            _ => {}
        }
    }

    pub(super) fn render_media_dialog(&mut self) {
        let (configured, wave_start, closing_at, page_pos) = match self.media_dialog.as_ref() {
            Some(surface) => (
                surface.configured,
                surface.wave_start,
                surface.closing_at,
                surface.page_pos,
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
        let model = self.media_dialog_model(now);
        let mut extras = self.media_dialog_extras(now);
        if let (Some(dialog), Some(media)) = (self.media_dialog.as_mut(), model.media.as_ref()) {
            if let Some(lyrics) = dialog.lyrics.as_mut() {
                if let Some(position) = media.position_ms {
                    lyrics.update(position);
                }
            }
        }
        if let Some(lyrics) = self
            .media_dialog
            .as_ref()
            .and_then(|dialog| dialog.lyrics.clone())
        {
            extras.lyrics = Some(lyrics);
        }
        let (base_scene, mut sliding) = media_dialog_scene_with_slide(
            &model,
            self.motion.theme(),
            &self.look,
            &extras,
            page_pos,
        );
        let slide_active = sliding.is_some();
        let (mut scene, entering, done_closing) = panel_transition(
            base_scene,
            model.anchor,
            wave_start,
            closing_at,
            now,
            &self.look,
            self.motion.reduced,
        );
        if done_closing {
            self.destroy_media_dialog();
            return;
        }
        let mut ripple_active = false;
        if !self.motion.reduced && !entering && closing_at.is_none() {
            if let Some(ripple) = self.media_dialog.as_ref().and_then(|dialog| dialog.ripple) {
                let tint = render_rgb(self.motion.theme().on_surface, 1.0);
                ripple_active = if let Some(content) = sliding.as_mut() {
                    ripple.draw(content, tint, &self.look)
                } else {
                    ripple.draw(&mut scene, tint, &self.look)
                };
            }
        }
        let use_layers = sliding.is_some() && !entering && closing_at.is_none();
        if sliding.is_some() && !use_layers {
            let content = sliding.as_ref().unwrap();
            scene.append_transformed(content, (0.0, 0.0), 1.0);
        }
        let outcome = {
            let Some(surface) = self.media_dialog.as_mut() else {
                self.dirty_media_dialog = false;
                return;
            };
            let Some(target) = surface.target.as_mut() else {
                self.dirty_media_dialog = false;
                return;
            };
            if use_layers {
                self.renderer
                    .render_layers(target, &[&scene, sliding.as_ref().unwrap()])
            } else {
                self.renderer.render(target, &scene)
            }
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_media_dialog = entering || ripple_active || slide_active;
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
