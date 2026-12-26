// SPDX-License-Identifier: MPL-2.0
//! Main event-loop tick and command/page dispatch, plus spawned-process lifecycle.

use super::*;

impl App {
    pub(super) fn tick(&mut self) {
        let now = Instant::now();
        let dt = now
            .checked_duration_since(self.last_tick)
            .map_or(0.0, |elapsed| elapsed.as_secs_f32())
            .clamp(0.0, 0.1);
        self.last_tick = now;

        self.ensure_atomical_reader(now);
        self.poll_atomical_activity();
        self.poll_theme_and_preferences();
        // After polling so a freshly recorded corner target (or a
        // just-applied other look change) is reflected this same tick.
        self.tick_corner_scale(dt);
        self.poll_wallpaper();
        self.poll_status();
        self.poll_tray();
        self.poll_notifications();
        self.poll_ocr_result(dt);
        self.poll_polkit();
        self.poll_windows();
        self.poll_workspaces();
        self.poll_dock();
        self.tick_dock_preview(now);
        self.poll_launcher_apps();
        self.poll_launcher_extras();
        self.poll_net_prefetch();
        self.tick_emoji_picker(now, dt);
        if let Some(until) = self.launcher_power_armed_until {
            if now >= until {
                self.launcher_power_armed_until = None;
                self.launcher_state.set_armed_power(None);
                self.dirty_launcher = true;
            }
        }
        if let Some(until) = self
            .control_centre
            .as_ref()
            .and_then(|surface| surface.power_armed_until)
        {
            if now >= until {
                if let Some(surface) = self.control_centre.as_mut() {
                    surface.power_armed_until = None;
                    surface.state.armed_power_off = false;
                    surface.state.power_armed = None;
                }
                self.dirty_control_centre = true;
            }
        }
        self.tick_bar_auto_hide(now, dt);
        self.poll_keyboard_layout();
        self.tick_desktop_dnd();
        self.poll_widgets(dt);
        self.poll_dock_visualiser(dt);
        self.poll_screenshot_freeze();
        self.tick_shot_card();
        self.tick_launch_bounce();
        self.tick_recording();
        self.poll_pins();
        self.reap_launched_children();
        match self.ipc.drain() {
            Ok(commands) => {
                for command in commands {
                    self.handle_command(command);
                }
            }
            Err(err) => atomical::log_error!("Bwliss: IPC receive failed: {err}"),
        }

        if self.clock.last_fetch.poll() {
            self.refresh_clock();
        }

        let (
            settings_w,
            settings_h,
            settings_hover,
            settings_pressed,
            rail_target,
            settings_rail_scroll,
        ) = match self.settings.as_ref() {
            Some(settings) => (
                settings.logical_w as f32,
                settings.logical_h as f32,
                settings.hover.clone(),
                settings.pressed.clone(),
                settings_rail_target_t(
                    settings.logical_w as f32,
                    settings.sidebar_collapsed,
                    !settings.search_query.trim().is_empty(),
                ),
                settings.rail_scroll.map(|_| settings.rail_scroll_current),
            ),
            None => (
                SETTINGS_DEFAULT_W as f32,
                SETTINGS_DEFAULT_H as f32,
                None,
                None,
                1.0,
                None,
            ),
        };
        // Keep the rail responsive without stepping its labels and icons.
        let rail_duration = self.look.ms(300.0) / 1000.0;
        let page = self.page;
        let logo_color = self.prefs.logo_color;
        self.tick_control_centre_system(now);
        self.motion.sync_bar_with_look(
            &self.workspace_bar,
            self.bar.hover,
            self.bar.pressed,
            &self.look,
        );
        self.motion.sync_bar_media_play(
            self.bar.media_play_hover,
            self.bar.media_play_pressed,
            &self.look,
        );
        self.motion.sync_bar_media_skips(
            self.bar.media_prev_hover,
            self.bar.media_prev_pressed,
            self.bar.media_next_hover,
            self.bar.media_next_pressed,
            &self.look,
        );
        let critical_unread = self.has_critical_unread_notification();
        self.motion.bar.sync_notification_badge(
            self.notify_snapshot.unread_count,
            critical_unread,
            self.notify_snapshot.dnd,
            &self.look,
            self.motion.reduced,
        );
        while let Some(event) = self.eq_worker.poll() {
            match event {
                status::equalizer::EqEvent::Status(status) => self.eq_state.status = status,
                status::equalizer::EqEvent::LoadedState(state) => self.eq_state = state,
            }
            self.dirty_media_dialog |= self.media_dialog.is_some();
        }
        let bar_media = bar_media_from(&self.status);
        self.motion.sync_bar_media(bar_media.as_ref(), &self.look);
        let live_bar_media = self.look.bar.enabled
            && self.look.bar.show_media
            && matches!(
                self.look.bar.media_style.as_str(),
                "disc" | "progress" | "compact"
            )
            && bar_media
                .as_ref()
                .is_some_and(|m| m.status == status::PlaybackState::Playing)
            && self.bar.hide_progress < 0.999;
        if live_bar_media {
            let elapsed = now.saturating_duration_since(self.bar.media_frame_at);
            let interval = if self.motion.reduced { 250 } else { 34 };
            if elapsed >= Duration::from_millis(interval) {
                self.bar.media_frame_at = now;
                if !self.motion.reduced {
                    self.bar.media_rotation = (self.bar.media_rotation
                        + elapsed.as_secs_f32() * std::f32::consts::TAU / 24.0)
                        .rem_euclid(std::f32::consts::TAU);
                }
                self.dirty_bar = true;
            }
        } else {
            self.bar.media_frame_at = now;
        }

        let bar_status = bar_status_from(&self.status);
        self.motion
            .sync_bar_battery(bar_status.battery, bar_status.battery_percent, &self.look);
        self.motion.sync_settings(
            settings_w,
            settings_h,
            page,
            settings_hover.as_ref(),
            settings_pressed.as_ref(),
            logo_color,
            rail_target,
            rail_duration,
            settings_rail_scroll,
        );
        let editing_settings_input = self.settings_is_visible()
            && self
                .settings
                .as_ref()
                .is_some_and(|settings| settings.search_focus || settings.font_dropdown.is_some());
        if editing_settings_input && self.caret_blink.tick(unix_millis_now()) {
            self.dirty_settings = true;
        }
        let editing_launcher_input = self.launcher_is_visible()
            && self
                .launcher
                .as_ref()
                .is_some_and(|launcher| !launcher.closing);
        if editing_launcher_input && self.launcher_state.tick_query_blink(unix_millis_now()) {
            self.dirty_launcher = true;
        }
        if self.settings_is_visible() {
            if let Some(settings) = self.settings.as_mut() {
                if let Some((current, target)) = settings.font_scroll.as_mut() {
                    if (*current - *target).abs() > 0.001 {
                        let next = crate::render::paint::smooth_scroll_step(*current, *target, dt);
                        *current = if (*target - next).abs() < 0.015 {
                            *target
                        } else {
                            next
                        };
                        self.dirty_settings = true;
                    }
                }
                let limit = settings.scroll_limit;
                settings.scroll_target = settings.scroll_target.clamp(0.0, limit);
                let target = settings.scroll_target;
                if (settings.scroll - target).abs() > 0.05 {
                    let next =
                        crate::render::paint::smooth_scroll_step(settings.scroll, target, dt);
                    settings.scroll = if (next - target).abs() < 0.2 {
                        target
                    } else {
                        next
                    };
                    self.dirty_settings = true;
                }
                // Rail wheel scrolling eases toward its pixel target the
                // same way (Lucid `navFlick`); drags set both directly.
                if let Some(rail_target) = settings.rail_scroll {
                    if (settings.rail_scroll_current - rail_target).abs() > 0.05 {
                        let next = crate::render::paint::smooth_scroll_step(
                            settings.rail_scroll_current,
                            rail_target,
                            dt,
                        );
                        settings.rail_scroll_current = if (next - rail_target).abs() < 0.2 {
                            rail_target
                        } else {
                            next
                        };
                        self.dirty_settings = true;
                    } else {
                        settings.rail_scroll_current = rail_target;
                    }
                }
                // An armed action or page-reset button stands down after 10s.
                if settings
                    .armed_action
                    .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(10))
                {
                    settings.armed_action = None;
                    self.dirty_settings = true;
                }
                if settings
                    .armed_reset
                    .is_some_and(|at| at.elapsed() >= Duration::from_secs(8))
                {
                    settings.armed_reset = None;
                    self.dirty_settings = true;
                }
            }
            if let Some(pref_page) = crate::render::paint::pref_page_for(page) {
                let expanded = self
                    .settings
                    .as_ref()
                    .map(|s| s.expanded_sections.clone())
                    .unwrap_or_default();
                let open_section = self.settings.as_ref().and_then(|s| s.open_section);
                let fold_sections = self
                    .settings
                    .as_ref()
                    .is_some_and(|s| s.logical_h < 680);
                for (section_index, section) in pref_page.sections.iter().enumerate() {
                    let open = if fold_sections {
                        open_section == Some(section_index)
                    } else if section.collapsed {
                        expanded.contains(&section_index)
                    } else {
                        true
                    };
                    self.motion
                        .settings
                        .sync_section_fold(pref_page.slug, section_index, open);
                    for row in section.rows {
                        match row.control {
                            bwliss_shell::prefs_schema::PrefControl::Toggle { key } => {
                                if let Some(on) = bwliss_shell::prefs_schema::current_bool_with(
                                    &self.look,
                                    &self.prefs.extra,
                                    key,
                                ) {
                                    self.motion.settings.sync_toggle(key, on);
                                }
                            }
                            bwliss_shell::prefs_schema::PrefControl::Choice { key, options } => {
                                let cur = bwliss_shell::prefs_schema::current_choice_with(
                                    &self.look,
                                    &self.prefs.extra,
                                    key,
                                );
                                for choice in options {
                                    self.motion.settings.sync_choice(
                                        key,
                                        choice.value,
                                        cur.as_deref() == Some(choice.value),
                                    );
                                }
                            }
                            bwliss_shell::prefs_schema::PrefControl::Dropdown { .. }
                            | bwliss_shell::prefs_schema::PrefControl::FontChoice { .. } => {}
                            bwliss_shell::prefs_schema::PrefControl::Number { .. } => {}
                            bwliss_shell::prefs_schema::PrefControl::Action { .. } => {}
                            bwliss_shell::prefs_schema::PrefControl::Easing { .. } => {}
                        }
                    }
                }
            } else if page == SettingsPage::Notifications {
                for setting in crate::render::paint::NotificationSetting::ALL {
                    if setting.range().is_none() {
                        let on = setting.value(&self.notification_prefs) != 0;
                        self.motion.settings.sync_toggle(setting.key(), on);
                    }
                }
            }
            if page == SettingsPage::Compositor {
                let hypr = self
                    .settings
                    .as_ref()
                    .is_some_and(|s| s.hyprland_tab);
                self.motion
                    .settings
                    .sync_choice("compositorTab", "kitwm", !hypr);
                self.motion
                    .settings
                    .sync_choice("compositorTab", "hyprland", hypr);
            }
        }
        if let Some(model) = self.launcher_model() {
            self.motion.sync_launcher(&model, &self.look);
        }
        self.sync_dock_tooltip(now);
        self.sync_bar_tooltip(now);
        {
            let (enter_ms, exit_ms) = tooltip_timing(&self.look);
            if self
                .dock_surface
                .as_ref()
                .is_some_and(|dock| dock.tooltip.is_animating_at(now, enter_ms, exit_ms))
            {
                self.dirty_dock = true;
            }
            if self.bar.tooltip.is_animating_at(now, enter_ms, exit_ms) {
                self.dirty_bar = true;
            }
        }
        if let Some(model) = self.dock_model() {
            self.motion.sync_dock(&model, &self.look);
        }

