// SPDX-License-Identifier: LicenseRef-Unknown
//! Overview overlay, Kit window dispatch and input.

use super::*;

impl App {

    // -----------------------------------------------------------------
    // Workspace overview
    // -----------------------------------------------------------------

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
        let windows: Vec<OverviewWindow> = self
            .kit_windows
            .iter()
            .map(|client| {
                let workspace = client
                    .tags
                    .first()
                    .copied()
                    .filter(|tag| *tag > 0)
                    .unwrap_or(active_workspace);
                OverviewWindow::new(
                    client.id,
                    client.title.clone().unwrap_or_default(),
                    client.app_id.clone().unwrap_or_default(),
                    workspace,
                    &monitor_name,
                )
                .with_rect(
                    client.x as f32,
                    client.y as f32,
                    client.width.max(1) as f32,
                    client.height.max(1) as f32,
                )
            })
            .collect();
        model_from_windows(
            &windows,
            &[monitor],
            active_workspace,
            workspace_ids.len().max(1),
        )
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
                    eprintln!("Bwliss: could not create workspace overview: {err}");
                    return;
                }
            }
        }
        let model = self.overview_model_now();
        let now_ms = unix_millis_now();
        if let Some(overlay) = self.overview_overlay.as_mut() {
            overlay.state.model = model;
            overlay.state.open_at(now_ms);
        }
        self.dirty_overview = true;
        eprintln!("Bwliss: overview opened");
    }

    pub(super) fn close_overview(&mut self) {
        let now_ms = unix_millis_now();
        if let Some(overlay) = self.overview_overlay.as_mut() {
            overlay.state.close(now_ms);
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
        let _ = thread::Builder::new()
            .name("bwliss-move-window".to_owned())
            .spawn(move || match bwliss_shell::kit::Kit::from_env() {
                Ok(kit) => {
                    if let Err(err) = kit.move_client_to_tag(window, workspace) {
                        eprintln!("Bwliss: move window {window} to workspace {workspace} failed: {err}");
                    }
                }
                Err(_) => eprintln!("Bwliss: move window failed: Kit IPC is unavailable"),
            });
    }

    pub(super) fn dispatch_kit_close_window(&self, window: u64) {
        if window == 0 {
            return;
        }
        let _ = thread::Builder::new()
            .name("bwliss-close-window".to_owned())
            .spawn(move || match bwliss_shell::kit::Kit::from_env() {
                Ok(kit) => {
                    if let Err(err) = kit.close_client(window) {
                        eprintln!("Bwliss: close window {window} failed: {err}");
                    }
                }
                Err(_) => eprintln!("Bwliss: close window failed: Kit IPC is unavailable"),
            });
    }

    pub(super) fn handle_overview_outcome(&mut self, outcome: OverviewOutcome) {
        match outcome {
            OverviewOutcome::FocusWorkspace { workspace, monitor } => {
                self.dispatch_workspace_view(workspace);
                if let Some(monitor) = monitor {
                    eprintln!("Bwliss: overview focused workspace {workspace} on {monitor}");
                }
            }
            OverviewOutcome::NewWorkspace { workspace, monitor } => {
                self.dispatch_workspace_view(workspace);
                if let Some(monitor) = monitor {
                    eprintln!("Bwliss: overview created workspace {workspace} on {monitor}");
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
        let ui = build_overview_ui(
            &overlay.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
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
            self.renderer.render(target, &ui.scene)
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
                    eprintln!("Bwliss: overview render failed: {message}");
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
        let ui = build_overview_ui(
            &overlay.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
        );
        let layout = ui.layout;
        let (x, y) = (position.0 as f32, position.1 as f32);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    let outcome = overlay.state.pointer_move(x, y, &layout, now_ms);
                    if !matches!(outcome, DragOutcome::None) || overlay.state.hovered_tile.is_some() {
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
                            eprintln!("Bwliss: moved window {window} to workspace {to_workspace} on {monitor}");
                        }
                    }
                    DragOutcome::Swapped { a, b } => {
                        eprintln!("Bwliss: swap window {a} with {b} is not supported by this Kit version");
                    }
                    DragOutcome::Pressed { .. } | DragOutcome::Dragging { .. } | DragOutcome::None => {}
                }
                if !layout.card.contains(x, y)
                    && !self
                        .overview_overlay
                        .as_ref()
                        .is_some_and(|overlay| overlay.state.is_dragging())
                {
                    if let Some(overlay) = self.overview_overlay.as_mut() {
                        if overlay.state.hovered_window.is_none() && overlay.state.selected.is_none() {
                            overlay.state.close(now_ms);
                        }
                    }
                }
                self.dirty_overview = true;
            }
            _ => {}
        }
    }

    pub(super) fn dispatch_kit_focus_window(&mut self, window: u64) {
        if window == 0 {
            return;
        }
        match self.dock.focus_client(window) {
            DispatchOutcome::Queued | DispatchOutcome::AlreadyPending => {}
            DispatchOutcome::Unavailable => {
                eprintln!("Bwliss: focus window {window} failed: Kit IPC is unavailable")
            }
            DispatchOutcome::Failed => {
                eprintln!("Bwliss: focus window {window} failed: could not start focus worker")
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
        let ui = build_overview_ui(
            &overlay.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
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
                    overlay.state.move_selection(if self.shift_pressed { -1 } else { 1 }, 0, &layout);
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
                let target = self
                    .overview_overlay
                    .as_ref()
                    .and_then(|overlay| overlay.state.hovered_window.or_else(|| {
                        overlay.state.selected.and_then(|tile| {
                            overlay
                                .state
                                .model
                                .tiles
                                .get(tile)
                                .and_then(|tile| tile.windows.last())
                                .map(|window| window.id)
                        })
                    }));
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
            _ => {}
        }
    }
}
