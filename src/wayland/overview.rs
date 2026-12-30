// SPDX-License-Identifier: MPL-2.0
//! Overview overlay, Kit window dispatch and input.

use super::*;
use smithay_client_toolkit::shm::raw::RawPool;

/// Longest side of the pictures shown in the panel, in pixels.
const OVERVIEW_THUMBNAIL_DIM: u32 = 720;
const OVERVIEW_WALLPAPER_DIM: u32 = 960;
const OVERVIEW_ICON_DIM: u32 = 96;
const CAPTURES_AT_ONCE: usize = 1;
/// How often one of the pictures, the oldest, is taken again.
const CAPTURE_EVERY: Duration = Duration::from_millis(625);

impl App {

    pub(super) fn bar_workspaces_screen_rect(&self) -> Option<Rect> {
        let model = self.bar_hover_model();
        if !self.look.bar.enabled {
            return None;
        }
        let layout = full_bar_layout(&model, &self.look, 0.0, None);
        layout.workspaces.map(|rect| self.bar_rect_to_screen(rect))
    }

    /// The workspace in the bar at a place on the screen. The open panel covers the bar.
    fn bar_workspace_at(&self, x: f32, y: f32) -> Option<u32> {
        let metrics = bar_surface_metrics(&self.look);
        let y = if self.look.bar.position == "bottom" {
            self.screen_logical_size()?.1 as f32 - metrics.top_margin - y
        } else {
            y - metrics.top_margin
        };
        match bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look) {
            Some(BarHit::Workspace(id)) => Some(id),
            _ => None,
        }
    }

    pub(super) fn overview_model_now(&self) -> crate::overview::OverviewModel {
        let (width, height) = self.screen_logical_size().unwrap_or((1280, 800));
        // The cells show the part of the screen that windows can use.
        let bar_zone = bar_surface_metrics(&self.look).exclusive_zone;
        let top = if self.look.bar.position == "bottom" {
            0.0
        } else {
            bar_zone
        };
        let width = width as f32;
        let height = (height as f32 - bar_zone).max(1.0);
        let mut workspace_ids: Vec<u32> = self
            .workspace_bar
            .workspaces
            .iter()
            .map(|workspace| workspace.id)
            .collect();
        if workspace_ids.is_empty() {
            workspace_ids.extend(1..=5);
        }
        let active_workspace = self
            .workspace_bar
            .workspaces
            .iter()
            .find(|workspace| workspace.focused)
            .map(|workspace| workspace.id)
            .unwrap_or(1);
        let monitor_name = self
            .output_state
            .outputs()
            .find_map(|output| {
                self.output_state
                    .info(&output)
                    .and_then(|info| info.name.clone())
            })
            .unwrap_or_else(|| "primary".to_owned());
        let monitor = OverviewMonitor::new(&monitor_name, "Primary", width, height)
            .with_workspaces(workspace_ids.iter().copied())
            .focused(true);
        let mut clients: Vec<_> = self.kit_windows.iter().collect();
        clients.sort_by_key(|c| (c.z_order.unwrap_or(0), c.id));
        let windows: Vec<OverviewWindow> = clients
            .into_iter()
            .filter(|client| !client.minimized)
            .map(|client| {
                let workspace = client
                    .tags
                    .first()
                    .copied()
                    .filter(|tag| *tag > 0)
                    .unwrap_or(active_workspace);
                let [x, y, w, h] = match self.overview_cells.get(&client.id) {
                    Some(cell) => cell.map(|value| value as f32),
                    None => match self.overview_window_captures.get(&client.id) {
                        Some(capture) if client.width == 0 || client.height == 0 => {
                            let meta = capture.meta;
                            [meta.x, meta.y, meta.w, meta.h]
                        }
                        _ => [
                            client.x as f32,
                            client.y as f32,
                            client.width as f32,
                            client.height as f32,
                        ],
                    },
                };
                OverviewWindow::new(
                    client.id,
                    client.title.clone().unwrap_or_default(),
                    client.app_id.clone().unwrap_or_default(),
                    workspace,
                    &monitor_name,
                )
                .with_rect(x, y - top, w, h)
                .focused(client.focused)
                .with_z_order(client.z_order.unwrap_or(0))
            })
            .collect();
        model_from_windows(
            &windows,
            &[monitor],
            active_workspace,
            workspace_ids.len().max(1),
        )
    }

    /// Turns a finished window capture into a thumbnail, away from the shell's own thread.
    pub(super) fn decode_overview_capture(
        &mut self,
        client_id: u64,
        meta: RevealWindowMeta,
        mut pool: RawPool,
        (width, height, stride): (u32, u32, u32),
        force_opaque: bool,
    ) {
        let result = atomical::global_pool().submit_result(move || {
            let len = (stride as usize * height as usize).min(pool.len());
            let map = pool.mmap();
            super::dock_preview::decode_reveal_window_capture(
                width,
                height,
                stride,
                &map[..len],
                OVERVIEW_THUMBNAIL_DIM,
                force_opaque,
            )
        });
        self.overview_decodes.push((client_id, meta, result));
    }

    fn poll_overview_pictures(&mut self) {
        for (client_id, meta, result) in std::mem::take(&mut self.overview_decodes) {
            match result.try_recv() {
                Ok(asset) => self.finish_overview_framed_window_capture(
                    client_id,
                    asset.map(|asset| (asset, meta)),
                ),
                Err(mpsc::TryRecvError::Empty) => {
                    self.overview_decodes.push((client_id, meta, result));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.overview_prefetch_inflight.remove(&client_id);
                }
            }
        }
        if let Some(result) = self.overview_cells_rx.take() {
            match result.try_recv() {
                Ok(cells) => self.overview_cells = cells,
                Err(mpsc::TryRecvError::Empty) => self.overview_cells_rx = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if let Some(result) = self.overview_wallpaper_rx.take() {
            match result.try_recv() {
                Ok(asset) => {
                    self.overview_wallpaper.1 = asset;
                    self.dirty_overview |= self.overview_overlay.is_some();
                }
                Err(mpsc::TryRecvError::Empty) => self.overview_wallpaper_rx = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }
    }

    fn load_overview_cells(&mut self) {
        self.overview_cells_rx = Some(atomical::io_pool().submit_result(|| {
            bwliss_shell::kit::Kit::from_env()
                .and_then(|kit| kit.window_cells())
                .unwrap_or_default()
        }));
    }

    fn load_overview_wallpaper(&mut self) {
        let path = self.current_wallpaper_path();
        if self.overview_wallpaper.0 == path {
            return;
        }
        self.overview_wallpaper = (path.clone(), None);
        let Some(path) = path else {
            return;
        };
        self.overview_wallpaper_rx = Some(atomical::global_pool().submit_result(move || {
            let path = Path::new(&path);
            let image = (!bwliss_shell::wallpaper::is_video_wallpaper(path))
                .then(|| fs::read(path).ok())
                .flatten()
                .and_then(|bytes| {
                    bwliss_shell::icons::decode_backdrop_asset(&bytes, OVERVIEW_WALLPAPER_DIM).ok()
                })
                .map(Arc::new);
            image.or_else(|| bwliss_shell::wallpaper::decode_wallpaper_thumbnail(path))
        }));
    }

    fn load_overview_icons(&mut self) {
        let windows: Vec<(u64, String)> = self
            .kit_windows
            .iter()
            .map(|client| {
                let icon = self
                    .dock_items
                    .iter()
                    .find(|item| item.windows.iter().any(|window| window.id == client.id))
                    .and_then(|item| item.icon.clone())
                    .or_else(|| client.app_id.clone())
                    .unwrap_or_default();
                (client.id, icon)
            })
            .collect();
        self.overview_icons = windows
            .into_iter()
            .filter_map(|(id, name)| {
                let name = name.trim();
                let asset = (!name.is_empty())
                    .then(|| self.icons.load(name, OVERVIEW_ICON_DIM))
                    .flatten()?;
                Some((id, asset))
            })
            .collect();
    }

    pub(super) fn finish_overview_framed_window_capture(
        &mut self,
        client_id: u64,
        result: Result<(IconAsset, RevealWindowMeta), String>,
    ) {
        self.overview_prefetch_inflight.remove(&client_id);
        let Ok((asset, meta)) = result else {
            return;
        };
        let first = self
            .overview_window_assets
            .insert(client_id, Arc::new(asset))
            .is_none();
        if let Some(overlay) = self.overview_overlay.as_mut().filter(|_| first) {
            overlay.state.picture_arrived(client_id, Instant::now());
        }
        self.overview_window_captures.insert(
            client_id,
            OverviewCapturedWindow {
                meta,
                updated_at: Instant::now(),
            },
        );
        self.dirty_overview |= self.overview_overlay.is_some();
    }

    pub(super) fn tick_overview_prefetch(&mut self, now: Instant) {
        self.poll_overview_pictures();
        let live_ids: std::collections::HashSet<u64> =
            self.kit_windows.iter().map(|c| c.id).collect();
        self.overview_window_captures
            .retain(|id, _| live_ids.contains(id));
        self.overview_window_assets
            .retain(|id, _| live_ids.contains(id));
        self.overview_prefetch_inflight
            .retain(|id| live_ids.contains(id));
        if self.overview_overlay.is_some()
            && self.loading.is_none()
            && self.lockscreen.is_none()
            && self.dock_preview.protocol.has_kit_export()
            && self.dock_preview.protocol.reveal_captures_available()
            && self.overview_prefetch_inflight.len() < CAPTURES_AT_ONCE
            // KitWM draws no frames while it copies a window, which would show in the motion.
            && !self.overview_overlay.as_ref().is_some_and(|overlay| {
                overlay.state.is_turning(unix_millis_now(), &self.look)
            })
        {
            let busy = self
                .overview_overlay
                .as_ref()
                .is_some_and(|overlay| overlay.state.is_dragging());
            let due = !busy
                && self.overview_last_prefetch_at.is_none_or(|last| now.duration_since(last) >= CAPTURE_EVERY);
            let has_missing = self.kit_windows.iter().any(|c| {
                !self.overview_window_captures.contains_key(&c.id)
                    && !self.overview_prefetch_inflight.contains(&c.id)
            });
            if due || has_missing {
                self.overview_last_prefetch_at = Some(now);
                let mut candidates: Vec<(bwliss_shell::kit::KitClient, Option<Instant>)> = self
                    .kit_windows
                    .iter()
                    .filter(|c| !self.overview_prefetch_inflight.contains(&c.id))
                    .filter(|c| due || !self.overview_window_captures.contains_key(&c.id))
                    .map(|c| {
                        let updated = self
                            .overview_window_captures
                            .get(&c.id)
                            .map(|cap| cap.updated_at);
                        (c.clone(), updated)
                    })
                    .collect();

                candidates
                    .retain(|(c, updated)| updated.is_none() || (c.width > 0 && c.height > 0));
                candidates.sort_by_key(|(_, updated)| *updated);
                let budget = CAPTURES_AT_ONCE.saturating_sub(self.overview_prefetch_inflight.len());
                let batch: Vec<_> = candidates
                    .into_iter()
                    .take(budget)
                    .map(|(c, _)| c)
                    .collect();
                if !batch.is_empty() {

                    let infos = self.reveal_preview_match_infos();
                    let mut all_clients = self.kit_windows.clone();
                    all_clients.sort_by_key(|c| c.id);
                    let full_mapping =
                        crate::wayland::dock_preview::match_preview_toplevels(&all_clients, &infos);
                    let index_by_id: std::collections::HashMap<u64, usize> = all_clients
                        .into_iter()
                        .zip(full_mapping)
                        .filter_map(|(c, ti)| ti.map(|i| (c.id, i)))
                        .collect();
                    for client in batch {
                        let Some(&index) = index_by_id.get(&client.id) else {
                            continue;
                        };
                        if self
                            .start_overview_framed_window_capture(index, client.id, now)
                            .is_some()
                        {
                            self.overview_prefetch_inflight.insert(client.id);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn open_overview(&mut self) {
        if self.hand_over(Command::OverviewToggle) {
            return;
        }
        if self.lockscreen.is_some() {
            return;
        }
        self.close_control_centre();
        self.close_launcher();
        self.close_session_menu();
        self.close_switcher();
        self.destroy_screenshot_surface();
        let anchor = self.bar_workspaces_screen_rect();
        if self.overview_overlay.is_none() {
            match self.create_full_overlay_surface("bwliss-overview") {
                Ok(surface) => {
                    let model = self.overview_model_now();
                    self.overview_overlay = Some(OverviewOverlay {
                        surface,
                        state: OverviewState::new(model),
                        presented: false,
                    });
                }
                Err(err) => {
                    atomical::log_error!("Bwliss: could not create workspace overview: {err}");
                    return;
                }
            }
        }
        let model = self.overview_model_now();
        let now_ms = unix_millis_now();
        let now = Instant::now();
        let metrics = bar_surface_metrics(&self.look);
        let inset = if self.look.bar.enabled {
            metrics.top_margin + metrics.strip_height + self.look.bar_popup_gap_px()
        } else {
            self.look.dp(16.0)
        };
        if let Some(overlay) = self.overview_overlay.as_mut() {
            overlay.state.model = model;
            overlay.state.inset = inset;
            overlay.state.from_bottom = self.look.bar.position == "bottom";
            overlay
                .state
                .open_at_instant(now_ms, now, anchor, &self.look);
        }
        self.load_overview_cells();
        self.load_overview_wallpaper();
        self.load_overview_icons();
        self.overview_seen_windows = self.kit_windows.clone();
        self.overview_last_prefetch_at = None;
        self.tick_overview_prefetch(now);
        self.dirty_overview = true;
        atomical::log_prod!("Bwliss: overview opening");
    }

    pub(super) fn close_overview(&mut self) {
        let now_ms = unix_millis_now();
        let now = Instant::now();
        if let Some(overlay) = self.overview_overlay.as_mut() {
            overlay.state.close_at_instant(now_ms, now, &self.look);
        }
        self.dirty_overview = true;
    }

    pub(super) fn destroy_overview(&mut self) {
        if let Some(overlay) = self.overview_overlay.take() {
            Self::destroy_full_overlay(overlay.surface);
        }
        self.overview_last_prefetch_at = None;
        self.dirty_overview = false;
        self.overview_moving = false;
        self.overview_error = None;
    }

    pub(super) fn toggle_overview(&mut self) {
        if self.hand_over(Command::OverviewToggle) {
            return;
        }
        let open = self
            .overview_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.state.open);
        if open {
            self.close_overview();
        } else {
            self.open_overview();
        }
    }

    pub(super) fn dispatch_kit_move_window(&self, window: u64, workspace: u32) {
        if window == 0 || !(1..=31).contains(&workspace) {
            return;
        }
        if self.try_send_shm_command(atomical::ShmCommand::move_client_to_tag(window, workspace)) {
            return;
        }
        atomical::io_pool().submit(move || match bwliss_shell::kit::Kit::from_env() {
            Ok(kit) => {
                if let Err(err) = kit.move_client_to_tag(window, workspace) {
                    atomical::log_error!(
                        "Bwliss: move window {window} to workspace {workspace} failed: {err}"
                    );
                }
            }
            Err(_) => atomical::log_error!("Bwliss: move window failed: Kit IPC is unavailable"),
        });
    }

    pub(super) fn dispatch_kit_close_window(&self, window: u64) {
        if window == 0 {
            return;
        }
        if self.try_send_shm_command(atomical::ShmCommand::close_client(window)) {
            return;
        }
        atomical::io_pool().submit(move || match bwliss_shell::kit::Kit::from_env() {
            Ok(kit) => {
                if let Err(err) = kit.close_client(window) {
                    atomical::log_error!("Bwliss: close window {window} failed: {err}");
                }
            }
            Err(_) => atomical::log_error!("Bwliss: close window failed: Kit IPC is unavailable"),
        });
    }

    pub(super) fn handle_overview_outcome(&mut self, outcome: OverviewOutcome) {
        match outcome {
            OverviewOutcome::FocusWorkspace { workspace, monitor } => {
                self.dispatch_workspace_view(workspace);
                if let Some(monitor) = monitor {
                    atomical::log_prod!("Bwliss: overview focused workspace {workspace} on {monitor}");
                }
            }
            OverviewOutcome::NewWorkspace { workspace, monitor } => {
                self.dispatch_workspace_view(workspace);
                if let Some(monitor) = monitor {
                    atomical::log_prod!("Bwliss: overview created workspace {workspace} on {monitor}");
                }
            }
            OverviewOutcome::Close => self.close_overview(),
        }
    }

    pub(super) fn tick_overview(&mut self, now_ms: u64) {
        let open = self
            .overview_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.state.open);
        let model = open.then(|| self.overview_model_now());
        let changed = open && self.overview_seen_windows != self.kit_windows;
        if changed {
            self.overview_seen_windows = self.kit_windows.clone();
            self.load_overview_icons();
            self.load_overview_cells();
        }
        let Some(overlay) = self.overview_overlay.as_mut() else {
            return;
        };
        if overlay.presented {
            if let Some(pace) = overlay.state.keep_pace(Instant::now(), now_ms, &self.look) {
                atomical::log_prod!(
                    "Bwliss: overview {} in {} frames, longest gap {:.0} ms, {} style",
                    if open { "opened" } else { "closed" },
                    pace.frames,
                    pace.longest.as_secs_f32() * 1000.0,
                    glint::motion::active_style().as_str()
                );
            }
        }
        let mut dirty = changed | overlay.state.prune_pending(now_ms);
        if let Some(model) = model {
            dirty |= overlay.state.model != model;
            overlay.state.model = model;
        }
        let layout = crate::overview::overview_layout(
            &overlay.state,
            &self.look,
            overlay.surface.logical_w as f32,
            overlay.surface.logical_h as f32,
            now_ms,
        );
        dirty |= overlay
            .state
            .advance(now_ms, &self.look, self.motion.reduced, &layout);
        dirty |= overlay.state.is_turning(now_ms, &self.look);
        dirty |= overlay.state.pictures_arriving(Instant::now());
        self.overview_moving = dirty;
        self.dirty_overview |= dirty;
        let destroy = !overlay.state.open
            && overlay.state.closed_at_ms.is_some()
            && overlay.state.reveal_at(now_ms, &self.look) <= 0.01;
        if destroy {
            self.destroy_overview();
        }
    }

    pub(super) fn render_overview(&mut self) {
        let Some(overlay) = self.overview_overlay.as_ref() else {
            self.dirty_overview = false;
            return;
        };
        if !overlay.surface.configured {
            return;
        }
        let now_ms = unix_millis_now();
        let width = overlay.surface.logical_w as f32;
        let height = overlay.surface.logical_h as f32;
        let ui = build_overview_ui(
            &overlay.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
            OverviewPictures {
                wallpaper: self.overview_wallpaper.1.as_ref(),
                windows: Some(&self.overview_window_assets),
                icons: Some(&self.overview_icons),
            },
        );
        let outcome = {
            let Some(overlay) = self.overview_overlay.as_mut() else {
                self.dirty_overview = false;
                return;
            };
            let Some(target) = overlay.surface.target.as_mut() else {
                self.dirty_overview = false;
                return;
            };
            let layers: Vec<&Scene> = ui.layers.iter().collect();
            self.renderer.render_layers(target, &layers)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_overview = false;
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    if !std::mem::replace(&mut overlay.presented, true) {
                        overlay
                            .state
                            .restart_opening(unix_millis_now(), Instant::now());
                        self.dirty_overview = true;
                    }
                }
                self.overview_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.overview_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: overview render failed: {message}");
                    self.overview_error = Some(message);
                }
                self.dirty_overview = false;
            }
        }
    }

    pub(super) fn overview_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let Some(overlay) = self.overview_overlay.as_ref() else {
            return;
        };
        if !overlay.surface.configured || !overlay.state.open {
            return;
        }
        let now_ms = unix_millis_now();
        let width = overlay.surface.logical_w as f32;
        let height = overlay.surface.logical_h as f32;
        let layout =
            crate::overview::overview_layout(&overlay.state, &self.look, width, height, now_ms);
        let (x, y) = (position.0 as f32, position.1 as f32);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    let outcome = overlay.state.pointer_move(x, y, &layout, now_ms);
                    if !matches!(outcome, DragOutcome::None) || overlay.state.hovered_tile.is_some()
                    {
                        self.dirty_overview = true;
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    if !overlay.state.is_dragging() {
                        overlay.state.hovered_tile = None;
                        overlay.state.hovered_window = None;
                        self.dirty_overview = true;
                    }
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    let _ = overlay.state.pointer_press(x, y, &layout, now_ms);
                }
                self.dirty_overview = true;
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let outcome = self
                    .overview_overlay
                    .as_mut()
                    .map(|overlay| overlay.state.pointer_release(x, y, &layout, now_ms))
                    .unwrap_or(DragOutcome::None);
                match outcome {
                    DragOutcome::Clicked { window } => {
                        self.dispatch_kit_focus_window(window);
                        self.close_overview();
                    }
                    DragOutcome::Moved {
                        window,
                        to_workspace,
                        to_monitor,
                        ..
                    } => {
                        self.dispatch_kit_move_window(window, to_workspace);
                        if let Some(monitor) = to_monitor {
                            atomical::log_prod!("Bwliss: moved window {window} to workspace {to_workspace} on {monitor}");
                        }
                    }
                    DragOutcome::None => match layout.hit_test(x, y) {
                        OverviewHit::Tile(tile) | OverviewHit::Plus(tile) => {
                            let activated = self
                                .overview_overlay
                                .as_mut()
                                .and_then(|overlay| overlay.state.activate_tile(tile, now_ms));
                            if let Some(outcome) = activated {
                                self.handle_overview_outcome(outcome);
                            }
                        }
                        OverviewHit::Backdrop => {
                            if let Some(id) = self
                                .bar_workspace_at(x, y)
                                .filter(|id| self.focused_workspace() != Some(*id))
                            {
                                self.dispatch_workspace_view(id);
                            }
                            self.close_overview();
                        }
                        OverviewHit::Window { .. } | OverviewHit::Card => {}
                    },
                    DragOutcome::Pressed { .. } | DragOutcome::Dragging { .. } => {}
                }
                self.dirty_overview = true;
            }
            PointerEventKind::Release { button, .. } if *button == BTN_MIDDLE => {
                if let Some((_, window)) = layout.window_at(x, y) {
                    self.dispatch_kit_close_window(window);
                    if let Some(overlay) = self.overview_overlay.as_mut() {
                        overlay.state.model.windows.retain(|w| w.id != window);
                        overlay.state.prune_pending(now_ms);
                    }
                    self.dirty_overview = true;
                }
            }
            PointerEventKind::Axis {
                vertical,
                horizontal,
                ..
            } => {
                let notches = glint::scroll::axis_notches(
                    vertical.absolute,
                    vertical.discrete,
                    vertical.value120,
                );
                let h_notches = glint::scroll::axis_notches(
                    horizontal.absolute,
                    horizontal.discrete,
                    horizontal.value120,
                );
                let delta = if notches.abs() >= h_notches.abs() {
                    notches
                } else {
                    h_notches
                };
                if delta.abs() > 0.25 {
                    let step = if delta > 0.0 { 1 } else { -1 };
                    if let Some(overlay) = self.overview_overlay.as_mut() {
                        overlay.state.move_selection(step, 0, &layout);
                    }
                    self.dirty_overview = true;
                }
            }
            _ => {}
        }
    }

    pub(super) fn dispatch_kit_focus_window(&mut self, window: u64) {
        if window == 0 {
            return;
        }
        if self.send_shm_command(atomical::ShmCommand::focus_client(window)) {
            return;
        }
        match self.dock.focus_client(window) {
            DispatchOutcome::Queued | DispatchOutcome::AlreadyPending => {}
            DispatchOutcome::Unavailable => {
                atomical::log_error!("Bwliss: focus window {window} failed: Kit IPC is unavailable")
            }
            DispatchOutcome::Failed => {
                atomical::log_error!("Bwliss: focus window {window} failed: could not start focus worker")
            }
        }
    }

    pub(super) fn overview_key(&mut self, event: &KeyEvent) {
        let Some(overlay) = self.overview_overlay.as_ref() else {
            return;
        };
        if !overlay.state.open {
            return;
        }
        let now_ms = unix_millis_now();
        let width = overlay.surface.logical_w as f32;
        let height = overlay.surface.logical_h as f32;
        let layout =
            crate::overview::overview_layout(&overlay.state, &self.look, width, height, now_ms);
        match event.keysym {
            Keysym::Escape => self.close_overview(),
            Keysym::Left => {
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    overlay.state.move_selection(-1, 0, &layout);
                }
                self.dirty_overview = true;
            }
            Keysym::Right => {
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    overlay.state.move_selection(1, 0, &layout);
                }
                self.dirty_overview = true;
            }
            Keysym::Up => {
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    overlay.state.move_selection(0, -1, &layout);
                }
                self.dirty_overview = true;
            }
            Keysym::Down => {
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    overlay.state.move_selection(0, 1, &layout);
                }
                self.dirty_overview = true;
            }
            Keysym::Tab => {
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    overlay.state.move_selection(
                        if self.shift_pressed { -1 } else { 1 },
                        0,
                        &layout,
                    );
                }
                self.dirty_overview = true;
            }
            Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                let outcome = self.overview_overlay.as_mut().and_then(|overlay| {
                    overlay.state.activate_hovered_or_selected(&layout, now_ms)
                });
                if let Some(outcome) = outcome {
                    self.handle_overview_outcome(outcome);
                }
                self.dirty_overview = true;
            }
            Keysym::Delete | Keysym::BackSpace => {
                let target = self.overview_overlay.as_ref().and_then(|overlay| {
                    overlay.state.hovered_window.or_else(|| {
                        overlay.state.selected.and_then(|tile| {
                            overlay
                                .state
                                .model
                                .tiles
                                .get(tile)
                                .and_then(|tile| tile.windows.last())
                                .map(|window| window.id)
                        })
                    })
                });
                if let Some(window) = target {
                    self.dispatch_kit_close_window(window);
                    if let Some(overlay) = self.overview_overlay.as_mut() {
                        overlay.state.model.windows.retain(|w| w.id != window);
                        overlay.state.prune_pending(now_ms);
                    }
                    self.dirty_overview = true;
                }
            }
            Keysym::plus | Keysym::equal => {
                let workspace = self
                    .overview_overlay
                    .as_ref()
                    .map(|overlay| overlay.state.free_workspace_id())
                    .unwrap_or(1);
                let outcome = OverviewOutcome::NewWorkspace {
                    workspace,
                    monitor: None,
                };
                self.handle_overview_outcome(outcome);
            }
            Keysym::_1
            | Keysym::_2
            | Keysym::_3
            | Keysym::_4
            | Keysym::_5
            | Keysym::_6
            | Keysym::_7
            | Keysym::_8
            | Keysym::_9
            | Keysym::_0 => {
                let ws = match event.keysym {
                    Keysym::_1 => 1,
                    Keysym::_2 => 2,
                    Keysym::_3 => 3,
                    Keysym::_4 => 4,
                    Keysym::_5 => 5,
                    Keysym::_6 => 6,
                    Keysym::_7 => 7,
                    Keysym::_8 => 8,
                    Keysym::_9 => 9,
                    _ => 10,
                };
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    if let Some(idx) = overlay
                        .state
                        .model
                        .tiles
                        .iter()
                        .position(|t| t.workspace == Some(ws))
                    {
                        if let Some(outcome) = overlay.state.activate_tile(idx, now_ms) {
                            self.handle_overview_outcome(outcome);
                        }
                        self.dirty_overview = true;
                    }
                }
            }
            _ => {}
        }
    }
}
