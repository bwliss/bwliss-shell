// SPDX-License-Identifier: MPL-2.0
//! Overview overlay, Kit window dispatch and input.

use super::*;

impl App {
    // -----------------------------------------------------------------
    // Workspace overview
    // -----------------------------------------------------------------

    pub(super) fn bar_workspaces_screen_rect(&self) -> Option<Rect> {
        let model = self.bar_hover_model();
        let layout = full_bar_layout(&model, &self.look, 0.0, None);
        layout.workspaces.map(|rect| self.bar_rect_to_screen(rect))
    }

    pub(super) fn overview_model_now(&self) -> crate::overview::OverviewModel {
        let (width, height) = self.screen_logical_size().unwrap_or((1280, 800));
        let width = width as f32;
        let height = height as f32;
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
            .map(|client| {
                let workspace = client
                    .tags
                    .first()
                    .copied()
                    .filter(|tag| *tag > 0)
                    .unwrap_or(active_workspace);
                let (x, y, w, h) = if let Some(cap) = self.overview_window_captures.get(&client.id)
                {
                    (
                        cap.meta.x,
                        cap.meta.y,
                        cap.meta.w.max(1.0),
                        cap.meta.h.max(1.0),
                    )
                } else {
                    (
                        client.x as f32,
                        client.y as f32,
                        client.width.max(1) as f32,
                        client.height.max(1) as f32,
                    )
                };
                OverviewWindow::new(
                    client.id,
                    client.title.clone().unwrap_or_default(),
                    client.app_id.clone().unwrap_or_default(),
                    workspace,
                    &monitor_name,
                )
                .with_rect(x, y, w, h)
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

    pub(super) fn finish_overview_framed_window_capture(
        &mut self,
        client_id: u64,
        result: Result<(IconAsset, RevealWindowMeta), String>,
    ) {
        self.overview_prefetch_inflight.remove(&client_id);
        let Ok((asset, mut meta)) = result else {
            return;
        };
        // KitWM clears `client.frame` for inactive workspaces, so
        // `window_export_resolve` falls back to `(0, 0)` when a window is
        // hidden on another tag. Preserve the last known non-zero position
        // when the window isn't currently mapped on the active workspace.
        let is_inactive = self
            .kit_windows
            .iter()
            .find(|c| c.id == client_id)
            .is_some_and(|c| c.width == 0 || c.height == 0);
        if is_inactive && meta.x == 0.0 && meta.y == 0.0 {
            if let Some(prev) = self.overview_window_captures.get(&client_id) {
                if prev.meta.x != 0.0 || prev.meta.y != 0.0 {
                    meta.x = prev.meta.x;
                    meta.y = prev.meta.y;
                }
            }
        }
        let asset = Arc::new(asset);
        let now = Instant::now();
        self.overview_window_assets
            .insert(client_id, Arc::clone(&asset));
        self.overview_window_captures.insert(
            client_id,
            OverviewCapturedWindow {
                asset,
                meta,
                updated_at: now,
            },
        );
        if let Some(client) = self.kit_windows.iter().find(|c| c.id == client_id) {
            let ws = client.tags.first().copied().filter(|t| *t > 0).unwrap_or(1);
            self.overview_ws_dirty.insert(ws);
        }
        if self.overview_overlay.is_some() {
            self.dirty_overview = true;
        }
    }

    /// Background prefetch & async workspace compositing so framed window
    /// snapshots (with decor, z-order, and exact alignment) are ready before
    /// the user even opens the overview.
    pub(super) fn tick_overview_prefetch(&mut self, now: Instant) {
        // 1. Poll finished async workspace composite job.
        let completed = self
            .overview_ws_composite_rx
            .as_ref()
            .and_then(|rx| match rx.try_recv() {
                Ok(res) => Some(res),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(OverviewCompositeResult {
                    workspace: 0,
                    gen: 0,
                    image: None,
                }),
            });
        if let Some(res) = completed {
            self.overview_ws_composite_rx = None;
            if res.workspace > 0 && res.gen == self.overview_ws_gen {
                if let Some(image) = res.image {
                    self.overview_ws_composites
                        .insert(res.workspace, Arc::new(image));
                } else {
                    self.overview_ws_composites.remove(&res.workspace);
                }
                if self.overview_overlay.is_some() {
                    self.dirty_overview = true;
                }
            }
        }

        // 2. Prune captures for closed windows & mark affected workspaces dirty.
        let live_ids: std::collections::HashSet<u64> =
            self.kit_windows.iter().map(|c| c.id).collect();
        let before = self.overview_window_captures.len();
        self.overview_window_captures
            .retain(|id, _| live_ids.contains(id));
        self.overview_window_assets
            .retain(|id, _| live_ids.contains(id));
        self.overview_prefetch_inflight
            .retain(|id| live_ids.contains(id));
        if self.overview_window_captures.len() != before {
            self.overview_ws_gen = self.overview_ws_gen.wrapping_add(1);
            for ws in 1..=31u32 {
                if self.overview_ws_composites.contains_key(&ws) {
                    self.overview_ws_dirty.insert(ws);
                }
            }
        }

        // 3. Kick off a small batch of `kit_window_export_v1` framed captures.
        if self.loading.is_none()
            && self.lockscreen.is_none()
            && self.dock_preview.protocol.has_kit_export()
            && self.dock_preview.protocol.reveal_captures_available()
            && self.overview_prefetch_inflight.len() < 4
        {
            let due = self
                .overview_last_prefetch_at
                .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(2500));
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
                    .map(|c| {
                        let updated = self
                            .overview_window_captures
                            .get(&c.id)
                            .map(|cap| cap.updated_at);
                        (c.clone(), updated)
                    })
                    .collect();
                // Uncaptured windows first, then stalest (skip re-capturing
                // inactive windows that already have a snapshot so they don't
                // drift to (0,0) when KitWM drops their frame off-workspace).
                candidates
                    .retain(|(c, updated)| updated.is_none() || (c.width > 0 && c.height > 0));
                candidates.sort_by_key(|(_, updated)| *updated);
                let budget = 4usize.saturating_sub(self.overview_prefetch_inflight.len());
                let batch: Vec<_> = candidates
                    .into_iter()
                    .take(budget)
                    .map(|(c, _)| c)
                    .collect();
                if !batch.is_empty() {
                    // Always match against the FULL sorted client list so
                    // duplicate app_id+title windows (e.g. multiple Ghosttys)
                    // never cross-wire across workspaces between batches.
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

        // 4. Spawn async background composite for one dirty workspace.
        if self.overview_ws_composite_rx.is_none() {
            if let Some(&ws) = self.overview_ws_dirty.iter().next() {
                self.overview_ws_dirty.remove(&ws);
                let (mw, mh) = self.screen_logical_size().unwrap_or((1920, 1080));
                let mut layers: Vec<(Arc<IconAsset>, RevealWindowMeta, u32)> = self
                    .kit_windows
                    .iter()
                    .filter(|c| c.tags.first().copied().unwrap_or(1) == ws)
                    .filter_map(|c| {
                        let cap = self.overview_window_captures.get(&c.id)?;
                        Some((Arc::clone(&cap.asset), cap.meta, c.z_order.unwrap_or(0)))
                    })
                    .collect();
                if layers.is_empty() {
                    self.overview_ws_composites.remove(&ws);
                } else {
                    layers.sort_by_key(|(_, _, z)| *z);
                    let gen = self.overview_ws_gen;
                    let mw = mw.max(1) as f32;
                    let mh = mh.max(1) as f32;
                    self.overview_ws_composite_rx =
                        Some(atomical::global_pool().submit_result(move || {
                            let image = composite_workspace_thumbnail(layers, mw, mh);
                            OverviewCompositeResult {
                                workspace: ws,
                                gen,
                                image,
                            }
                        }));
                }
            }
        }
    }

    pub(super) fn open_overview(&mut self) {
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
        if let Some(overlay) = self.overview_overlay.as_mut() {
            overlay.state.model = model;
            overlay.state.open_at_instant(now_ms, now, anchor);
        }
        self.overview_last_prefetch_at = None;
        self.tick_overview_prefetch(now);
        self.dirty_overview = true;
        atomical::log_prod!("Bwliss: overview opened");
    }

    pub(super) fn close_overview(&mut self) {
        let now_ms = unix_millis_now();
        let now = Instant::now();
        if let Some(overlay) = self.overview_overlay.as_mut() {
            overlay.state.close_at_instant(now_ms, now);
        }
        self.dirty_overview = true;
    }

    pub(super) fn destroy_overview(&mut self) {
        if let Some(overlay) = self.overview_overlay.take() {
            Self::destroy_full_overlay(overlay.surface);
        }
        self.dirty_overview = false;
        self.overview_error = None;
    }

    pub(super) fn toggle_overview(&mut self) {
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
        let Some(overlay) = self.overview_overlay.as_mut() else {
            return;
        };
        if overlay.state.prune_pending(now_ms) {
            self.dirty_overview = true;
        }
        if let Some(model) = model {
            if overlay.state.pending_moves.is_empty() && overlay.state.pending_swaps.is_empty() {
                overlay.state.model = model;
            } else {
                overlay.state.model.windows = model.windows;
                overlay.state.model.monitors = model.monitors;
                overlay.state.model.active_workspace = model.active_workspace;
                overlay.state.model.groups = model.groups;
                overlay.state.model.tiles = model.tiles;
            }
        }
        overlay
            .state
            .advance_tile_hover(now_ms, &self.look, self.motion.reduced);
        if overlay.state.open || overlay.state.is_visible(now_ms, &self.look) {
            self.dirty_overview = true;
        }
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
        let ui = build_overview_ui_with_snapshots(
            &overlay.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
            OverviewSnapshots {
                workspaces: Some(&self.overview_ws_composites),
                windows: Some(&self.overview_window_assets),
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
            let mut layers: Vec<&Scene> = Vec::with_capacity(3);
            layers.push(&ui.scene);
            if let Some(content) = ui.clipped_content.as_ref() {
                layers.push(content);
            }
            if let Some(ghost) = ui.ghost.as_ref() {
                layers.push(ghost);
            }
            if layers.len() == 1 {
                self.renderer.render(target, &ui.scene)
            } else {
                self.renderer.render_layers(target, &layers)
            }
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_overview = self.overview_overlay.as_ref().is_some_and(|overlay| {
                    overlay.state.open
                        || overlay.state.closed_at_ms.is_some()
                        || overlay.state.is_dragging()
                });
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
                        self.overview_ws_dirty.insert(to_workspace);
                        if let Some(monitor) = to_monitor {
                            atomical::log_prod!("Bwliss: moved window {window} to workspace {to_workspace} on {monitor}");
                        }
                    }
                    DragOutcome::Swapped { a, b } => {
                        atomical::log_prod!(
                            "Bwliss: swap window {a} with {b} is not supported by this Kit version"
                        );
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
        let ui = build_overview_ui_with_snapshots(
            &overlay.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
            OverviewSnapshots {
                workspaces: Some(&self.overview_ws_composites),
                windows: Some(&self.overview_window_assets),
            },
        );
        let layout = ui.layout;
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

/// Composites one workspace's captured `kit_window_export_v1` window layers
/// (with real decor, rounded corners, and soft drop shadow) in exact `z_order`
/// onto a static premultiplied RGBA thumbnail off the UI thread.
fn composite_workspace_thumbnail(
    layers: Vec<(Arc<IconAsset>, RevealWindowMeta, u32)>,
    monitor_w: f32,
    monitor_h: f32,
) -> Option<IconAsset> {
    if layers.is_empty() || !monitor_w.is_finite() || !monitor_h.is_finite() {
        return None;
    }
    let mw = monitor_w.max(1.0);
    let mh = monitor_h.max(1.0);
    let aspect = (mw / mh).clamp(0.5, 3.6);
    let out_w = 480u32;
    let out_h = ((out_w as f32 / aspect).round() as u32).clamp(120, 480);
    let mut canvas = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    let sx = out_w as f32 / mw;
    let sy = out_h as f32 / mh;

    for (asset, meta, _) in layers {
        if asset.width == 0 || asset.height == 0 || meta.w <= 0.0 || meta.h <= 0.0 {
            continue;
        }
        let (mut dx0, mut dy0) = (meta.x * sx, meta.y * sy);
        let dw = meta.w * sx;
        let dh = meta.h * sy;
        // Older KitWM builds report `(0, 0)` for inactive windows whose
        // `client.frame` is cleared; center floating-sized fallbacks instead
        // of pinning them to the top-left corner.
        if meta.x == 0.0 && meta.y == 0.0 && dw < out_w as f32 * 0.96 && dh < out_h as f32 * 0.96 {
            dx0 = ((out_w as f32 - dw) * 0.5).max(0.0);
            dy0 = ((out_h as f32 - dh) * 0.5).max(0.0);
        }

        // Soft rounded drop shadow matching KitWM's shadow metadata.
        if meta.shadow_opacity > 0.01 && meta.shadow_blur > 0.5 {
            let blur = (meta.shadow_blur * sx).clamp(1.0, 14.0);
            let ox = meta.shadow_offset[0] * sx;
            let oy = meta.shadow_offset[1] * sy;
            let smin_x = (dx0 + ox - blur).floor().max(0.0) as i32;
            let smin_y = (dy0 + oy - blur).floor().max(0.0) as i32;
            let smax_x = (dx0 + ox + dw + blur).ceil().min(out_w as f32) as i32;
            let smax_y = (dy0 + oy + dh + blur).ceil().min(out_h as f32) as i32;
            let sr = meta.shadow_color[0].clamp(0.0, 1.0);
            let sg = meta.shadow_color[1].clamp(0.0, 1.0);
            let sb = meta.shadow_color[2].clamp(0.0, 1.0);
            let base_a = (meta.shadow_opacity * 1.4).clamp(0.0, 0.55);
            let cx = dx0 + ox + dw * 0.5;
            let cy = dy0 + oy + dh * 0.5;
            let hx = (dw * 0.5).max(1.0);
            let hy = (dh * 0.5).max(1.0);
            for py in smin_y..smax_y {
                let ry = (py as f32 + 0.5 - cy).abs() - hy;
                for px in smin_x..smax_x {
                    let rx = (px as f32 + 0.5 - cx).abs() - hx;
                    let qx = rx.max(0.0);
                    let qy = ry.max(0.0);
                    let dist = (qx * qx + qy * qy).sqrt();
                    if dist >= blur {
                        continue;
                    }
                    let t = 1.0 - dist / blur;
                    let sa = base_a * t * t;
                    if sa <= 0.002 {
                        continue;
                    }
                    let idx = ((py as usize) * (out_w as usize) + (px as usize)) * 4;
                    let inv = 1.0 - sa;
                    canvas[idx] =
                        ((sr * sa) * 255.0 + canvas[idx] as f32 * inv).clamp(0.0, 255.0) as u8;
                    canvas[idx + 1] =
                        ((sg * sa) * 255.0 + canvas[idx + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                    canvas[idx + 2] =
                        ((sb * sa) * 255.0 + canvas[idx + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                    canvas[idx + 3] =
                        (sa * 255.0 + canvas[idx + 3] as f32 * inv).clamp(0.0, 255.0) as u8;
                }
            }
        }

        // Bilinear premultiplied SrcOver blit of the window image.
        let min_x = dx0.floor().max(0.0) as i32;
        let min_y = dy0.floor().max(0.0) as i32;
        let max_x = (dx0 + dw).ceil().min(out_w as f32) as i32;
        let max_y = (dy0 + dh).ceil().min(out_h as f32) as i32;
        let sw = asset.width as f32;
        let sh = asset.height as f32;
        let src = &asset.pixels;
        let src_stride = asset.width as usize * 4;
        for py in min_y..max_y {
            let v = ((py as f32 + 0.5 - dy0) / dh * sh - 0.5).clamp(0.0, sh - 1.0);
            let y0 = v.floor() as usize;
            let y1 = (y0 + 1).min(asset.height as usize - 1);
            let fy = v - y0 as f32;
            for px in min_x..max_x {
                let u = ((px as f32 + 0.5 - dx0) / dw * sw - 0.5).clamp(0.0, sw - 1.0);
                let x0 = u.floor() as usize;
                let x1 = (x0 + 1).min(asset.width as usize - 1);
                let fx = u - x0 as f32;

                let i00 = y0 * src_stride + x0 * 4;
                let i10 = y0 * src_stride + x1 * 4;
                let i01 = y1 * src_stride + x0 * 4;
                let i11 = y1 * src_stride + x1 * 4;
                let w00 = (1.0 - fx) * (1.0 - fy);
                let w10 = fx * (1.0 - fy);
                let w01 = (1.0 - fx) * fy;
                let w11 = fx * fy;

                let sr = src[i00] as f32 * w00
                    + src[i10] as f32 * w10
                    + src[i01] as f32 * w01
                    + src[i11] as f32 * w11;
                let sg = src[i00 + 1] as f32 * w00
                    + src[i10 + 1] as f32 * w10
                    + src[i01 + 1] as f32 * w01
                    + src[i11 + 1] as f32 * w11;
                let sb = src[i00 + 2] as f32 * w00
                    + src[i10 + 2] as f32 * w10
                    + src[i01 + 2] as f32 * w01
                    + src[i11 + 2] as f32 * w11;
                let sa = (src[i00 + 3] as f32 * w00
                    + src[i10 + 3] as f32 * w10
                    + src[i01 + 3] as f32 * w01
                    + src[i11 + 3] as f32 * w11)
                    / 255.0;
                if sa <= 0.002 {
                    continue;
                }
                let inv = 1.0 - sa;
                let idx = ((py as usize) * (out_w as usize) + (px as usize)) * 4;
                canvas[idx] = (sr + canvas[idx] as f32 * inv).clamp(0.0, 255.0) as u8;
                canvas[idx + 1] = (sg + canvas[idx + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                canvas[idx + 2] = (sb + canvas[idx + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                canvas[idx + 3] =
                    (sa * 255.0 + canvas[idx + 3] as f32 * inv).clamp(0.0, 255.0) as u8;
            }
        }
    }
    IconAsset::from_premultiplied_rgba(out_w, out_h, canvas).ok()
}
