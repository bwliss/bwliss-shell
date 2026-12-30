// SPDX-License-Identifier: MPL-2.0
//! Wallpaper service polling and workspace updates.

use super::*;

impl App {
    pub(super) fn poll_wallpaper(&mut self) {
        self.poll_wallpaper_jobs();
        if self.wallpaper_checked.poll() {
            self.refresh_wallpaper_snapshot();
            self.refresh_wallpaper_candidates();
        }
    }

    pub(super) fn wallpaper_candidate_paths(&self) -> Result<Vec<PathBuf>, String> {
        let folder = self
            .prefs
            .extra
            .get("wallpaperFolder")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&self.look.wallpaper_folder)
            .trim();
        if folder.is_empty() {
            Ok(wallpaper::default_candidates())
        } else if Path::new(folder).is_absolute() {
            Ok(wallpaper::list_wallpapers_in(Path::new(folder)))
        } else {
            Err("Wallpaper folder must be an absolute path".to_owned())
        }
    }

    pub(super) fn refresh_wallpaper_candidates(&mut self) {
        let used_here = part::owns(Part::Settings)
            || part::owns(Part::Launcher)
            || part::owns(Part::Desktop);
        if !used_here {
            return;
        }
        if self.loading.is_some() {
            return;
        }
        let Ok(next) = self.wallpaper_candidate_paths() else {
            return;
        };
        if next != self.wallpaper_candidates {
            self.wallpaper_candidates = next;
            self.spawn_wallpaper_thumb_worker();
            if self.settings_is_visible() {
                self.dirty_settings = true;
            }
        } else {
            let cached_len = self.wallpaper_thumbs.lock().map_or(0, |g| g.len());
            if cached_len != self.wallpaper_thumb_seen {
                self.wallpaper_thumb_seen = cached_len;
                if self.settings_is_visible() {
                    self.dirty_settings = true;
                }
            }
            if cached_len < self.wallpaper_candidates.len() && self.settings_is_visible() {
                self.spawn_wallpaper_thumb_worker();
            }
        }
    }

    pub(super) fn spawn_wallpaper_thumb_worker(&mut self) {
        let folder = self
            .prefs
            .extra
            .get("wallpaperFolder")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&self.look.wallpaper_folder)
            .trim()
            .to_owned();
        if !folder.is_empty() && !Path::new(&folder).is_absolute() {
            return;
        }
        use std::sync::atomic::Ordering;
        if self.wallpaper_thumb_worker.swap(true, Ordering::SeqCst) {
            return;
        }
        let cache = std::sync::Arc::clone(&self.wallpaper_thumbs);
        let running = std::sync::Arc::clone(&self.wallpaper_thumb_worker);
        std::thread::spawn(move || {
            let candidates = if folder.is_empty() {
                wallpaper::default_candidates()
            } else {
                wallpaper::list_wallpapers_in(Path::new(&folder))
            };
            let made = bwliss_shell::wallpaper::ensure_wallpaper_thumbnails(&candidates, &cache);
            if made > 0 {
                atomical::log_prod!("Bwliss: wallpaper thumbnails cached: {made}");
            }
            running.store(false, Ordering::SeqCst);
        });
    }

    pub(super) fn preferred_wallpaper_mode(&self) -> SetMode {
        if self
            .prefs
            .extra
            .get("autoColorMode")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            return SetMode::Auto;
        }
        match self
            .prefs
            .extra
            .get("colorMode")
            .and_then(serde_json::Value::as_str)
        {
            Some("light") => SetMode::Light,
            Some("auto") => SetMode::Auto,
            _ => SetMode::Dark,
        }
    }

    pub(super) fn apply_wallpaper_path(&mut self, path: &Path) {
        let sel = bwliss_wallpaper::resolve_prefs_transition_selection(&self.prefs.extra);
        let duration = bwliss_wallpaper::config::resolve_prefs_duration(&self.prefs.extra);
        let angle = bwliss_wallpaper::config::resolve_prefs_angle(&self.prefs.extra);
        let transitions_csv = sel.to_id_list().join(",");
        let mut wall_cmd = std::process::Command::new("bwliss-wallpaper");
        wall_cmd
            .arg("img")
            .arg(path)
            .args(["--transition", &transitions_csv])
            .args(["--duration", &format!("{duration:.2}")])
            .args(["--angle", &format!("{angle:.1}")])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        match wall_cmd.spawn() {
            Ok(_) => {
                let _ = bwliss_wallpaper::config::write_current_wallpaper(path);
                self.wallpaper_error = None;
                self.dirty_settings = true;
                atomical::log_prod!(
                    "Bwliss: bwliss-wallpaper set requested: {} (pool: {transitions_csv})",
                    path.display()
                );
                // still run matugen/palette hook if available
                let mode = self.preferred_wallpaper_mode();
                let mut cfg = bwliss_wallpaper::load_config();
                cfg.set_selection(&sel);
                cfg.duration_secs = duration;
                cfg.angle_deg = angle;
                let _ = bwliss_wallpaper::save_config(&cfg);
                if self.wallpaper.script_is_available() {
                    let _ = std::process::Command::new(self.wallpaper.script())
                        .arg(path)
                        .arg(mode.as_str())
                        .env("BWLISS_WALLPAPER_SKIP_DAEMON", "1")
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn();
                }
                self.refresh_wallpaper_snapshot();
                return;
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => atomical::log_error!("Bwliss: bwliss-wallpaper spawn failed: {err}"),
        }
        if !self.wallpaper.script_is_available() {
            self.set_wallpaper_error(wallpaper_script_unavailable_message(
                self.wallpaper.script(),
            ));
            return;
        }
        let mode = self.preferred_wallpaper_mode();
        match self.wallpaper.set_wallpaper(path, mode) {
            Ok(job) => {
                let pid = job.pid();
                self.wallpaper_jobs.push(job);
                self.wallpaper_error = None;
                self.dirty_settings = true;
                atomical::log_prod!(
                    "Bwliss: wallpaper request started (pid {pid}): {} (Lucid applies transition and matugen colours)",
                    path.display()
                );
                self.refresh_wallpaper_snapshot();
            }
            Err(err) => self.set_wallpaper_error(format!("Could not set wallpaper: {err}")),
        }
    }

    pub(super) fn poll_wallpaper_jobs(&mut self) {
        let mut failure: Option<String> = None;
        let mut completed_ok = false;
        self.wallpaper_jobs.retain_mut(|job| match job.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                let pid = job.pid();
                if status.success() {
                    atomical::log_prod!("Bwliss: wallpaper script finished (pid {pid})");
                    completed_ok = true;
                } else {

                    failure = Some(format!("Wallpaper script failed: {status}"));
                }
                false
            }
            Err(err) => {
                atomical::log_error!(
                    "Bwliss: could not check wallpaper script status (pid {}): {err}",
                    job.pid()
                );
                failure = Some(format!("Wallpaper script status unavailable: {err}"));
                false
            }
        });
        if let Some(message) = failure {
            self.set_wallpaper_error(message);
        } else if completed_ok {
            if self.wallpaper_error.take().is_some() {
                self.dirty_settings = true;
            }

            self.refresh_palette_if_changed();
        }
    }

    pub(super) fn refresh_wallpaper_snapshot(&mut self) -> bool {
        if let Err(err) = self.wallpaper.refresh() {
            atomical::log_error!("Bwliss: wallpaper cache refresh failed: {err}");
            return false;
        }
        let latest = self.wallpaper.snapshot().clone();
        if latest == self.wallpaper_snapshot {
            return false;
        }
        let previous = std::mem::replace(&mut self.wallpaper_snapshot, latest);
        let current_changed = previous.current != self.wallpaper_snapshot.current;
        if current_changed {
            let describe = |snapshot: &WallpaperSnapshot| {
                snapshot
                    .current
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "none".to_owned())
            };
            atomical::log_prod!(
                "Bwliss: wallpaper changed: {} -> {}",
                describe(&previous),
                describe(&self.wallpaper_snapshot)
            );

            if self.wallpaper_error.take().is_some() {
                self.dirty_settings = true;
            }

            self.refresh_palette_if_changed();
        }
        self.dirty_bar = true;
        if self.settings_is_visible() {
            self.dirty_settings = true;
        }
        self.launcher_state.set_environment(
            self.wallpaper_snapshot.current.clone(),
            self.wallpaper_snapshot.theme.clone(),
        );
        if self.launcher.is_some() {
            self.dirty_launcher = true;
        }
        true
    }

    pub(super) fn set_wallpaper_error(&mut self, message: String) {
        atomical::log_prod!("Bwliss: wallpaper: {message}");
        self.wallpaper_error = Some(message);
        self.dirty_settings = true;
    }

    pub(super) fn cycle_wallpaper(&mut self, direction: i32) {
        let folder_label = self
            .prefs
            .extra
            .get("wallpaperFolder")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&self.look.wallpaper_folder)
            .trim()
            .to_owned();
        let candidates = match self.wallpaper_candidate_paths() {
            Ok(candidates) => candidates,
            Err(message) => {
                self.set_wallpaper_error(message);
                return;
            }
        };
        self.wallpaper_candidates = candidates.clone();
        let current = self.wallpaper_snapshot.current.as_deref();
        let Some(path) = wallpaper_candidate(current, &candidates, direction) else {
            let label = if folder_label.is_empty() {
                "~/Pictures/Wallpapers".into()
            } else {
                folder_label
            };
            self.set_wallpaper_error(format!("No wallpapers in {label}"));
            return;
        };
        self.apply_wallpaper_path(&path);
    }

    pub(super) fn poll_workspaces(&mut self) {
        while let Some(update) = self.workspaces.try_next_update() {
            if !self.atomical_shm_live {
                self.apply_workspace_update(update);
            }
        }
        for outcome in self.workspaces.poll_view_results() {
            if let Err(err) = outcome.result {
                atomical::log_error!("Bwliss: workspace {} view failed: {err}", outcome.id);
            }
        }
    }

    pub(super) fn apply_workspace_update(&mut self, update: WorkspaceUpdate) {
        match update {
            WorkspaceUpdate::Snapshot(monitors) => {
                let selection = select_workspaces(&monitors);
                let log_key = format!(
                    "snapshot:{:?}:{}:{}:{}",
                    selection.monitor,
                    selection.total,
                    selection.bar.hidden,
                    selection.multi_output
                );
                if self.workspace_log.as_deref() != Some(log_key.as_str()) {
                    match selection.monitor.as_deref() {
                        None => atomical::log_prod!("Bwliss: Kit all-tags returned no workspace monitors"),
                        Some(monitor) if selection.total == 0 => {
                            atomical::log_prod!("Bwliss: workspaces on {monitor}: empty snapshot");
                        }
                        Some(monitor) => {
                            let shown = selection.bar.workspaces.len();
                            let hidden = selection.bar.hidden;
                            if selection.multi_output {
                                atomical::log_prod!(
                                    "Bwliss: workspaces on {monitor}: {shown} shown ({hidden} hidden); multi-monitor snapshot, single bar renders this monitor only (per-output bars not implemented)"
                                );
                            } else {
                                atomical::log_prod!(
                                    "Bwliss: workspaces on {monitor}: {shown} shown ({hidden} hidden)"
                                );
                            }
                        }
                    }
                    self.workspace_log = Some(log_key);
                }
                let visual_changed = !self.workspace_bar.visually_same(&selection.bar);
                self.workspace_bar = selection.bar;
                if visual_changed {
                    self.prune_workspace_pointer();
                    self.dirty_bar = true;
                }
            }
            WorkspaceUpdate::Unavailable(reason) => {
                let log_key = format!("unavailable:{reason}");
                if self.workspace_log.as_deref() != Some(log_key.as_str()) {
                    atomical::log_error!("Bwliss: workspaces unavailable: {reason}");
                    self.workspace_log = Some(log_key);
                }
                let empty = WorkspaceBar::default();
                let visual_changed = !self.workspace_bar.visually_same(&empty);
                self.workspace_bar = empty;
                if visual_changed {
                    self.prune_workspace_pointer();
                    self.dirty_bar = true;
                }
            }
        }
    }

    pub(super) fn prune_workspace_pointer(&mut self) {
        let hover_stale = matches!(
            self.bar.hover,
            Some(BarHit::Workspace(id))
                if !self.workspace_bar.workspaces.iter().any(|workspace| workspace.id == id)
        );
        if hover_stale {
            self.bar.hover = None;
        }
        let pressed_stale = matches!(
            self.bar.pressed,
            Some(BarHit::Workspace(id))
                if !self.workspace_bar.workspaces.iter().any(|workspace| workspace.id == id)
        );
        if pressed_stale {
            self.bar.pressed = None;
        }
    }
}