        if self.motion.advance_bar(dt) {
            self.dirty_bar = true;
        }
        if self.motion.advance_settings(dt) && self.settings_is_visible() {
            self.dirty_settings = true;
        }
        let kb_animating = self.tick_keybinds_fold(dt);
        if kb_animating && self.settings_is_visible() {
            self.dirty_settings = true;
        }
        if let Some(settings) = self.settings.as_mut() {
            if settings.bar_widget_slides.is_animating() {
                settings.bar_widget_slides.advance(dt);
                if settings.bar_widget_slides.page() == 0
                    && (!settings.bar_widget_slides.is_animating()
                        || settings.bar_widget_slides.position() <= 0.002)
                {
                    settings.bar_widget_slides.snap_to(0);
                    settings.bar_widget = None;
                    settings.scroll = settings.bar_overview_scroll;
                    settings.scroll_target = settings.bar_overview_scroll;
                }
                self.dirty_settings = true;
            }
        }
        // While the rail, keybinds drawer, composer, or pane scroll move under
        // a stationary pointer, re-hit-test hover and sync cursor shape so a
        // scrolled-away input never leaves a stale `|` I-beam behind.
        let pane_scrolling = self.settings.as_ref().is_some_and(|settings| {
            (settings.scroll - settings.scroll_target).abs() > 0.25
        });
        if (kb_animating
            || pane_scrolling
            || self.motion.settings.rail_animating()
            || self.settings.as_ref().is_some_and(|settings| {
                settings
                    .rail_scroll
                    .is_some_and(|target| (settings.rail_scroll_current - target).abs() > 0.05)
            }))
            && self.settings_is_visible()
        {
            let pos = self
                .settings
                .as_ref()
                .filter(|settings| settings.pressed.is_none())
                .and_then(|settings| settings.pointer_pos);
            if let Some((x, y)) = pos {
                let hit = self.settings_hit_at(x, y);
                let mut changed = false;
                if let Some(settings) = self.settings.as_mut() {
                    if settings.hover != hit {
                        settings.hover = hit;
                        changed = true;
                        self.dirty_settings = true;
                    }
                }
                if changed {
                    self.sync_settings_cursor_shape();
                }
            }
        }
        if self.motion.advance_launcher(dt) && self.launcher.is_some() {
            self.dirty_launcher = true;
        }
        // While tab pills slide/expand under a stationary pointer, re-hit
        // hover at the animation's current geometry (Lucid's MouseAreas
        // track their moving items). A press in flight keeps its hit.
        if self.motion.launcher.tab_animating() && self.launcher_is_visible() {
            let pos = self
                .launcher
                .as_ref()
                .filter(|launcher| launcher.pressed.is_none())
                .and_then(|launcher| launcher.pointer_pos);
            if let Some((x, y)) = pos {
                if let Some(model) = self.launcher_model() {
                    let hit = Self::launcher_hover_target(self.launcher_hit_at(&model, x, y));
                    if let Some(launcher) = self.launcher.as_mut() {
                        if launcher.hover != hit {
                            launcher.hover = hit;
                            self.dirty_launcher = true;
                        }
                    }
                }
            }
        }
        if self.launcher_state.loading && self.launcher.is_some() {
            self.dirty_launcher = true;
        }
        if self
            .launcher
            .as_ref()
            .is_some_and(|launcher| launcher.closing)
            && self.motion.launcher_close_finished()
        {
            self.destroy_launcher_surface();
        }
        if self.motion.advance_dock(dt) && self.dock_surface.is_some() {
            self.dirty_dock = true;
        }
        let dynamic_obstructs = if self.look.dock.auto_hide && self.look.dock.dynamic_hide {
            let (screen_w, screen_h) = self
                .screen_logical_size()
                .map_or((1280.0, 800.0), |(w, h)| (w as f32, h as f32));
            let panel_h = self.look.dp(self.look.dock.icon_size + 20.0);
            let footprint_h = panel_h
                + if self.look.dock.style == "notch" {
                    0.0
                } else {
                    self.look.dp(self.look.dock.bottom_margin)
                };
            let est_w = (self.dock_items.len().max(1) as f32
                * self
                    .look
                    .dp(self.look.dock.icon_size + self.look.dock.spacing))
            .min(screen_w);
            self.dock_window_obstructs(
                (screen_w - est_w) * 0.5,
                est_w,
                screen_h - footprint_h,
                footprint_h,
            )
        } else {
            false
        };
        let launcher_open = self.launcher.is_some();
        let surface_edit_active = self.surface_edit_active();
        if let Some(dock) = self.dock_surface.as_mut() {
            if self.look.dock.dynamic_hide && self.look.dock.auto_hide {
                if dynamic_obstructs != dock.dynamic_wanted {
                    dock.dynamic_wanted = dynamic_obstructs;
                    dock.dynamic_wanted_at = Some(now);
                }
                if let Some(at) = dock.dynamic_wanted_at {
                    let delay = if dock.dynamic_wanted {
                        Duration::from_millis(350)
                    } else {
                        Duration::from_millis(500)
                    };
                    if now.saturating_duration_since(at) >= delay {
                        dock.dynamic_hidden = dock.dynamic_wanted;
                        dock.dynamic_wanted_at = None;
                    }
                }
            } else {
                dock.dynamic_wanted = false;
                dock.dynamic_wanted_at = None;
                dock.dynamic_hidden = true;
            }
            let hides =
                self.look.dock.auto_hide && (!self.look.dock.dynamic_hide || dock.dynamic_hidden);
            let pointer_hold = surface_edit_active
                || dock.revealed
                || dock.pointer.hover.is_some()
                || dock.pointer.pressed.is_some()
                || dock.leave_at.is_some_and(|at| {
                    now.saturating_duration_since(at) < Duration::from_millis(450)
                });
            let want_hidden = hides && !pointer_hold && !launcher_open;
            let target = if want_hidden { 1.0 } else { 0.0 };
            if (dock.hide_to - target).abs() > 0.001 {
                dock.hide_from = dock.hide_progress;
                dock.hide_to = target;
                dock.hide_elapsed = 0.0;
                // Snappy reveal (190ms emphasized decel), smooth retract (240ms emphasized accel).
                dock.hide_duration = if want_hidden { 0.24 } else { 0.19 };
            }
            if (dock.hide_progress - dock.hide_to).abs() > 0.001 {
                if self.motion.reduced || dock.hide_duration <= 0.0 {
                    dock.hide_progress = dock.hide_to;
                    dock.hide_elapsed = dock.hide_duration;
                } else {
                    dock.hide_elapsed = (dock.hide_elapsed + dt.max(0.0)).min(dock.hide_duration);
                    let t = (dock.hide_elapsed / dock.hide_duration).clamp(0.0, 1.0);
                    let eased = if dock.hide_to > dock.hide_from {
                        crate::render::paint::cubic_bezier_ease(t, 0.3, 0.0, 0.8, 0.15)
                    } else {
                        crate::render::paint::cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0)
                    };
                    dock.hide_progress = dock.hide_from + (dock.hide_to - dock.hide_from) * eased;
                    if t >= 1.0 {
                        dock.hide_progress = dock.hide_to;
                    }
                }
                self.dirty_dock = true;
            }
            if !dock.enabled_spring.is_settled() {
                if self.motion.reduced {
                    dock.enabled_spring.snap();
                } else {
                    dock.enabled_spring.step(dt);
                }
                self.dirty_dock = true;
                if surface_edit_active {
                    self.mark_widgets_dirty();
                }
            }
        }
        if !self.look.dock.enabled
            && self
                .dock_surface
                .as_ref()
                .is_some_and(|dock| dock.enabled_spring.value <= 0.005)
        {
            if let Some(mut dock) = self.dock_surface.take() {
                drop(dock.target.take());
                drop(dock.layer);
                self.dirty_dock = false;
                atomical::log_prod!("Bwliss: dock hidden (dockEnabled is off)");
            }
        }
        if self.motion.advance_theme(dt) {
            self.dirty_bar = true;
            if self.settings_is_visible() {
                self.dirty_settings = true;
            }
            if self.launcher.is_some() {
                self.dirty_launcher = true;
            }
            if self.dock_surface.is_some() {
                self.dirty_dock = true;
            }
            self.invalidate_notify_ui();
            self.invalidate_tray_ui();
            self.mark_widgets_dirty();
            if self.media_dialog.is_some() {
                self.dirty_media_dialog = true;
            }
            if self.control_centre.is_some() {
                self.dirty_control_centre = true;
            }
            if self.clock_dialog.is_some() {
                self.dirty_clock_dialog = true;
            }
            if self.osd.is_some() {
                self.dirty_osd = true;
            }
        }
        let meter_active = self.look.bar.audio_meters
            && self.control_centre.as_ref().is_some_and(|surface| {
                surface.closing_at.is_none() && surface.state.view == ControlCentreView::Audio
            });
        let visualizer = status::shared_visualizer();
        visualizer.set_consumer_active(status::VISUALIZER_CONSUMER_AUDIO_CONTROLS, meter_active);
        if let Some(surface) = self.control_centre.as_mut() {
            let meter =
                meter_active.then(|| (visualizer.snapshot().max_level() * 100.0).round() as u8);
            if surface.state.output_meter != meter {
                surface.state.output_meter = meter;
                self.dirty_control_centre = true;
            }
        }
        if self.control_centre.is_some() {
            self.poll_control_centre_queries(now);
            self.tick_control_centre_network(now);
            self.sync_control_centre_model(now);
            let look = self.look.clone();
            let reduced = self.motion.reduced;
            let mut dirty = false;
            if let Some(surface) = self.control_centre.as_mut() {
                if surface.state.view == ControlCentreView::Studio
                    && surface.state.studio_tab == crate::control_centre::StudioTab::Tiles
                {
                    let layout = control_centre_layout(&surface.state, &look);
                    let max_scroll = layout
                        .subview
                        .studio
                        .as_ref()
                        .and_then(|s| s.context.as_ref())
                        .map_or(0.0, |c| c.tile_max_scroll);
                    surface.state.studio_tile_scroll_target = surface
                        .state
                        .studio_tile_scroll_target
                        .clamp(0.0, max_scroll);
                    let diff =
                        surface.state.studio_tile_scroll_target - surface.state.studio_tile_scroll_px;
                    if diff.abs() > 0.25 {
                        if reduced {
                            surface.state.studio_tile_scroll_px =
                                surface.state.studio_tile_scroll_target;
                        } else {
                            let k = 1.0 - (-18.0 * dt.clamp(0.0, 0.05)).exp();
                            surface.state.studio_tile_scroll_px += diff * k;
                            dirty = true;
                        }
                    } else {
                        surface.state.studio_tile_scroll_px =
                            surface.state.studio_tile_scroll_target;
                    }
                }
                let model = &surface.state;
                let anim = surface.anim.get_or_insert_with(|| ControlCentreAnim::snap(model));
                dirty |= anim.advance(model, dt, &look, reduced);
            }
            if dirty {
                self.dirty_control_centre = true;
            }
        }
        let now_ms = unix_millis_now();
        if self.session_menu.is_some() {
            self.tick_session_menu(now_ms);
        }
        if self.overview_overlay.is_some() {
            self.tick_overview(now_ms);
        }
        self.tick_overview_prefetch(now);
        if self.switcher_overlay.is_some() {
            self.tick_switcher(now_ms);
        }
        if self.lockscreen.is_some() {
            self.tick_lockscreen(now_ms);
        }
        self.tick_idle(now);
        self.tick_tray_animations(dt);
        self.tick_notify_animations(dt);
        self.tick_clock_dialog(dt);
        self.poll_osd_locks(now);
        self.tick_osd(now, dt);
        // Present the OSD before the heavier surface renders below:
        // during a drag the thumb must not wait behind bar/widget
        // renders queued in the same tick. The end-of-tick render_osd
        // remains as the retry for Deferred acquires and for OSDs
        // shown or advanced after this point.
        if self.dirty_osd {
            self.render_osd();
        }
        self.tick_screenshot_icon_fills(dt);

        // Settled-track snapshot for track-change transitions (outgoing
        // state), captured before the dialog borrow below.
        let incoming_snapshot = if self.media_dialog.is_some() {
            self.track_snapshot_now(now)
        } else {
            None
        };

        if let Some(dialog) = self.media_dialog.as_mut() {
            if let Some(snapshot) = dialog
                .controls_worker
                .as_ref()
                .and_then(|worker| worker.try_recv())
            {
                let vol_scrubbing = dialog.vol_scrub.is_some();
                let mut next_controls = snapshot.controls;
                if vol_scrubbing {
                    if let Some(vol) = dialog.vol_scrub {
                        next_controls.volume = Some(vol);
                    }
                } else if let Some(vol) = next_controls.volume {
                    if vol > 0.01 {
                        dialog.unmute_volume = vol;
                    }
                }
                if dialog.controls != next_controls || dialog.controls_instance != snapshot.instance
                {
                    dialog.controls = next_controls;
                    dialog.controls_instance = snapshot.instance;
                    self.dirty_media_dialog = true;
                }
                if !snapshot.players.is_empty() && dialog.players != snapshot.players {
                    dialog.players = snapshot.players;
                    self.dirty_media_dialog = true;
                }
            }
            let playing = self
                .status
                .media
                .as_ref()
                .is_some_and(|media| media.status == status::PlaybackState::Playing);
            let seek_hot = dialog.controls.can_seek_now()
                && (dialog.hover == Some(MediaDialogAction::Seek)
                    || dialog.pressed == Some(MediaDialogAction::Seek));
            let play_able = dialog.controls.can_toggle_playing();
            let play_hover = play_able && dialog.hover == Some(MediaDialogAction::PlayPause);
            let play_pressed = play_able && dialog.pressed == Some(MediaDialogAction::PlayPause);
            dialog.anim.sync(
                playing,
                seek_hot,
                play_hover,
                play_pressed,
                &self.look,
                self.motion.reduced,
            );
            let track_key = self
                .status
                .media
                .as_ref()
                .map(|m| {
                    format!(
                        "{}\u{1f}{}\u{1f}{}\u{1f}{}",
                        m.player,
                        m.title,
                        m.artist,
                        m.art_url.as_deref().unwrap_or("")
                    )
                })
                .unwrap_or_default();
            if track_key != dialog.last_track_key {
                dialog.last_track_key = track_key;
                dialog.marquee_start = now;
                dialog.last_position_ms = None;
                dialog.seek_glide = false;
                // Animate out of the settled outgoing track (cover, text,
                // palette, progress) into the new song/player.
                if let Some(outgoing) = dialog.track_snapshot.take() {
                    dialog
                        .anim
                        .begin_track_transition(outgoing, &self.look, self.motion.reduced);
                    dialog.anim.seek_progress_ready = false;
                    self.dirty_media_dialog = true;
                }
            }
            let target_progress = self.status.media.as_ref().and_then(|item| {
                let len = item.length_ms.filter(|l| *l > 0)?;
                let pos = if let Some(t) = dialog.scrub {
                    (t as f64 * len as f64).round() as u64
                } else if item.status == status::PlaybackState::Playing {
                    if item.position_ms.is_some() {
                        let elapsed = now
                            .checked_duration_since(dialog.position_base_at)
                            .map_or(0, |d| d.as_millis() as u64);
                        dialog.position_base_ms.saturating_add(elapsed).min(len)
                    } else {
                        return None;
                    }
                } else if dialog.seek_guard_until.is_some_and(|until| now < until) {
                    dialog.position_base_ms.min(len)
                } else {
                    item.position_ms.unwrap_or(0).min(len)
                };
                let prev = dialog.last_position_ms;
                let jumped_back = prev.is_some_and(|p| pos + 350 < p);
                let glide = dialog.seek_glide
                    || (dialog.scrub.is_none()
                        && (jumped_back || prev.is_some_and(|p| p.abs_diff(pos) >= 1200)));
                dialog.last_position_ms = Some(pos);
                dialog.seek_glide = false;
                Some((pos as f32 / len as f32, glide))
            });
            dialog.anim.sync_controls(
                &dialog.controls,
                dialog.hover,
                dialog.pressed,
                dialog.hover_extra,
                dialog.pressed_extra,
                dialog.scrub.is_some(),
                target_progress,
                &self.look,
                self.motion.reduced,
            );
            if dialog.anim.advance(dt) {
                self.dirty_media_dialog = true;
            }
            // Once settled (no transition running), the current track
            // becomes the next transition's outgoing snapshot.
            if !dialog.anim.track_transition_active() {
                dialog.track_snapshot = incoming_snapshot.clone();
            }
            dialog.page_slides.reduced_motion = self.motion.reduced;
            dialog.page_slides.duration = (self.look.bar_ms(320.0) / 1000.0).max(0.05);
            if dialog.page_slides.advance(dt) {
                self.dirty_media_dialog = true;
            }
        }
        if self.media_dialog.is_some()
            && now.duration_since(self.media_dialog_progress_at)
                >= Duration::from_millis(if self.motion.reduced { 500 } else { 16 })
        {
            self.media_dialog_progress_at = now;
            let playing = self
                .status
                .media
                .as_ref()
                .is_some_and(|media| media.status == status::PlaybackState::Playing);
            if let Some(dialog) = self.media_dialog.as_mut() {
                let elapsed = now
                    .saturating_duration_since(dialog.record_tick)
                    .as_secs_f32();
                dialog.record_tick = now;
                if playing && !self.motion.reduced {
                    dialog.record_angle = (dialog.record_angle
                        + elapsed * std::f32::consts::TAU / 24.0)
                        .rem_euclid(std::f32::consts::TAU);
                }
            }
            let visualizer = status::shared_visualizer();
            visualizer.set_consumer_active(
                status::VISUALIZER_CONSUMER_MEDIA,
                playing && self.look.bar.audio_meters,
            );
            let animating = self
                .media_dialog
                .as_ref()
                .is_some_and(|dialog| dialog.anim.is_animating() || dialog.anim.wave_amp > 0.05);
            let live_progress = self
                .status
                .media
                .as_ref()
                .is_some_and(|media| media.status == status::PlaybackState::Playing)
                || animating
                || self.media_dialog.as_ref().is_some_and(|dialog| {
                    dialog.volume_percent.is_some_and(|(_, at)| {
                        now.saturating_duration_since(at) < Duration::from_millis(1100)
                    }) || dialog.seek_preview_ms.is_some_and(|(_, at)| {
                        now.saturating_duration_since(at) < Duration::from_millis(1100)
                    })
                })
                || (visualizer.is_active() && playing);
            if live_progress {
                self.dirty_media_dialog = true;
            }
        }

        if self.loading.is_some() {
            let onboarding_active = self
                .loading
                .as_ref()
                .is_some_and(|overlay| overlay.onboarding.is_some());
            if self.bar_presented_once && !onboarding_active {
                let now_ms = unix_millis_now();
                // Dismiss only once the startup prefetch is fully
                // drained (app discovery, wallpaper candidates +
                // thumbnails, clipboard history/thumbs, Wi-Fi +
                // Bluetooth lists), so first-open surfaces never pay
                // lazy-load costs. The 8s cap is a safety valve so a
                // wedged worker (hung nmcli/cliphist/external thumb
                // tool) cannot trap the loading screen forever.
                let prefetch_done = self.launcher_apps.is_none()
                    && self.launcher_wallpapers_rx.is_none()
                    && self.launcher_clipboard_rx.is_none()
                    && self.net_prefetch_rx.is_none()
                    && !self.renderer.is_text_warming_up()
                    && !self
                        .wallpaper_thumb_worker
                        .load(std::sync::atomic::Ordering::SeqCst);
                let capped = self.loading.as_ref().and_then(|overlay| {
                    overlay
                        .state
                        .started_ms
                        .filter(|started| now_ms.saturating_sub(*started) >= 8_000)
                });
                if prefetch_done || capped.is_some() {
                    if capped.is_some() && !prefetch_done {
                        atomical::log_error!("Bwliss: loading dismissing at prefetch cap (8s)");
                    }
                    if let Some(overlay) = self.loading.as_mut() {
                        overlay.state.mark_ready(now_ms);
                    }
                }
            }
            self.dirty_loading = true;
        }
        if self.dirty_loading {
            self.render_loading();
        }
        if self.dirty_bar {
            self.render_bar();
        }
        if self.dirty_settings {
            self.render_settings();
        }
        if self.dirty_launcher {
            self.render_launcher();
        }
        if self.dirty_emoji {
            self.render_emoji_picker();
        }
        if self.dirty_dock {
            self.render_dock();
        }
        if self.dirty_dock_visualiser {
            self.render_dock_visualiser();
        }
        if self.dirty_dock_menu {
            self.render_dock_menu();
        }
        if self.dirty_dock_preview {
            self.render_dock_preview();
        }
        if self.dirty_widgets {
            self.render_widgets();
        }
        if self.dirty_notifications {
            self.render_notifications();
        }
        if self.dirty_tray {
            self.render_tray_overlay();
        }
        if self.dirty_media_dialog {
            self.render_media_dialog();
        }
        if self.dirty_control_centre {
            self.render_control_centre();
        }
        if self.dirty_session {
            self.render_session_menu();
        }
        if self.dirty_overview {
            self.render_overview();
        }
        if self.dirty_switcher {
            self.render_switcher();
        }
        if self.dirty_lockscreen {
            self.render_lockscreen();
        }
        if self.dirty_clock_dialog {
            self.render_clock_dialog();
        }
        if self.dirty_osd {
            self.render_osd();
        }
        if self.dirty_screenshot {
            self.render_screenshot();
        }
        if self.dirty_shot_card {
            self.render_shot_card();
        }
        if self.dirty_launch_bounce {
            self.render_launch_bounce();
        }
        if self.dirty_polkit {
            self.render_polkit();
        }
    }

    pub(super) fn change_page(&mut self, next: SettingsPage) {
        if next == self.page {
            return;
        }
        let previous = self.page;
        let visible_in_rail = self
            .settings_model_for(None, None, String::new())
            .is_some_and(|model| {
                crate::render::paint::settings_layout_for(&model, model.height, previous)
                    .nav
                    .iter()
                    .any(|(page, ..)| *page == next)
            });
        self.page = next;
        self.motion.change_settings_page(previous, next);
        if let Some(settings) = self.settings.as_mut() {
            settings.hover = None;
            settings.pressed = None;
            settings.scroll = 0.0;
            settings.scroll_target = 0.0;
            settings.scroll_limit = 0.0;
            settings.font_dropdown = None;
            settings.font_scroll = None;
            settings.font_thumb_grab = None;
            settings.open_section = Some(0);
            settings.expanded_sections.clear();
            settings.bar_widget = None;
            settings.bar_widget_slides.snap_to(0);
            settings.bar_overview_scroll = 0.0;
            settings.armed_reset = None;
            settings.colour = None;
            settings.font_focus_key = None;
            settings.focused_control = None;
            settings.armed_action = None;
            if crate::render::paint::page_shows_status_strip(next) {
                settings.status_cards =
                    bwliss_shell::prefs_schema::system::info_cards(next.slug());
                settings.status_cards_page = Some(next);
            } else {
                settings.status_cards.clear();
                settings.status_cards_page = Some(next);
            }
            if !visible_in_rail {
                settings.rail_scroll = None;
            }
        }
        self.dirty_settings = true;
    }

    pub(super) fn handle_command(&mut self, command: Command) {
        if self.loading.is_some() && !matches!(command, Command::Lock | Command::Unlock) {
            atomical::log_prod!("Bwliss: ignored command while loading/onboarding active");
            return;
        }
        match command {
            Command::SettingsToggle => {
                if self.settings_is_visible() {
                    self.close_settings();
                } else {
                    self.open_settings(None);
                }
            }
            Command::SettingsOpen => self.open_settings(None),
            Command::SettingsClose => self.close_settings(),
            Command::SettingsShow(page) => self.open_settings(Some(&page)),
            Command::LauncherToggle => {
                if self
                    .launcher
                    .as_ref()
                    .is_some_and(|launcher| launcher.closing)
                {
                    self.open_launcher();
                } else if self.launcher.is_some() {
                    self.close_launcher();
                } else {
                    self.open_launcher();
                }
            }
            Command::LauncherOpen => self.open_launcher(),
            Command::LauncherClose => self.close_launcher(),
            Command::LauncherClipboard => {
                self.open_launcher();
                self.launcher_state.set_query(">clip".to_owned());
                self.sync_launcher_mode_data();
                self.dirty_launcher = true;
            }
            Command::EmojiToggle => self.toggle_emoji_picker(),
            Command::EmojiOpen => self.open_emoji_picker(),
            Command::EmojiOpenTab(tab) => {
                let target = match tab.as_str() {
                    "emoji" => Some(bwliss_shell::emoji::EmojiTab::Emoji),
                    "kaomoji" => Some(bwliss_shell::emoji::EmojiTab::Kaomoji),
                    "gifs" => Some(bwliss_shell::emoji::EmojiTab::Gifs),
                    _ => None,
                };
                self.open_emoji_picker_on(target);
            }
            Command::EmojiClose => self.close_emoji_picker(),
            Command::WallpaperNext => self.cycle_wallpaper(1),
            Command::WallpaperPrev => self.cycle_wallpaper(-1),
            Command::Screenshot => self.open_screenshot(),
            Command::ScreenshotText => {
                self.pending_screenshot_mode = Some(screenshot::OverlayMode::Text);
                self.open_screenshot();
            }
            Command::ScreenshotColor => {
                self.pending_screenshot_mode = Some(screenshot::OverlayMode::Colour);
                self.open_screenshot();
            }
            Command::ScreenshotRecord => {
                self.pending_screenshot_mode = Some(screenshot::OverlayMode::Record);
                self.open_screenshot();
            }
            Command::ClockClose => self.close_clock_dialog(),
            Command::ClockToggle => self.toggle_clock_dialog(),
            Command::ClockOpen(tab) => {
                let clock_tab = match tab.as_str() {
                    "calendar" => ClockTab::Calendar,
                    "timer" => ClockTab::Timer,
                    "stopwatch" => ClockTab::Stopwatch,
                    "world" => ClockTab::World,
                    _ => ClockTab::Today,
                };
                self.clock_state.set_tab(clock_tab, self.motion.reduced);
                self.open_clock_dialog();
            }
            Command::NotificationsToggle => self.toggle_notifications_center(),
            Command::NotificationsOpen => self.open_notifications_center(),
            Command::NotificationsClose => {
                // Like Lucid's `notifs close`: only the shade closes;
                // visible popups are left alone.
                if self.notifications_open {
                    self.close_notifications_center();
                }
            }
            Command::FilesOpen => {
                if let Err(err) = self.open_files() {
                    atomical::log_prod!("Bwliss: Files: {err}");
                }
            }
            Command::FilesClose => {
                let _ = bwliss_shell::ipc::send_files(&Command::FilesClose);
            }
            Command::OverviewToggle => self.toggle_overview(),
            Command::OverviewClose => self.close_overview(),
            Command::SessionToggle => self.toggle_session_menu(),
            Command::SessionOpen => self.open_session_menu(),
            Command::SessionClose => self.close_session_menu(),
            Command::SwitcherNext => self.step_switcher(1),
            Command::SwitcherPrev => self.step_switcher(-1),
            Command::Lock => self.lock_session(),
            Command::Unlock => {
                if let Some(screen) = self.lockscreen.as_mut() {
                    screen.state.request_unlock(unix_millis_now());
                    screen.pressed = None;
                    self.dirty_lockscreen = true;
                }
            }
        }
    }

    pub(super) fn step_page(&mut self, direction: i32) {
        // Cycle only the pages the rail lists (hidden Users/Search are
        // reached from the account card / search field, not stepped to).
        let pages = &crate::render::paint::NAV_PAGES;
        let index = pages
            .iter()
            .position(|(page, _, _)| *page == self.page)
            .unwrap_or(0) as i32;
        let next = pages[(index + direction).rem_euclid(pages.len() as i32) as usize].0;
        self.change_page(next);
    }

    /// Drains the status worker without blocking. Only displayed status or
    /// media changes dirty the bar, and transitions are logged when the
    /// coarse availability/media summary changes (not on volume/percentage
    /// steps).
    pub(super) fn poll_status(&mut self) {
        let now = Instant::now();
        if now.saturating_duration_since(self.brightness_checked) >= BRIGHTNESS_POLL_INTERVAL {
            self.brightness_checked = now;
            self.brightness = status::read_brightness(Path::new(status::BACKLIGHT_ROOT));
        }
        let mut osd_trigger = None;
        let mut updated = false;
        while let Some(snapshot) = self.status_service.try_next_snapshot() {
            updated = true;
            let key = status_log_key(&snapshot);
            if self.status_log.as_deref() != Some(key.as_str()) {
                if self.status_log.is_none() {
                    atomical::log_prod!("Bwliss: status: {key}");
                } else {
                    atomical::log_prod!("Bwliss: status changed: {key}");
                }
                self.status_log = Some(key);
            }
            let previous_status = bar_status_from(&self.status);
            let previous_media = bar_media_from(&self.status);
            let timing = |s: &SystemStatus| s.media.as_ref().map(|m| (m.position_ms, m.length_ms));
            let media_timing_changed = timing(&self.status) != timing(&snapshot);

            self.status = snapshot;
            if let Some(model) = self
                .osd_tracker
                .observe_status(self.status.audio.as_ref(), self.status.mic.as_ref())
            {
                osd_trigger = Some(model);
            }
            let next_status = bar_status_from(&self.status);
            let next_media = bar_media_from(&self.status);
            let track_changed = media_display_changed(previous_media.as_ref(), next_media.as_ref());
            if track_changed || media_timing_changed {
                self.bar.media_position_at = now;
            }
            if previous_status != next_status || track_changed || media_timing_changed {
                self.dirty_bar = true;
            }
            if next_media.is_none()
                && (self.bar.hover == Some(BarHit::Media)
                    || self.bar.pressed == Some(BarHit::Media))
            {
                if self.bar.hover == Some(BarHit::Media) {
                    self.bar.hover = None;
                }
                if self.bar.pressed == Some(BarHit::Media) {
                    self.bar.pressed = None;
                }
                self.bar.media_play_hover = false;
                self.bar.media_play_pressed = false;
                self.bar.media_prev_hover = false;
                self.bar.media_prev_pressed = false;
                self.bar.media_next_hover = false;
                self.bar.media_next_pressed = false;
                self.dirty_bar = true;
            }
            if self.control_centre.is_some() {
                self.dirty_control_centre = true;
            }
        }
        if let Some(model) = self.osd_tracker.observe_brightness(self.brightness) {
            if osd_trigger.is_none() {
                osd_trigger = Some(model);
            }
        }
        // Bluetooth/Wi-Fi event OSDs (Lucid ToastEvents-style settling).
        // Evaluate the tracker every tick: settled announcements must mature
        // on their own, without waiting for another status snapshot to
        // happen along (the worker only sends changed snapshots).
        self.osd_tracker.toast_bluetooth = self
            .prefs
            .extra
            .get("toastOnBluetooth")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        self.osd_tracker.toast_wifi = self
            .prefs
            .extra
            .get("toastOnWifi")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let now_ms = unix_millis_now();
        let mut events = self
            .osd_tracker
            .observe_bluetooth(self.status.bluetooth.as_ref(), now_ms);
        events.extend(self.osd_tracker.observe_wifi(
            self.status.network.as_ref(),
            self.status.wifi_enabled,
            now_ms,
        ));
        if events.is_empty() {
            if let Some(model) = osd_trigger {
                self.show_osd(model);
            }
        } else {
            // Connection events outrank audio/brightness triggers from the
            // same snapshot. Connecting Bluetooth headphones also switches
            // PipeWire's default sink, which can flip the volume readout;
            // the connection OSD must win instead of being overridden by
            // that incidental volume change.
            for model in events {
                self.show_osd(model);
            }
        }
        let media_active = self.status.media.is_some();
        let art_url = self
            .status
            .media
            .as_ref()
            .and_then(|media| media.art_url.clone());
        let track_key = self.status.media.as_ref().map(|media| {
            format!(
                "{}\u{1f}{}\u{1f}{}",
                media.player, media.title, media.artist
            )
        });
        if art_url != self.media_art_seen_url || track_key != self.media_art_seen_track {
            self.media_art_seen_url = art_url.clone();
            self.media_art_seen_track = track_key;
            self.media_art_hold_until = Instant::now() + Duration::from_secs(10);
        }
        let resolved_art = art_url
            .as_deref()
            .and_then(|url| self.media_art.resolve(url));
        let next_art = match resolved_art {
            Some(art) => Some(art),
            None if media_active
                && self.media_art_asset.is_some()
                && Instant::now() < self.media_art_hold_until =>
            {
                self.media_art_asset.clone()
            }
            other => other,
        };
        let art_changed = match (&self.media_art_asset, &next_art) {
            (None, None) => false,
            (Some(old), Some(new)) => !Arc::ptr_eq(old, new) && old.key != new.key,
            _ => true,
        };
        let next_accent = next_art
            .as_ref()
            .and_then(|asset| bwliss_shell::media_art::accent_from_asset(asset));
        let accent_changed = self.media_accent_rgb != next_accent;
        if art_changed || accent_changed {
            self.media_art_asset = next_art;
            self.media_accent_rgb = next_accent;
            self.dirty_bar = true;
            self.dirty_widgets = true;
            if self.media_dialog.is_some() {
                self.dirty_media_dialog = true;
            }
            if self.control_centre.is_some() {
                self.dirty_control_centre = true;
            }
            if accent_changed {
                self.sync_widget_status();
            }
        }
        if updated {
            self.sync_media_dialog_status();
            self.sync_control_centre_overrides();
            self.sync_widget_status();
        }
    }

    pub(super) fn spawn_application(argv: &[String], terminal: bool) -> Result<Child, String> {
        let Some(program) = argv.first() else {
            return Err("application has no executable command".to_owned());
        };
        let final_argv: Vec<String> = if terminal {
            let env_terminal = std::env::var("TERMINAL").ok();
            let terminal_program = env_terminal
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    "terminal applications need TERMINAL to name a terminal emulator".to_owned()
                })?;
            let mut terminal_words = terminal_program.split_whitespace();
            let terminal_program = terminal_words.next().ok_or_else(|| {
                "terminal applications need TERMINAL to name a terminal emulator".to_owned()
            })?;
            let mut words = vec![terminal_program.to_owned()];
            words.extend(terminal_words.map(str::to_owned));
            words.push("-e".to_owned());
            words.extend(argv.iter().cloned());
            words
        } else {
            argv.to_vec()
        };
        // Detach launched applications into a transient user scope/service so
        // restarting bwliss-shell (or stopping it under KillMode=process) never
        // takes the user's browsers/editors/terminals down with it.
        if Self::user_systemd_manager_available() {
            static APP_LAUNCH_SERIAL: AtomicU64 = AtomicU64::new(0);
            let serial = APP_LAUNCH_SERIAL.fetch_add(1, Ordering::Relaxed);
            let unit = format!("bwliss-app-{}-{serial}", std::process::id());
            let mut cmd = ProcessCommand::new("systemd-run");
            cmd.arg("--user")
                .arg("--quiet")
                .arg("--collect")
                .arg("--no-block")
                .arg("--same-dir")
                .arg(format!("--unit={unit}"))
                .arg("--description=Bwliss launched application")
                .arg("-p")
                .arg("ExitType=cgroup");
            for key in [
                "WAYLAND_DISPLAY",
                "XDG_RUNTIME_DIR",
                "XDG_CONFIG_HOME",
                "XDG_DATA_HOME",
                "XDG_CACHE_HOME",
                "XDG_STATE_HOME",
                "XDG_CURRENT_DESKTOP",
                "XDG_SESSION_TYPE",
                "XDG_SESSION_DESKTOP",
                "DBUS_SESSION_BUS_ADDRESS",
                "KIT_INSTANCE_SIGNATURE",
                "HOME",
                "USER",
                "LOGNAME",
                "PATH",
                "LANG",
                "LC_ALL",
                "TERM",
                "DISPLAY",
                "QT_QPA_PLATFORM",
                "GDK_BACKEND",
                "ELECTRON_OZONE_PLATFORM_HINT",
            ] {
                if let Ok(value) = std::env::var(key) {
                    cmd.arg("--setenv").arg(format!("{key}={value}"));
                }
            }
            cmd.arg("--");
            cmd.args(&final_argv);
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            match cmd.spawn() {
                Ok(child) => return Ok(child),
                Err(_) => {
                    // Fall through to a direct spawn when systemd-run cannot
                    // be started at all.
                }
            }
        }
        let mut command = ProcessCommand::new(&final_argv[0]);
        command.args(&final_argv[1..]);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("could not launch {program}: {err}"))
    }

    pub(super) fn user_systemd_manager_available() -> bool {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                // /run/user/<uid> fallback using /proc/self/status Uid.
                let status = fs::read_to_string("/proc/self/status").ok()?;
                let uid = status
                    .lines()
                    .find_map(|line| line.strip_prefix("Uid:"))?
                    .split_whitespace()
                    .next()?
                    .to_owned();
                Some(PathBuf::from(format!("/run/user/{uid}")))
            });
        runtime
            .map(|dir| dir.join("systemd/private").exists())
            .unwrap_or(false)
    }

    pub(super) fn reap_launched_children(&mut self) {
        self.launched_children
            .retain_mut(|child| match child.try_wait() {
                Ok(None) => true,
                Ok(Some(status)) => {
                    if !status.success() {
                        atomical::log_error!("Bwliss: launched application exited with {status}");
                    }
                    false
                }
                Err(err) => {
                    atomical::log_error!("Bwliss: could not check launched application status: {err}");
                    false
                }
            });
    }
}
