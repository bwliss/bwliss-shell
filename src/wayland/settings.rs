// SPDX-License-Identifier: MPL-2.0
//! Configure System window: model, font dropdown, preference.

use super::*;

type PaletteJob = Box<dyn FnOnce() + Send>;

fn queue_palette_job(job: PaletteJob) {
    use std::sync::{mpsc, OnceLock};
    static WORKER: OnceLock<mpsc::Sender<PaletteJob>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<PaletteJob>();
        let _ = atomical::spawn_named("bwliss-palette".to_owned(), move || {
                while let Ok(mut job) = rx.recv() {
                    while let Ok(newer) = rx.try_recv() {
                        job = newer;
                    }
                    job();
                }
            });
        tx
    });
    if worker.send(job).is_err() {
        atomical::log_error!("Bwliss: palette worker is unavailable");
    }
}

fn apply_wallpaper_palette(
    cache: &std::path::Path,
    lucid: &std::path::Path,
    requested_mode: &str,
    scheme: &str,
    contrast: f64,
    source_image: &str,
    source_index: i64,
) -> Result<(), Box<dyn std::error::Error>> {
    let wallpaper = fs::read_to_string(cache.join("current_wallpaper"))?;
    let wallpaper = wallpaper.trim_end();
    if !std::path::Path::new(wallpaper).is_file() {
        return Err("current wallpaper is missing".into());
    }
    let mode = if requested_mode == "auto" {
        ProcessCommand::new(lucid.join("wallpaper-mode.sh"))
            .arg(wallpaper)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .filter(|mode| matches!(mode.as_str(), "light" | "dark"))
            .unwrap_or_else(|| {
                let previous = fs::read_to_string(cache.join("current_mode")).unwrap_or_default();
                if previous.trim() == "light" {
                    "light".to_owned()
                } else {
                    "dark".to_owned()
                }
            })
    } else {
        requested_mode.to_owned()
    };
    let index = if source_image == wallpaper {
        source_index.clamp(0, 3)
    } else {
        0
    };
    let generate = |index: i64| {
        ProcessCommand::new("matugen")
            .args(["image", wallpaper, "-m", &mode, "-t", scheme, "--contrast"])
            .arg(contrast.to_string())
            .arg("--source-color-index")
            .arg(index.to_string())
            .args(["--dry-run", "--json", "hex", "-q"])
            .stdin(Stdio::null())
            .output()
    };
    let mut result = generate(index)?;
    if !result.status.success() && index != 0 {
        result = generate(0)?;
    }
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr)
            .trim()
            .to_owned()
            .into());
    }
    let mut data: serde_json::Value = serde_json::from_slice(&result.stdout)?;
    data.as_object_mut()
        .ok_or("Matugen output was not an object")?
        .insert("image".to_owned(), wallpaper.into());
    let file = tempfile::NamedTempFile::new_in(cache)?;
    serde_json::to_writer(file.as_file(), &data)?;
    fs::write(cache.join("current_mode"), &mode)?;
    let status = ProcessCommand::new(lucid.join("render-templates.sh"))
        .arg(file.path())
        .args([&mode, "matugen"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;

    if !status.success() {
        return Err(format!("template rendering returned {status}").into());
    }

    let _ = ProcessCommand::new(lucid.join("sync-starship.sh"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

fn hex_to_hue_sat(hex: &str) -> Option<(f64, f64)> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let parse = |s: &str| u8::from_str_radix(s, 16).ok();
    let rgb = [parse(&hex[0..2])?, parse(&hex[2..4])?, parse(&hex[4..6])?];
    let (hue, sat, _) = glint::desktop_widgets::hsl_of(rgb);
    let hue = hue? * 360.0;
    let snap = |v: f32| f64::from((v / 5.0).round() * 5.0);
    Some((
        snap(hue).rem_euclid(360.0),
        snap(sat * 100.0).clamp(0.0, 100.0),
    ))
}

#[cfg(test)]
mod colour_editor_tests {
    use super::hex_to_hue_sat;

    #[test]
    fn seeds_editor_sliders_from_stored_seed_colour() {

        for hex in ["#6750a4", "#1e8e3e", "#ff0000"] {
            let (hue, saturation) = hex_to_hue_sat(hex).expect("chromatic seed");
            assert!((0.0..360.0).contains(&hue), "{hex} hue {hue}");
            assert!(
                (0.0..=100.0).contains(&saturation),
                "{hex} sat {saturation}"
            );
            assert_eq!(hue % 5.0, 0.0);
            assert_eq!(saturation % 5.0, 0.0);
        }
        let (hue, _) = hex_to_hue_sat("#ff0000").unwrap();
        assert_eq!(hue, 0.0);

        assert_eq!(hex_to_hue_sat("#808080"), None);
        assert_eq!(hex_to_hue_sat("green"), None);
        assert_eq!(hex_to_hue_sat("#12345"), None);
    }
}

impl App {

    pub(super) fn kit_titlebars_enabled(&self) -> bool {
        if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
            let path = PathBuf::from(runtime).join("kit-titlebars.enabled");
            if let Ok(contents) = fs::read_to_string(path) {
                let trimmed = contents.trim();
                if !trimmed.is_empty() {
                    return trimmed == "1" || trimmed.eq_ignore_ascii_case("true");
                }
            }
        }
        self.prefs
            .extra
            .get("titlebarEnabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    pub(super) fn settings_is_visible(&self) -> bool {
        self.settings.as_ref().is_some_and(|s| s.visible)
    }

    pub(super) fn open_settings(&mut self, page: Option<&str>) {
        if self.hand_over(page.map_or(Command::SettingsOpen, |page| Command::SettingsShow(page.to_owned()))) {
            return;
        }
        self.close_control_centre();
        self.close_launcher();
        self.close_media_dialog();
        self.destroy_screenshot_surface();
        if let Some(slug) = page {
            let next = SettingsPage::from_slug(slug);
            self.change_page(next);
        }

        if self.settings.is_none() {
            if let Err(err) = self.create_settings_window() {
                atomical::log_error!("Bwliss: could not create Configure System: {err}");
                return;
            }
        }

        if let Some(key) = page.and_then(|slug| match slug {
            "glass" | "compositor" | "kit" | "kitwm" | "hyprland" => Some("glassAmount"),
            "environment" | "env" => Some("fontFamily"),
            "dock" => Some("dockEnabled"),
            "titlebar" | "titlebars" => Some("titlebarEnabled"),
            "lock" | "lockscreen" => Some("lockMedia"),
            "colours" | "colors" => Some("matugenScheme"),
            _ => None,
        }) {
            self.open_settings_section_for(key);
            if let Some(model) = self.settings_model_for(None, None, String::new()) {
                if let Some(scroll) =
                    crate::render::paint::settings_reveal_scroll(&model, self.page, key)
                {
                    if let Some(settings) = self.settings.as_mut() {
                        settings.scroll = scroll;
                        settings.scroll_target = scroll;
                    }
                }
            }
        }

        if self.page == SettingsPage::Monitors {
            self.refresh_monitors();
            self.publish_refresh_rates();
        }
        let mut start_enter = false;
        if let Some(settings) = self.settings.as_mut() {
            if !settings.visible {
                settings.visible = true;
                settings.hover = None;
                settings.pressed = None;
                start_enter = settings.configured;
                atomical::log_prod!("Bwliss: Configure System opened on {}", self.page.title());
            }
            if settings.configured {
                self.dirty_settings = true;
            }
        }
        if start_enter {
            self.motion.start_settings_enter(1.0);

            if let Some(settings) = self.settings.as_ref() {
                let target = settings_rail_target_t(
                    settings.logical_w as f32,
                    settings.sidebar_collapsed,
                    !settings.search_query.trim().is_empty(),
                );
                self.motion.settings.snap_rail_to(target);
            }
        }
        if let (Some(activation), Some(settings)) =
            (self.activation.as_ref(), self.settings.as_ref())
        {
            activation.request_token(
                &self.qh,
                RequestData {
                    app_id: Some("net.buwryy.Bwliss".to_owned()),
                    seat_and_serial: None,
                    surface: Some(settings.window.wl_surface().clone()),
                    udata: (),
                },
            );
        }
    }

    fn settings_section_y(&self, index: usize) -> Option<f32> {
        let model = self.settings_model_for(None, None, String::new())?;
        let layout = crate::render::paint::with_pref_layout(
            crate::render::paint::settings_layout_for(&model, model.height.max(900.0), model.page),
            &model,
        );
        layout
            .pref_sections
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, rect)| rect.y)
    }

    fn open_settings_section_for(&mut self, key: &str) {
        let Some(model) = self.settings_model_for(None, None, String::new()) else {
            return;
        };
        let layout = crate::render::paint::settings_layout_for(&model, model.height, model.page);
        let Some(index) = layout.pref_page.and_then(|page| {
            page.sections
                .iter()
                .position(|section| section.rows.iter().any(|row| row.control.key() == key))
        }) else {
            return;
        };
        if let Some(settings) = self.settings.as_mut() {
            settings.open_section = Some(index);
            if !settings.expanded_sections.contains(&index) {
                settings.expanded_sections.push(index);
            }
        }
    }

    pub(super) fn create_settings_window(&mut self) -> Result<(), String> {
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        let window =
            self.xdg_shell
                .create_window(wl_surface, WindowDecorations::ServerDefault, &self.qh);
        window.set_title("Configure System");
        window.set_app_id("net.buwryy.BwlissConfigureSystem");
        window.set_min_size(Some((SETTINGS_MIN_W, SETTINGS_MIN_H)));
        window.commit();

        let (display_handle, window_handle) = raw_handles(&self.conn, window.wl_surface());
        if self.uses_shared_vk && self.settings_renderer.is_none() {
            // Isolate Configure System on its own VkDevice when running on the
            // compositor's shared VkDevice so swapchain resize cannot race with
            // kitwm's submits on NVIDIA's proprietary driver. Dropped on close.
            let mut standalone = Renderer::new().map_err(|err| err.to_string())?;
            standalone.set_font_family(&self.look.font_family);
            standalone.set_mono_family(&self.look.mono_font);
            standalone.set_type_scale(self.look.type_scale);
            standalone.set_image_supersample(
                self.prefs
                    .extra
                    .get("dockIconSupersample")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(true),
            );
            atomical::log_prod!("Bwliss: Configure System using isolated VkDevice");
            self.settings_renderer = Some(standalone);
        }
        let target = if let Some(sr) = self.settings_renderer.as_mut() {
            let wgpu_surface = sr
                .create_surface(display_handle, window_handle)
                .map_err(|err| err.to_string())?;
            let _ = sr
                .ensure_adapter_for_surface(&wgpu_surface)
                .map_err(|err| err.to_string())?;
            sr.create_target(
                wgpu_surface,
                true,
                SETTINGS_DEFAULT_W,
                SETTINGS_DEFAULT_H,
                1.0,
            )
            .map_err(|err| err.to_string())?
        } else {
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
            self.renderer
                .create_target(
                    wgpu_surface,
                    true,
                    SETTINGS_DEFAULT_W,
                    SETTINGS_DEFAULT_H,
                    1.0,
                )
                .map_err(|err| err.to_string())?
        };

        self.settings = Some(SettingsState {
            window,
            target: Some(target),
            logical_w: SETTINGS_DEFAULT_W,
            logical_h: SETTINGS_DEFAULT_H,
            scale: 1.0,
            visible: true,
            configured: false,
            hover: None,
            pressed: None,
            pointer_pos: None,
            scroll: 0.0,
            scroll_target: 0.0,
            scroll_limit: 0.0,
            content_height: SETTINGS_DEFAULT_H as f32,

            hyprland_tab: self
                .prefs
                .extra
                .get("compositorHyprlandTab")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            search_query: String::new(),
            search_cursor: 0,
            search_anchor: 0,
            search_history: glint::text_input::TextEditHistory::default(),
            font_filter_history: glint::text_input::TextEditHistory::default(),
            search_focus: false,
            rail_scroll: None,
            rail_scroll_current: 0.0,
            text_menu: None,
            text_menu_field: None,
            last_field_click: None,
            sidebar_collapsed: self
                .prefs
                .extra
                .get("settingsSidebarCollapsed")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            presented_page: None,
            font_dropdown: None,
            open_section: Some(0),
            expanded_sections: Vec::new(),
            bar_widget: None,
            bar_widget_slides: glint::SlideView::horizontal(2).with_duration(0.28),
            bar_overview_scroll: 0.0,
            armed_reset: None,
            reset_modal: None,
            tz_picker: None,
            status_cards: if crate::render::paint::page_shows_status_strip(self.page) {
                self.settings_status_cards(self.page)
            } else {
                Vec::new()
            },
            status_cards_page: Some(self.page),
            colour: None,
            font_focus_key: None,
            focused_control: None,
            font_scroll: None,
            font_pointer_navigation: false,
            font_thumb_grab: None,
            armed_action: None,
            wallpaper_drag: None,
            wallpaper_sb_drag: None,
            keybinds: crate::render::paint::KeybindsUiModel {
                binds: bwliss_shell::keybind_store::load(self.super_launcher_pref()),
                open: true,
                fold_t: 1.0,
                ..Default::default()
            },
            health_checks: Vec::new(),
            health_loading: false,
            health_fixing: None,
            health_loaded: false,
            health_rx: None,
            users_snapshot: configure_system::users::snapshot().ok(),
            users_selected_uid: None,
            users_status: None,
        });

        let collapsed = self
            .settings
            .as_ref()
            .map_or(false, |settings| settings.sidebar_collapsed);
        self.motion.settings.snap_rail_to(settings_rail_target_t(
            SETTINGS_DEFAULT_W as f32,
            collapsed,
            false,
        ));
        self.dirty_settings = false;
        Ok(())
    }

    pub(super) fn rebind_bar_device(&mut self) {
        let device = self.renderer.device();
        if let Some(target) = self.bar.target.as_mut() {
            target.reapply(device);
        }
        if let Some(dock) = self.dock_surface.as_mut() {
            if let Some(target) = dock.target.as_mut() {
                target.reapply(device);
            }
            self.dirty_dock = true;
        }
        if let Some(widgets) = self.widget_surface.as_mut() {
            if let Some(target) = widgets.target.as_mut() {
                target.reapply(device);
            }
            if self.widgets.is_some() {
                self.dirty_widgets = true;
            }
        }
        if self.settings_renderer.is_none() {
            if let Some(settings) = self.settings.as_mut() {
                if let Some(target) = settings.target.as_mut() {
                    target.reapply(device);
                }
            }
        }
        if let Some(dialog) = self.media_dialog.as_mut() {
            if let Some(target) = dialog.target.as_mut() {
                target.reapply(device);
            }
        }
        if self.media_dialog.is_some() {
            self.dirty_media_dialog = true;
        }
        if let Some(centre) = self.control_centre.as_mut() {
            if let Some(target) = centre.target.as_mut() {
                target.reapply(device);
            }
            self.dirty_control_centre = true;
        }
        if let Some(osd) = self.osd.as_mut() {
            if let Some(target) = osd.target.as_mut() {
                target.reapply(device);
            }
            self.dirty_osd = true;
        }
        if let Some(screenshot) = self.screenshot.as_mut() {
            if let Some(target) = screenshot.target.as_mut() {
                target.reapply(device);
            }
            self.dirty_screenshot = true;
        }
        self.dirty_bar = true;
        self.dirty_settings = true;
    }

    pub(super) fn close_settings(&mut self) {
        if let Some(settings) = self.settings.as_mut() {
            settings.colour = None;
        }
        self.settings_popup = None;
        if let Some(mut settings) = self.settings.take() {
            if settings.visible {

                drop(settings.target.take());
                drop(settings.window);
                atomical::log_prod!("Bwliss: Configure System closed");
            }
        }
        self.settings_focus = false;
        self.dirty_settings = false;
    }

    pub(super) fn settings_model_for(
        &self,
        hover: Option<SettingsHit>,
        pressed: Option<SettingsHit>,
        adapter: String,
    ) -> Option<SettingsModel> {
        let settings = self.settings.as_ref()?;
        Some(SettingsModel {
            width: settings.logical_w as f32,
            height: settings.logical_h as f32,
            page: self.page,
            hover,
            pressed,
            adapter,
            mark_tint: self.motion.theme().logo_tint(self.prefs.logo_color),
            logo_color: self.prefs.logo_color,
            wallpaper_label: wallpaper_label(&self.wallpaper_snapshot),
            wallpaper_error: self.wallpaper_error.clone(),
            wallpaper_candidates: self.wallpaper_candidates.clone(),
            wallpaper_thumbs: self
                .wallpaper_candidates
                .iter()
                .map(|path| {
                    bwliss_shell::wallpaper::wallpaper_thumb_cache_get(&self.wallpaper_thumbs, path)
                })
                .collect(),
            wallpaper_current: self.wallpaper_snapshot.current.clone(),
            wallpaper_scroll: self.motion.settings.wallpaper_scroll.value,
            keyboard_focus: self.settings_focus,
            show_close: !self.kit_titlebars_enabled(),
            hyprland_tab: settings.hyprland_tab,
            workspaces_shown: full_workspace_slot_count(&self.workspace_bar, &self.look),
            notification_settings: self.notification_prefs.clone(),
            pref_look: self.look.clone(),
            pref_extra: self.settings_values(),
            search_query: settings.search_query.clone(),
            search_cursor: settings.search_cursor,
            search_anchor: settings.search_anchor,
            text_menu: settings.text_menu.map(|mut menu| {
                menu.has_selection = match settings.text_menu_field {
                    Some(SettingsTextField::FontFilter) => settings
                        .font_dropdown
                        .as_ref()
                        .is_some_and(|dropdown| dropdown.filter_cursor != dropdown.filter_anchor),
                    Some(SettingsTextField::RailSearch | SettingsTextField::SearchPage) => {
                        settings.search_cursor != settings.search_anchor
                    }
                    None => false,
                };
                menu
            }),
            sidebar_collapsed: settings.sidebar_collapsed,
            rail_t: Some(self.motion.settings.rail_t()),
            rail_scroll: settings.rail_scroll.map(|_| settings.rail_scroll_current),
            content_scroll: settings.scroll,
            scroll_limit: settings.scroll_limit,
            search_focus: settings.search_focus,
            caret_visible: self.caret_blink.visible(),
            font_scroll_rows: settings.font_scroll.map(|(current, _)| current),
            fold_sections: false,
            open_section: settings.open_section,
            expanded_sections: settings.expanded_sections.clone(),
            bar_widget: settings.bar_widget,
            bar_widget_slide: settings.bar_widget_slides.position(),
            bar_overview_scroll: settings.bar_overview_scroll,
            reset_armed: settings
                .armed_reset
                .is_some_and(|at| at.elapsed() < Duration::from_secs(8)),
            status_cards: settings.status_cards.clone(),
            font_dropdown: settings.font_dropdown.as_ref().map(|dropdown| {
                crate::render::paint::FontDropdownModel {
                    key: dropdown.key,
                    filter: dropdown.filter.clone(),
                    filter_cursor: dropdown.filter_cursor,
                    filter_anchor: dropdown.filter_anchor,
                    highlighted: dropdown.highlighted,
                    first_visible: dropdown.first_visible,
                    families: std::sync::Arc::clone(&dropdown.families),
                }
            }),
            font_focus_key: settings.font_focus_key,
            focused_control: settings.focused_control.clone(),
            armed_action: settings.armed_action.map(|(key, _)| key),
            user_display: self.user_display.clone(),
            user_subtitle: self.user_subtitle.clone(),
            user_initials: self.user_initials.clone(),
            user_avatar: self.user_avatar.clone(),
            keybinds: Some(crate::render::paint::KeybindsUiModel {
                caret_visible: self.caret_blink.visible(),
                ..settings.keybinds.clone()
            }),
            health_checks: settings.health_checks.clone(),
            health_loading: settings.health_loading,
            health_fixing: settings.health_fixing,
            users_snapshot: settings.users_snapshot.clone(),
            users_selected_uid: settings.users_selected_uid,
            users_status: settings.users_status.clone(),
        })
    }

    pub(super) fn settings_hit_at(&self, x: f32, y: f32) -> Option<SettingsHit> {
        let settings = self.settings.as_ref()?;
        if !settings.visible {
            return None;
        }
        let model = self.settings_model_for(None, settings.pressed.clone(), String::new())?;
        settings_hit_scrolled(&model, x, y, settings.content_height, settings.scroll)
    }

    pub(super) fn font_dropdown_open_key(&self) -> Option<&'static str> {
        self.settings
            .as_ref()
            .and_then(|settings| settings.font_dropdown.as_ref())
            .map(|dropdown| dropdown.key)
    }

    pub(super) fn open_font_dropdown(&mut self, key: &'static str) {

        if !bwliss_shell::prefs_schema::gate_open_with(
            &self.look,
            &self.prefs.extra,
            bwliss_shell::prefs_schema::pref_gate_for_key(key),
        ) {
            return;
        }
        let current =
            bwliss_shell::shell_prefs::current_choice_with(&self.look, &self.prefs.extra, key)
                .unwrap_or_default();
        let (families, highlighted) =
            if let Some(opts) = bwliss_shell::prefs_schema::pref_dropdown_options_for_key(key) {
                let labels: Vec<String> = opts.iter().map(|opt| opt.label.to_owned()).collect();
                let idx = opts.iter().position(|opt| opt.value == current).unwrap_or(0);
                (std::sync::Arc::new(labels), idx)
            } else if key == "envCursorTheme" {
                let mut list = bwliss_shell::prefs_schema::cursor_themes();
                if !current.is_empty() && !list.iter().any(|item| item == &current) {
                    list.insert(0, current.clone());
                }
                let idx = list.iter().position(|item| item == &current).unwrap_or(0);
                (std::sync::Arc::new(list), idx)
            } else if key == "envIconTheme" {
                let mut list = bwliss_shell::prefs_schema::icon_themes();
                if !current.is_empty() && !list.iter().any(|item| item == &current) {
                    list.insert(0, current.clone());
                }
                let idx = list.iter().position(|item| item == &current).unwrap_or(0);
                (std::sync::Arc::new(list), idx)
            } else if key == "inputKbLayoutAdd" {
                let list = bwliss_shell::prefs_schema::xkb_layouts();
                (std::sync::Arc::new(list), 0)
            } else if key == "inputKbLayouts" {
                let active = bwliss_shell::prefs_schema::normalize_xkb_layouts(&current);
                let list: Vec<String> = if active.len() > 1 {
                    active
                        .into_iter()
                        .map(|code| format!("Remove {code}"))
                        .collect()
                } else {
                    active
                };
                (std::sync::Arc::new(list), 0)
            } else {

                let families = std::sync::Arc::new(bwliss_shell::prefs_schema::font_families_for(
                    key, &current,
                ));
                let idx = bwliss_shell::prefs_schema::font_family_index(&families, &current)
                    .unwrap_or(0);
                (families, idx)
            };
        let mut dropdown = FontDropdownState {
            key,
            families,
            filter: String::new(),
            filter_cursor: 0,
            filter_anchor: 0,
            highlighted,
            first_visible: highlighted.saturating_sub(crate::render::paint::FONT_VISIBLE_ROWS / 2),
        };
        let total = dropdown.families.len();
        dropdown.ensure_highlight_visible(total);
        if let Some(settings) = self.settings.as_mut() {
            settings.scroll_target = settings.scroll;
            settings.font_scroll = None;
            settings.font_pointer_navigation = false;
            settings.font_thumb_grab = None;
            settings.font_dropdown = Some(dropdown);
            settings.font_filter_history = glint::text_input::TextEditHistory::default();
            settings.font_focus_key = Some(key);
            settings.search_focus = false;
        }
        self.reset_caret_blink();
        self.dirty_settings = true;
    }

    pub(super) fn close_font_dropdown(&mut self, keep_focus: bool) {
        if let Some(settings) = self.settings.as_mut() {
            let was_open = settings.font_dropdown.take().is_some();
            settings.font_scroll = None;
            settings.font_thumb_grab = None;
            if !keep_focus {
                settings.font_focus_key = None;
            }
            if was_open {
                self.dirty_settings = true;
            }
        }
    }

    pub(super) fn pane_scrollbar_to(&mut self, y: f32) {
        let Some(model) = self.settings_model_for(None, None, String::new()) else {
            return;
        };
        let (scroll, scroll_limit) = match self.settings.as_ref() {
            Some(settings) => (settings.scroll, settings.scroll_limit),
            None => return,
        };
        let Some(metrics) =
            crate::render::paint::settings_pane_scrollbar_metrics(&model, scroll, scroll_limit)
        else {
            return;
        };
        let next = glint::widgets::scrollbar_offset_at(metrics, y, scroll_limit);
        if let Some(settings) = self.settings.as_mut() {
            if (settings.scroll - next).abs() > 0.05 || (settings.scroll_target - next).abs() > 0.05
            {
                settings.scroll = next;
                settings.scroll_target = next;
                self.dirty_settings = true;
            }
        }
    }

    fn wallpaper_strip_geometry(&self) -> Option<(crate::render::paint::SettingsLayout, f32, f32)> {
        let model = self.settings_model_for(None, None, String::new())?;
        let content_height = self
            .settings
            .as_ref()
            .map_or(0.0, |settings| settings.content_height);
        let content_height = if content_height > 0.0 {
            content_height
        } else {
            model.height.max(900.0)
        };
        let layout = crate::render::paint::wallpaper_content_layout(&model, content_height);
        let wallpaper = layout.wallpaper.as_ref()?;
        let limit = crate::render::paint::wallpaper_scroll_limit_for(&model, wallpaper.strip);
        Some((layout, limit, model.wallpaper_scroll))
    }

    fn is_wallpaper_vertical(&self) -> bool {
        self.prefs
            .extra
            .get("wallpaperScrollAxis")
            .and_then(serde_json::Value::as_str)
            == Some("vertical")
    }

    fn set_wallpaper_scroll(&mut self, next: f32, direct: bool) {
        let spring = &mut self.motion.settings.wallpaper_scroll;
        if (spring.target() - next).abs() > 0.05 || (spring.value - next).abs() > 0.05 {
            spring.retarget(next);
            if direct || self.motion.reduced {
                spring.snap();
            }
            self.dirty_settings = true;
        }
    }

    pub(super) fn wallpaper_scrollbar_press(&mut self, x: f32, y: f32) {
        let Some((layout, limit, scroll)) = self.wallpaper_strip_geometry() else {
            return;
        };
        let Some(model) = self.settings_model_for(None, None, String::new()) else {
            return;
        };
        let vertical = crate::render::paint::wallpaper_is_vertical(&model);
        let Some(metrics) =
            crate::render::paint::settings_wallpaper_scrollbar_metrics(&model, &layout, scroll)
        else {
            return;
        };
        let content_scroll = self.settings.as_ref().map_or(0.0, |s| s.scroll);
        let cy = y + content_scroll;
        let pos = if vertical { cy } else { x };
        let start_scroll = if vertical {
            if metrics.thumb.y <= cy && cy <= metrics.thumb.bottom() {
                scroll
            } else {
                let raw_y = glint::widgets::scrollbar_offset_at(
                    metrics,
                    cy,
                    crate::render::paint::wallpaper_scroll_to_vertical(limit),
                );
                crate::render::paint::wallpaper_vertical_to_scroll(raw_y)
            }
        } else if metrics.thumb.x <= x && x <= metrics.thumb.right() {
            scroll
        } else {
            glint::widgets::scrollbar_offset_at_h(metrics, x, limit)
        };
        if let Some(settings) = self.settings.as_mut() {
            settings.wallpaper_sb_drag = Some(WallpaperScrollbarDrag {
                start_pos: pos,
                start_scroll,
            });
        }
        self.set_wallpaper_scroll(start_scroll, true);
    }

    pub(super) fn wallpaper_scrollbar_drag_to(&mut self, x: f32, y: f32) {
        let Some(drag) = self
            .settings
            .as_ref()
            .and_then(|settings| settings.wallpaper_sb_drag)
        else {
            self.wallpaper_scrollbar_press(x, y);
            return;
        };
        let Some((layout, limit, scroll)) = self.wallpaper_strip_geometry() else {
            return;
        };
        let Some(model) = self.settings_model_for(None, None, String::new()) else {
            return;
        };
        let vertical = crate::render::paint::wallpaper_is_vertical(&model);
        let Some(metrics) =
            crate::render::paint::settings_wallpaper_scrollbar_metrics(&model, &layout, scroll)
        else {
            return;
        };
        let content_scroll = self.settings.as_ref().map_or(0.0, |s| s.scroll);
        let cy = y + content_scroll;
        let next = if vertical {
            crate::render::paint::wallpaper_scrollbar_drag_offset(
                drag.start_scroll,
                cy - drag.start_pos,
                metrics.track.h,
                metrics.thumb.h,
                limit,
            )
        } else {
            crate::render::paint::wallpaper_scrollbar_drag_offset(
                drag.start_scroll,
                x - drag.start_pos,
                metrics.track.w,
                metrics.thumb.w,
                limit,
            )
        };
        self.set_wallpaper_scroll(next, true);
    }

    pub(super) fn wallpaper_strip_drag_to(&mut self, x: f32, y: f32) {
        let Some(drag) = self
            .settings
            .as_ref()
            .and_then(|settings| settings.wallpaper_drag)
        else {
            return;
        };
        let Some((_layout, limit, _scroll)) = self.wallpaper_strip_geometry() else {
            return;
        };
        let vertical = self.is_wallpaper_vertical();
        let delta_px = if vertical {
            y - drag.start_pos
        } else {
            x - drag.start_pos
        };
        let scroll_delta = if vertical {
            crate::render::paint::wallpaper_vertical_to_scroll(delta_px)
        } else {
            delta_px
        };
        let next = (drag.start_scroll - scroll_delta).clamp(0.0, limit);
        if let Some(settings) = self.settings.as_mut() {
            if let Some(d) = &mut settings.wallpaper_drag {
                if delta_px.abs() > 6.0 {
                    d.moved = true;
                }
            }
        }
        self.set_wallpaper_scroll(next, true);
    }

    pub(super) fn rail_scrollbar_to(&mut self, y: f32) {
        let Some(model) = self.settings_model_for(None, None, String::new()) else {
            return;
        };
        let layout = crate::render::paint::settings_layout_for(&model, model.height, model.page);
        let Some(metrics) =
            crate::render::paint::settings_rail_scrollbar_metrics(&layout, model.height)
        else {
            return;
        };
        let next = glint::widgets::scrollbar_offset_at(metrics, y, layout.rail_scroll_limit);
        if let Some(settings) = self.settings.as_mut() {

            let clamped = next.clamp(0.0, layout.rail_scroll_limit);
            settings.rail_scroll = Some(clamped);
            settings.rail_scroll_current = clamped;
            self.dirty_settings = true;
        }
    }

    pub(super) fn field_edit(
        &self,
        field: SettingsTextField,
    ) -> Option<glint::text_input::TextEdit> {
        let settings = self.settings.as_ref()?;
        Some(match field {
            SettingsTextField::RailSearch | SettingsTextField::SearchPage => {
                glint::text_input::TextEdit::from_parts_with_history(
                    settings.search_query.clone(),
                    settings.search_cursor,
                    settings.search_anchor,
                    settings.search_history.clone(),
                )
            }
            SettingsTextField::FontFilter => {
                let dropdown = settings.font_dropdown.as_ref()?;
                glint::text_input::TextEdit::from_parts_with_history(
                    dropdown.filter.clone(),
                    dropdown.filter_cursor,
                    dropdown.filter_anchor,
                    settings.font_filter_history.clone(),
                )
            }
        })
    }

    pub(super) fn store_field_edit(
        &mut self,
        field: SettingsTextField,
        edit: glint::text_input::TextEdit,
    ) {
        let history = edit.history();
        let (text, cursor, anchor) = edit.into_parts();
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        match field {
            SettingsTextField::RailSearch | SettingsTextField::SearchPage => {
                settings.search_query = text;
                settings.search_cursor = cursor;
                settings.search_anchor = anchor;
                settings.search_history = history;
            }
            SettingsTextField::FontFilter => {
                settings.font_filter_history = history;
                if let Some(dropdown) = settings.font_dropdown.as_mut() {
                    dropdown.filter = text;
                    dropdown.filter_cursor = cursor;
                    dropdown.filter_anchor = anchor;
                }
            }
        }
    }

    pub(super) fn finish_field_edit(
        &mut self,
        field: SettingsTextField,
        edit: &mut glint::text_input::TextEdit,
        outcome: &glint::text_input::TextEditOutcome,
        max_chars: Option<usize>,
    ) -> bool {
        if let Some(copy) = &outcome.copy {
            self.clipboard_copy_text(copy);
        }
        let mut changed = outcome.changed;
        if outcome.paste_requested {
            if let Some(text) = self.clipboard_read_text() {
                let text = match max_chars {
                    Some(limit) => super::text_input::clamp_insert_for_edit(edit, &text, limit),
                    None => text,
                };
                changed = edit.apply_paste(&text) || changed;
            }
        }
        self.store_field_edit(field, edit.clone());
        changed
    }

    fn reset_caret_blink(&mut self) {
        self.caret_blink.reset(unix_millis_now());
    }

    pub(super) fn settings_search_key(&mut self, event: &KeyEvent) -> bool {
        let field = if self.page == SettingsPage::Search {
            SettingsTextField::SearchPage
        } else {
            SettingsTextField::RailSearch
        };
        if self
            .settings
            .as_ref()
            .is_some_and(|s| s.text_menu.is_some())
        {
            if event.keysym == Keysym::Escape {
                self.close_text_menu();
                return true;
            }
            self.close_text_menu();
        }
        match event.keysym {
            Keysym::Escape => {
                let mut edit = match self.field_edit(field) {
                    Some(edit) => edit,
                    None => return true,
                };
                if edit.has_selection() {
                    edit.clear_selection();
                    self.store_field_edit(field, edit);
                    self.dirty_settings = true;
                    return true;
                }
                if !edit.is_empty() {
                    edit.set_text(String::new());
                    self.store_field_edit(field, edit);
                    if let Some(settings) = self.settings.as_mut() {
                        settings.scroll = 0.0;
                        settings.scroll_target = 0.0;
                    }
                    self.reset_caret_blink();
                    self.dirty_settings = true;
                } else {
                    self.close_settings();
                }
                true
            }
            Keysym::Return | Keysym::KP_Enter => true,
            Keysym::Tab | Keysym::ISO_Left_Tab => false,
            _ => {
                let Some(mut edit) = self.field_edit(field) else {
                    return true;
                };
                let Some(key) =
                    super::text_input::text_input_key(event, self.ctrl_pressed, self.alt_pressed)
                else {
                    return true;
                };
                let outcome = super::text_input::apply_text_key_limited(
                    &mut edit,
                    &key,
                    self.shift_pressed,
                    self.ctrl_pressed && !self.alt_pressed,
                    None,
                );
                let changed = self.finish_field_edit(field, &mut edit, &outcome, None);
                if changed {
                    if let Some(settings) = self.settings.as_mut() {
                        settings.scroll = 0.0;
                        settings.scroll_target = 0.0;
                    }
                }
                if outcome.handled || changed {
                    self.reset_caret_blink();
                    self.dirty_settings = true;
                }
                outcome.handled
            }
        }
    }

    pub(super) fn open_text_menu(&mut self, field: SettingsTextField, x: f32, y: f32) {
        let has_selection = self
            .field_edit(field)
            .is_some_and(|edit| edit.has_selection());
        let can_paste = self.clipboard_has_text();
        self.motion.settings.text_menu.reduced_motion = self.motion.reduced;
        self.motion.settings.open_text_menu();
        if let Some(settings) = self.settings.as_mut() {
            settings.text_menu_field = Some(field);
            settings.text_menu = Some(crate::render::paint::SettingsTextMenu {
                x,
                y,
                hover: None,
                has_selection,
                can_paste,
            });
            settings.pressed = None;
        }
        self.dirty_settings = true;
    }

    pub(super) fn close_text_menu(&mut self) {
        if let Some(settings) = self.settings.as_mut() {
            if settings.text_menu.take().is_some() {
                settings.text_menu_field = None;
                self.dirty_settings = true;
            }
        }
    }

    pub(super) fn activate_text_menu_item(&mut self, index: usize) {
        let Some(field) = self
            .settings
            .as_ref()
            .and_then(|settings| settings.text_menu_field)
        else {
            return;
        };
        self.close_text_menu();
        let Some(mut edit) = self.field_edit(field) else {
            return;
        };
        let mut changed = false;
        let mut acted = false;
        match index {
            0 => {
                if edit.has_selection() {
                    let copy = edit.selected_text().to_owned();
                    self.clipboard_copy_text(&copy);
                    changed = edit.delete_selection();
                    acted = changed;
                }
            }
            1 => {
                if edit.has_selection() {
                    let copy = edit.selected_text().to_owned();
                    self.clipboard_copy_text(&copy);
                    acted = true;
                }
            }
            2 => {
                if let Some(text) = self.clipboard_read_text() {
                    let text = if field == SettingsTextField::FontFilter {
                        super::text_input::clamp_insert_for_edit(&edit, &text, 64)
                    } else {
                        text
                    };
                    changed = edit.apply_paste(&text);
                    acted = true;
                }
            }
            3 => {
                edit.select_all();
                acted = true;
            }
            _ => {}
        }
        self.store_field_edit(field, edit);
        if field == SettingsTextField::FontFilter && changed {
            let current = self
                .font_dropdown_open_key()
                .and_then(|key| {
                    bwliss_shell::shell_prefs::current_choice_with(
                        &self.look,
                        &self.prefs.extra,
                        key,
                    )
                })
                .unwrap_or_default();
            if let Some(settings) = self.settings.as_mut() {
                if let Some(dropdown) = settings.font_dropdown.as_mut() {
                    dropdown.refilter(&current);
                }
            }
        }
        if changed && field != SettingsTextField::FontFilter {
            if let Some(settings) = self.settings.as_mut() {
                settings.scroll = 0.0;
                settings.scroll_target = 0.0;
            }
        }
        if changed || acted {
            self.reset_caret_blink();
        }
        self.dirty_settings = true;
    }

    fn font_scrollbar_to(&mut self, y: f32, begin: bool) {
        let Some((panel, _, _)) = self.settings_popup_geometry() else {
            return;
        };
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        let y = y + settings.scroll;
        if begin {
            settings.font_thumb_grab =
                Some(if (panel.thumb.y..=panel.thumb.bottom()).contains(&y) {
                    y - panel.thumb.y
                } else {
                    panel.thumb.h * 0.5
                });
        }
        let Some(grab) = settings.font_thumb_grab else {
            return;
        };
        let travel = (panel.track.h - panel.thumb.h).max(1.0);
        let fraction = ((y - panel.track.y - grab) / travel).clamp(0.0, 1.0);
        let first = fraction * panel.total.saturating_sub(panel.visible_rows) as f32;
        settings.font_scroll = Some((first, first));
        settings.font_pointer_navigation = true;
        self.dirty_settings = true;
    }

    pub(super) fn choose_font_family(&mut self, key: &'static str, family: String) {
        self.close_font_dropdown(true);
        if key == "inputKbLayoutAdd" {
            let code = bwliss_shell::prefs_schema::parse_xkb_layout_code(&family);
            if code.is_empty() {
                return;
            }
            let existing = bwliss_shell::shell_prefs::current_choice_with(
                &self.look,
                &self.prefs.extra,
                "inputKbLayouts",
            )
            .unwrap_or_else(|| "us".to_owned());
            let mut list = bwliss_shell::prefs_schema::normalize_xkb_layouts(&existing);
            if !list.iter().any(|item| item == &code) {
                list.push(code);
                self.save_look_preference(
                    "inputKbLayouts",
                    serde_json::Value::String(list.join(",")),
                );
            }
            return;
        }
        if key == "inputKbLayouts" {
            let Some(raw_code) = family.strip_prefix("Remove ") else {
                return;
            };
            let code = bwliss_shell::prefs_schema::parse_xkb_layout_code(raw_code);
            let existing = bwliss_shell::shell_prefs::current_choice_with(
                &self.look,
                &self.prefs.extra,
                "inputKbLayouts",
            )
            .unwrap_or_else(|| "us".to_owned());
            let mut list = bwliss_shell::prefs_schema::normalize_xkb_layouts(&existing);
            if list.len() > 1 {
                list.retain(|item| item != &code);
                if list.is_empty() {
                    list.push("us".to_owned());
                }
                self.save_look_preference(
                    "inputKbLayouts",
                    serde_json::Value::String(list.join(",")),
                );
            }
            return;
        }
        let value =
            if let Some(opts) = bwliss_shell::prefs_schema::pref_dropdown_options_for_key(key) {
                opts.iter()
                    .find(|opt| opt.label.eq_ignore_ascii_case(&family))
                    .map_or(family, |opt| opt.value.to_owned())
            } else {
                family
            };
        let current =
            bwliss_shell::shell_prefs::current_choice_with(&self.look, &self.prefs.extra, key);
        if current.as_deref() != Some(value.as_str()) {
            self.save_look_preference(key, serde_json::Value::String(value));
        }
    }

    pub(super) fn font_dropdown_key(&mut self, event: &KeyEvent) {
        let Some(key) = self.font_dropdown_open_key() else {
            return;
        };
        if self
            .settings
            .as_ref()
            .is_some_and(|s| s.text_menu.is_some())
        {
            if event.keysym == Keysym::Escape {
                self.close_text_menu();
                return;
            }
            self.close_text_menu();
        }
        let geometry = self.settings_popup_geometry();
        if let Some(settings) = self.settings.as_mut() {
            if settings.font_scroll.take().is_some() {
                if let (Some(dropdown), Some((panel, _, _))) =
                    (settings.font_dropdown.as_mut(), geometry)
                {
                    dropdown.scroll_to_first(panel.first_visible, panel.visible_rows, panel.total);
                }
            }
            settings.font_pointer_navigation = false;
            settings.hover = None;
            self.dirty_settings = true;
        }
        let page_rows = crate::render::paint::FONT_VISIBLE_ROWS as i32;
        match event.keysym {
            Keysym::Escape => {
                self.close_font_dropdown(true);
                return;
            }
            Keysym::Return | Keysym::KP_Enter => {
                let chosen = self.settings.as_ref().and_then(|settings| {
                    settings.font_dropdown.as_ref().and_then(|dropdown| {
                        dropdown.matches().into_iter().nth(dropdown.highlighted)
                    })
                });
                if let Some(family) = chosen {
                    self.choose_font_family(key, family);
                }
                return;
            }
            Keysym::Tab => {

                self.close_font_dropdown(true);
                self.settings_tab(if self.shift_pressed { -1 } else { 1 });
                return;
            }
            Keysym::ISO_Left_Tab => {
                self.close_font_dropdown(true);
                self.settings_tab(-1);
                return;
            }
            _ => {}
        }

        {
            use glint::text_input::TextInputKey;
            let text_key =
                match super::text_input::text_input_key(event, self.ctrl_pressed, self.alt_pressed)
                {
                    Some(TextInputKey::Home | TextInputKey::End) => None,
                    other => other,
                };
            if let Some(text_key) = text_key {
                let field = SettingsTextField::FontFilter;
                if let Some(mut edit) = self.field_edit(field) {
                    let outcome = super::text_input::apply_text_key_limited(
                        &mut edit,
                        &text_key,
                        self.shift_pressed,
                        self.ctrl_pressed && !self.alt_pressed,
                        Some(64),
                    );
                    let changed = self.finish_field_edit(field, &mut edit, &outcome, Some(64));
                    if changed {
                        let current = bwliss_shell::shell_prefs::current_choice_with(
                            &self.look,
                            &self.prefs.extra,
                            key,
                        )
                        .unwrap_or_default();
                        if let Some(settings) = self.settings.as_mut() {
                            if let Some(dropdown) = settings.font_dropdown.as_mut() {
                                dropdown.refilter(&current);
                            }
                        }
                    }
                    if changed || outcome.handled {
                        self.reset_caret_blink();
                        self.dirty_settings = true;
                    }
                }
                return;
            }
        }
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        let Some(dropdown) = settings.font_dropdown.as_mut() else {
            return;
        };
        let total = dropdown.matches().len();
        let mut dirty = false;
        match event.keysym {
            Keysym::Up => {
                dropdown.highlighted = dropdown.highlighted.saturating_sub(1);
                dirty = true;
            }
            Keysym::Down => {
                dropdown.highlighted = (dropdown.highlighted + 1).min(total.saturating_sub(1));
                dirty = true;
            }
            Keysym::Page_Up => {
                dropdown.highlighted = dropdown
                    .highlighted
                    .saturating_sub(page_rows.max(1) as usize);
                dirty = true;
            }
            Keysym::Page_Down => {
                dropdown.highlighted =
                    (dropdown.highlighted + page_rows.max(1) as usize).min(total.saturating_sub(1));
                dirty = true;
            }
            Keysym::Home => {
                dropdown.highlighted = 0;
                dirty = true;
            }
            Keysym::End => {
                dropdown.highlighted = total.saturating_sub(1);
                dirty = true;
            }
            _ => {}
        }
        if dirty {
            let total = dropdown.matches().len();
            dropdown.ensure_highlight_visible(total);
            self.dirty_settings = true;
        }
    }

    pub(super) fn settings_tab(&mut self, direction: i32) {
        use crate::render::paint as ui;
        let Some(model) = self.settings_model_for(None, None, String::new()) else {
            return;
        };
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        let height = settings.content_height.max(model.height);
        let layout =
            ui::with_pref_layout(ui::settings_layout_for(&model, height, model.page), &model);
        let order = ui::settings_focus_order(&model, &layout);
        let next = ui::focus_neighbor(&order, settings.focused_control.as_ref(), direction);
        if let Some((rect, false)) = next
            .as_ref()
            .and_then(|hit| ui::settings_hit_rect(&model, hit, height, 0.0))
        {
            let top = settings.scroll + layout.pane.y + 58.0;
            let bottom = settings.scroll + model.height - 20.0;
            let next = if rect.y < top {
                rect.y - layout.pane.y - 58.0
            } else if rect.bottom() > bottom {
                rect.bottom() - model.height + 20.0
            } else {
                settings.scroll
            };
            settings.scroll = next.clamp(0.0, settings.scroll_limit);
            settings.scroll_target = settings.scroll;
        }
        settings.font_focus_key = match next {
            Some(SettingsHit::PrefFontTrigger(key)) => Some(key),
            _ => None,
        };
        settings.search_focus = false;
        settings.focused_control = next;
        self.dirty_settings = true;
    }

    pub(super) fn settings_control_key(&mut self, event: &KeyEvent) -> bool {
        let Some(hit) = self
            .settings
            .as_ref()
            .and_then(|state| state.focused_control.clone())
        else {
            return false;
        };
        if let SettingsHit::PrefValue(key, _) = hit {
            let direction = match event.keysym {
                Keysym::Left | Keysym::Down => -1.0,
                Keysym::Right | Keysym::Up => 1.0,
                _ => return false,
            };
            let Some(bwliss_shell::prefs_schema::PrefControl::Number { min, max, step, .. }) =
                bwliss_shell::shell_prefs::control_for_key(key)
            else {
                return false;
            };
            let current =
                bwliss_shell::shell_prefs::current_number_with(&self.look, &self.settings_values(), key)
                    .unwrap_or(min);
            self.activate_settings_hit(SettingsHit::PrefValue(
                key,
                (current + direction * step).clamp(min, max),
            ));
        } else if matches!(
            event.keysym,
            Keysym::Return | Keysym::KP_Enter | Keysym::space
        ) {
            self.activate_settings_hit(hit);
        } else {
            return false;
        }
        true
    }

    pub(super) fn adopt_env_fonts_now(&mut self) {
        if !part::owns(Part::Settings) {
            return;
        }
        if env_fonts::is_adopted(&self.prefs.extra) {
            return;
        }
        let interface_font = self.look.font_family.clone();
        if !env_fonts::adopt_fonts_in_prefs(&mut self.prefs, &interface_font) {
            return;
        }
        if let Err(err) = self.prefs.save() {
            atomical::log_error!("Bwliss: could not save adopted environment fonts: {err}");
            return;
        }
        self.refresh_prefs_after_save();
        let next_look = LookConfig::load_with_extra(&self.prefs.extra);
        self.apply_look_config(next_look);
        self.dirty_settings = true;
    }

    pub(super) fn reset_environment_and_adopt(&mut self) {
        self.close_font_dropdown(false);
        let mut prefs = self.prefs_to_edit();
        if bwliss_shell::prefs_schema::reset_page_preferences(&mut prefs, "environment") {
            self.save_preferences_direct(prefs);
        }

        self.adopt_env_fonts_now();

        spawn_env_font_apply(&self.look, &self.prefs.extra);
    }

    pub(super) fn save_preferences_direct(&mut self, prefs: Preferences) {
        if let Err(err) = prefs.save() {
            atomical::log_error!("Bwliss: could not save preferences: {err}");
            return;
        }
        self.record_surface_preferences(&prefs);
        self.prefs = prefs;
        self.sync_surface_edit_history();
        self.mark_widgets_dirty();
        self.refresh_prefs_after_save();
        let next_look = LookConfig::load_with_extra(&self.prefs.extra);
        self.apply_look_config(next_look);
        self.apply_kit_preferences(false);
        self.dirty_settings = true;
    }

    pub(super) fn activate_bar_hit(&mut self, hit: BarHit, x: f32, y: f32) {
        match hit {
            BarHit::Launcher => self.open_launcher(),
            BarHit::Configure => self.open_settings(None),
            BarHit::System => self.toggle_control_centre(),
            BarHit::Notifications => self.toggle_notifications_center(),
            BarHit::Media => match self.media_bar_control_at(x, y) {
                Some("play-pause") => {
                    self.play_pause_active_media();
                }
                Some("") => {}
                Some(action) => {
                    self.send_active_media_command(action);
                }
                None => self.toggle_media_dialog(),
            },
            BarHit::Workspace(id) => {
                let now = Instant::now();
                let is_double = self
                    .last_workspace_click
                    .is_some_and(|(last, last_id, lx, ly)| {
                        last_id == Some(id)
                            && (x - lx).abs() <= 6.0
                            && (y - ly).abs() <= 6.0
                            && now.duration_since(last) <= Duration::from_millis(320)
                    });
                if is_double {
                    self.last_workspace_click = None;
                    self.toggle_overview();
                } else {
                    self.last_workspace_click = Some((now, Some(id), x, y));
                    self.dispatch_workspace_view(id);
                }
            }
            BarHit::Workspaces => {
                let now = Instant::now();
                let is_double = self
                    .last_workspace_click
                    .is_some_and(|(last, last_id, lx, ly)| {
                        last_id.is_none()
                            && (x - lx).abs() <= 6.0
                            && (y - ly).abs() <= 6.0
                            && now.duration_since(last) <= Duration::from_millis(320)
                    });
                if is_double {
                    self.last_workspace_click = None;
                    self.toggle_overview();
                } else {
                    self.last_workspace_click = Some((now, None, x, y));
                }
            }
            BarHit::Clock => self.toggle_clock_dialog(),
            BarHit::Tray(index) => self.tray_bar_left_click(index, x, y),
            BarHit::Window => {}
            BarHit::Apps => self.open_launcher(),
            BarHit::App(index) => self.activate_bar_app(index),
            BarHit::Privacy => self.open_control_centre(),
            BarHit::Power => self.open_control_centre(),
            BarHit::KeyboardLayout => {
                if self.send_shm_command(atomical::ShmCommand::switch_kb_layout()) {
                    return;
                }
                let (tx, rx) = mpsc::channel();
                if atomical::spawn_named("bwliss-kb-switch".to_owned(), move || {
                        let _ = switch_keyboard_layout();
                        let _ = tx.send(query_keyboard_layout());
                    })
                    .is_ok()
                {
                    self.keyboard_layout_rx = Some(rx);
                }
                self.keyboard_layout_checked.reset();
            }
        }
    }

    pub(super) fn activate_settings_hit(&mut self, hit: SettingsHit) {
        if self.activate_keybinds_hit(hit.clone()) {
            return;
        }

        let previously_armed = self
            .settings
            .as_mut()
            .and_then(|settings| settings.armed_action.take())
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(10));
        let reset_confirmed = self
            .settings
            .as_mut()
            .and_then(|settings| settings.armed_reset.take())
            .is_some_and(|at| at.elapsed() < Duration::from_secs(8))
            && matches!(hit, SettingsHit::ResetPage(_));
        let action_confirmed = matches!(&hit, SettingsHit::PrefAction(key)
            if previously_armed.is_some_and(|(armed, _)| armed == *key));
        match hit {
            SettingsHit::Close => self.close_settings(),
            SettingsHit::Nav(page) => self.change_page(page),
            SettingsHit::Logo(choice) => self.set_logo_color(choice),
            SettingsHit::WallpaperPrev => self.cycle_wallpaper(-1),
            SettingsHit::WallpaperNext => self.cycle_wallpaper(1),
            SettingsHit::WallpaperTile(index) => {
                if let Some(path) = self.wallpaper_candidates.get(index).cloned() {

                    self.apply_wallpaper_path(&path);
                }
            }

            SettingsHit::WallpaperScrollbar => {}
            SettingsHit::NotificationToggle(setting) => {
                let enabled = setting.value(&self.notification_prefs) == 0;
                self.save_notification_setting(setting, enabled.into());
            }
            SettingsHit::NotificationValue(setting, value) => {
                if setting.value(&self.notification_prefs) != value {
                    self.save_notification_setting(setting, value.into());
                }
            }
            SettingsHit::PrefToggle(key) => {
                if let Some(token) = match key {
                    "ccHeaderEdit" => Some("edit"),
                    "ccHeaderSettings" => Some("settings"),
                    "ccHeaderLock" => Some("lock"),
                    "ccHeaderSuspend" => Some("suspend"),
                    "ccHeaderPower" => Some("power"),
                    _ => None,
                } {
                    let enabled = !bwliss_shell::prefs_schema::header_button_enabled(
                        &self.look.system_header_buttons,
                        token,
                    );
                    let updated = bwliss_shell::prefs_schema::toggle_header_button(
                        &self.look.system_header_buttons,
                        token,
                        enabled,
                    );
                    self.save_look_preference(
                        "systemHeaderButtons",
                        serde_json::Value::String(updated),
                    );
                    self.dirty_control_centre = true;
                } else {
                    let current = bwliss_shell::prefs_schema::current_bool_with(
                        &self.look,
                        &self.prefs.extra,
                        key,
                    )
                    .unwrap_or(false);
                    self.save_look_preference(key, serde_json::Value::Bool(!current));
                }
            }
            SettingsHit::PrefValue(key, value) => {
                if matches!(key, "wallTransDuration" | "wallTransAngle") {
                    let mut cfg = bwliss_wallpaper::load_config();
                    if key == "wallTransDuration" {
                        cfg.duration_secs = value.clamp(0.1, 10.0);
                    } else {
                        cfg.angle_deg = value.rem_euclid(360.0);
                    }
                    let _ = bwliss_wallpaper::save_config(&cfg);
                }
                if self.set_monitor_level(key, value) {
                    return;
                }
                let current = bwliss_shell::shell_prefs::current_number_with(
                    &self.look,
                    &self.prefs.extra,
                    key,
                );
                if current.is_none_or(|current| (current - value).abs() > 0.0001) {

                    let encoded = if key == "shotPreviewSeconds" {
                        serde_json::Value::from(value.round() as i64)
                    } else {
                        bwliss_shell::prefs_schema::number_value(value)
                    };
                    self.save_look_preference(key, encoded);
                }
            }
            SettingsHit::PrefEasing(key, value) => {
                let encoded = value.encode();
                let current = bwliss_shell::shell_prefs::current_choice_with(
                    &self.look,
                    &self.prefs.extra,
                    key,
                );
                if current.as_deref() != Some(encoded.as_str()) {
                    self.save_look_preference(key, serde_json::Value::String(encoded));
                }
            }

            SettingsHit::PrefEasingPress(..) => {}
            SettingsHit::PrefChoice("timeZone", _) => {
                self.open_timezone_picker();
            }
            SettingsHit::PrefChoice("colorMode", mode) => {
                let mut prefs = self.prefs_to_edit();
                prefs.extra.insert("colorMode".into(), mode.into());
                prefs.extra.insert("autoColorMode".into(), false.into());
                self.save_preferences_direct(prefs);
                self.apply_saved_preference_effect("colorMode", &mode.into());
            }
            SettingsHit::PrefChoice("barPanelPlacement", choice) => {
                let mut prefs = self.prefs_to_edit();
                prefs
                    .extra
                    .insert("barPopupMode".into(), (choice != "inline").into());
                prefs
                    .extra
                    .insert("barPopupNotched".into(), (choice == "notched").into());
                self.save_preferences_direct(prefs);
            }
            SettingsHit::PrefChoice(key, choice) => {
                if matches!(
                    bwliss_shell::shell_prefs::control_for_key(key),
                    Some(bwliss_shell::prefs_schema::PrefControl::MultiChoice { .. })
                ) {
                    let mut list: Vec<String> = self
                        .prefs
                        .extra
                        .get(key)
                        .and_then(|v| {
                            if let Some(arr) = v.as_array() {
                                Some(
                                    arr.iter()
                                        .filter_map(serde_json::Value::as_str)
                                        .map(str::to_owned)
                                        .collect(),
                                )
                            } else {
                                v.as_str().map(|s| {
                                    s.split(',')
                                        .map(str::trim)
                                        .filter(|p| !p.is_empty())
                                        .map(str::to_owned)
                                        .collect()
                                })
                            }
                        })
                        .unwrap_or_else(|| {
                            bwliss_shell::prefs_schema::extra_pages::default_choice(key)
                                .map(|s| s.split(',').map(str::to_owned).collect())
                                .unwrap_or_default()
                        });
                    if let Some(pos) = list.iter().position(|item| item == choice) {
                        if list.len() > 1 {
                            list.remove(pos);
                        }
                    } else {
                        list.push(choice.to_owned());
                    }
                    let json_val = serde_json::Value::Array(
                        list.into_iter().map(serde_json::Value::String).collect(),
                    );
                    self.save_look_preference(key, json_val);
                    if key == "wallTransitions" {
                        let mut cfg = bwliss_wallpaper::load_config();
                        let sel = bwliss_wallpaper::resolve_prefs_transition_selection(
                            &self.prefs.extra,
                        );
                        cfg.set_selection(&sel);
                        let _ = bwliss_wallpaper::save_config(&cfg);
                    }
                    return;
                }
                if self.choose_refresh_rate(key, choice) {
                    return;
                }
                let mut prefs = self.prefs_to_edit();
                if bwliss_shell::shell_prefs::apply_derived_choice(
                    &self.look, &mut prefs, key, choice,
                ) {
                    self.save_preferences_direct(prefs);
                    return;
                }
                if key == "dockHideMode" {
                    let (auto_hide, dynamic_hide) = match choice {
                        "always" => (true, false),
                        "dynamic" => (true, true),
                        _ => (false, false),
                    };
                    let mut prefs = self.prefs_to_edit();
                    prefs.extra.insert(
                        "dockAutoHide".to_owned(),
                        serde_json::Value::Bool(auto_hide),
                    );
                    prefs.extra.insert(
                        "dockDynamicHide".to_owned(),
                        serde_json::Value::Bool(dynamic_hide),
                    );
                    if let Err(err) = prefs.save() {
                        atomical::log_error!("Bwliss: could not save dock hide mode: {err}");
                        return;
                    }
                    self.prefs = prefs;
                    self.refresh_prefs_after_save();
                    let next_look = LookConfig::load_with_extra(&self.prefs.extra);
                    self.apply_look_config(next_look);
                    self.dirty_settings = true;
                    return;
                }
                let current = bwliss_shell::shell_prefs::current_choice_with(
                    &self.look,
                    &self.prefs.extra,
                    key,
                );
                if key == "glassAmount" {
                    if let Ok(value) = choice.parse() {
                        self.save_look_preference(
                            key,
                            bwliss_shell::prefs_schema::number_value(value),
                        );
                    }
                } else if matches!(key, "recordCountdown" | "recordFps") {

                    if let Ok(value) = choice.parse::<i64>() {
                        if current.as_deref() != Some(choice) {
                            self.save_look_preference(key, serde_json::Value::from(value));
                        }
                    }
                } else if current.as_deref() != Some(choice) {
                    self.save_look_preference(key, serde_json::Value::String(choice.to_owned()));
                }
            }
            SettingsHit::PrefFontTrigger(key) => {
                if self.font_dropdown_open_key() == Some(key) {
                    self.close_font_dropdown(true);
                } else {
                    self.open_font_dropdown(key);
                }
            }
            SettingsHit::PrefFontSearch(_) => {

                if let Some(settings) = self.settings.as_mut() {
                    settings.search_focus = false;
                }
                self.dirty_settings = true;
            }
            SettingsHit::PrefFontScrollbar(_) => {}
            SettingsHit::PrefFontChoice(key, family) => {
                self.choose_font_family(key, family);
            }
            SettingsHit::PrefAction(bwliss_shell::shell_prefs::BAR_ARRANGE_KEY) => {
                self.arrange_bar_on_screen();
            }
            SettingsHit::PrefAction("chooseOutlineColor") => self.open_settings_colour(true),
            SettingsHit::PrefAction("chooseIndicatorColor") => {
                self.open_settings_indicator_colour()
            }
            SettingsHit::PrefAction("chooseThemeColor") => self.open_settings_colour(false),
            SettingsHit::PrefAction("chooseWallpaperFolder") => {
                if let Ok(out) = ProcessCommand::new("bwliss-files")
                    .args(["--chooser", "--directory"])
                    .stdin(Stdio::null())
                    .output()
                {
                    if out.status.success() {
                        let picked = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                        if !picked.is_empty() && std::path::Path::new(&picked).is_dir() {
                            let mut prefs = self.prefs_to_edit();
                            prefs.extra.insert(
                                "wallpaperFolder".to_owned(),
                                serde_json::Value::String(picked),
                            );
                            self.save_preferences_direct(prefs);
                            self.spawn_launcher_wallpapers();
                            self.dirty_settings = true;
                        }
                    }
                }
            }
            SettingsHit::MatugenInstall => {
                match bwliss_shell::matugen::install_bwliss_templates() {
                    Ok(_) => atomical::log_prod!("Bwliss: installed Matugen templates"),
                    Err(err) => atomical::log_error!("Bwliss: Matugen install failed: {err}"),
                }
                self.dirty_settings = true;
            }
            SettingsHit::UserSelect(uid) => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.users_selected_uid = Some(uid);
                    settings.users_status = None;
                }
                self.dirty_settings = true;
            }
            SettingsHit::UserChangePhoto => {
                let picked = std::process::Command::new("zenity")
                    .args([
                        "--file-selection",
                        "--title=Choose profile picture",
                        "--file-filter=Images | *.png *.jpg *.jpeg *.webp",
                    ])
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                    .filter(|s| !s.is_empty());
                if let Some(path) = picked {
                    let uid_target = self.settings.as_ref().and_then(|s| {
                        let snap = s.users_snapshot.as_ref()?;
                        s.users_selected_uid
                            .and_then(|uid| snap.users.iter().find(|u| u.uid == uid))
                            .or_else(|| snap.users.iter().find(|u| u.is_me))
                            .map(|u| (u.uid, u.is_me))
                    });
                    let result = match uid_target {
                        Some((_, true)) | None => {
                            configure_system::users::set_self_avatar(Path::new(&path))
                                .map(|_| "Photo updated.".to_owned())
                        }
                        Some((uid, false)) => configure_system::users::apply_user_patch(
                            uid,
                            &configure_system::users::UserPatch {
                                avatar: Some(path),
                                ..Default::default()
                            },
                        )
                        .map(|_| "Photo updated.".to_owned()),
                    };
                    if result.is_ok() {
                        self.user_avatar = load_user_avatar();
                        if let Some(screen) = self.lockscreen.as_mut() {
                            screen.avatar_art = self.user_avatar.clone();
                        }
                    }
                    if let Some(settings) = self.settings.as_mut() {
                        settings.users_snapshot = configure_system::users::snapshot().ok();
                        settings.users_status = Some(match result {
                            Ok(msg) => (msg, false),
                            Err(err) => (err, true),
                        });
                    }
                    self.dirty_settings = true;
                }
            }
            SettingsHit::UserRemovePhoto => {
                let uid_target = self.settings.as_ref().and_then(|s| {
                    let snap = s.users_snapshot.as_ref()?;
                    s.users_selected_uid
                        .and_then(|uid| snap.users.iter().find(|u| u.uid == uid))
                        .or_else(|| snap.users.iter().find(|u| u.is_me))
                        .map(|u| (u.uid, u.is_me))
                });
                let result = match uid_target {
                    Some((_, true)) | None => configure_system::users::clear_self_avatar()
                        .map(|_| "Photo removed.".to_owned()),
                    Some((uid, false)) => configure_system::users::apply_user_patch(
                        uid,
                        &configure_system::users::UserPatch {
                            avatar: Some(String::new()),
                            ..Default::default()
                        },
                    )
                    .map(|_| "Photo removed.".to_owned()),
                };
                if result.is_ok() {
                    self.user_avatar = None;
                    if let Some(screen) = self.lockscreen.as_mut() {
                        screen.avatar_art = None;
                    }
                }
                if let Some(settings) = self.settings.as_mut() {
                    settings.users_snapshot = configure_system::users::snapshot().ok();
                    settings.users_status = Some(match result {
                        Ok(msg) => (msg, false),
                        Err(err) => (err, true),
                    });
                }
                self.dirty_settings = true;
            }
            SettingsHit::UserSetAdmin(make_admin) => {
                let uid = self.settings.as_ref().and_then(|s| {
                    let snap = s.users_snapshot.as_ref()?;
                    s.users_selected_uid
                        .and_then(|id| snap.users.iter().find(|u| u.uid == id))
                        .or_else(|| snap.users.iter().find(|u| u.is_me))
                        .map(|u| u.uid)
                });
                if let Some(uid) = uid {
                    let kind = if make_admin {
                        configure_system::users::AccountType::Admin
                    } else {
                        configure_system::users::AccountType::Standard
                    };
                    let res = configure_system::users::apply_user_patch(
                        uid,
                        &configure_system::users::UserPatch {
                            account_type: Some(kind),
                            ..Default::default()
                        },
                    );
                    if let Some(settings) = self.settings.as_mut() {
                        settings.users_snapshot = configure_system::users::snapshot().ok();
                        settings.users_status = Some(match res {
                            Ok(()) => (
                                if make_admin {
                                    "Account set to Administrator.".to_owned()
                                } else {
                                    "Account set to Standard.".to_owned()
                                },
                                false,
                            ),
                            Err(err) => (err, true),
                        });
                    }
                    self.dirty_settings = true;
                }
            }
            SettingsHit::UserSetShell(idx) => {
                let target = self.settings.as_ref().and_then(|s| {
                    let snap = s.users_snapshot.as_ref()?;
                    let shell = snap.shells.get(idx)?.clone();
                    let uid = s
                        .users_selected_uid
                        .and_then(|id| snap.users.iter().find(|u| u.uid == id))
                        .or_else(|| snap.users.iter().find(|u| u.is_me))
                        .map(|u| u.uid)?;
                    Some((uid, shell))
                });
                if let Some((uid, shell)) = target {
                    let res = configure_system::users::apply_user_patch(
                        uid,
                        &configure_system::users::UserPatch {
                            shell: Some(shell.clone()),
                            ..Default::default()
                        },
                    );
                    if let Some(settings) = self.settings.as_mut() {
                        settings.users_snapshot = configure_system::users::snapshot().ok();
                        settings.users_status = Some(match res {
                            Ok(()) => (format!("Login shell set to {shell}."), false),
                            Err(err) => (err, true),
                        });
                    }
                    self.dirty_settings = true;
                }
            }
            SettingsHit::MatugenRegenerate => {
                let extra = self.prefs.extra.clone();
                let wp = self
                    .wallpaper
                    .snapshot()
                    .current
                    .clone()
                    .filter(|p| p.is_file())
                    .or_else(|| {
                        let dir = extra
                            .get("wallpaperFolder")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("");
                        bwliss_shell::defaults::list_onboarding_wallpapers(dir)
                            .into_iter()
                            .next()
                    });
                if let Some(wallpaper) = wp {
                    let mode = extra
                        .get("colorMode")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("dark")
                        .to_owned();
                    let scheme = extra
                        .get("matugenScheme")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("scheme-tonal-spot")
                        .to_owned();
                    let contrast = extra
                        .get("matugenContrast")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(0.0);
                    let src_idx = extra
                        .get("matugenSourceIndex")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0);
                    let mut prefs = self.prefs_to_edit();
                    prefs.extra.insert("themeId".to_owned(), "matugen".into());
                    prefs
                        .extra
                        .insert("palettePreset".to_owned(), "matugen".into());
                    self.save_preferences_direct(prefs);
                    queue_palette_job(Box::new(move || {
                        if let Err(err) = bwliss_shell::matugen::generate_for_wallpaper(
                            &wallpaper, &mode, &scheme, contrast, src_idx,
                        ) {
                            atomical::log_error!("Bwliss: matugen generation failed: {err}");
                        }
                    }));
                }
                self.dirty_settings = true;
            }
            SettingsHit::HealthRerun => {
                self.spawn_settings_health(None);
            }
            SettingsHit::HealthFix(fix) => {
                self.spawn_settings_health(Some(fix));
            }
            SettingsHit::ReopenOnboarding => {
                self.close_settings();
                self.reopen_onboarding();
            }
            SettingsHit::PrefAction("chooseTimeZone") => self.open_timezone_picker(),
            SettingsHit::PrefAction("openControlCentreStudio") => {
                self.close_settings();
                self.open_control_centre_studio();
            }
            SettingsHit::PrefAction(key) => {
                if action_confirmed {

                    if key == "envReRead" {
                        self.reset_environment_and_adopt();
                    } else if key == "unpinAllCaptures" {
                        self.pin_board.clear();
                        self.persist_pin_board();
                        self.dirty_pins = true;
                    }
                } else if let Some(settings) = self.settings.as_mut() {
                    settings.armed_action = Some((key, Instant::now()));
                }
                self.dirty_settings = true;
            }
            SettingsHit::CompositorKind(hyprland) => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.hyprland_tab = hyprland;
                }
                self.save_look_preference(
                    "compositorHyprlandTab",
                    serde_json::Value::Bool(hyprland),
                );
                self.dirty_settings = true;
            }
            SettingsHit::ToggleRail => {
                let collapsed = if let Some(settings) = self.settings.as_mut() {
                    settings.sidebar_collapsed = !settings.sidebar_collapsed;
                    settings.sidebar_collapsed
                } else {
                    false
                };
                self.save_look_preference(
                    "settingsSidebarCollapsed",
                    serde_json::Value::Bool(collapsed),
                );
                self.dirty_settings = true;
            }
            SettingsHit::SearchFocus => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.search_focus = true;
                }
                self.reset_caret_blink();
                if self.page != SettingsPage::Search {
                    self.change_page(SettingsPage::Search);
                    if let Some(settings) = self.settings.as_mut() {
                        settings.search_focus = true;
                    }
                }
                self.dirty_settings = true;
            }
            SettingsHit::SearchResult(page, key) => {
                self.change_page(page);
                self.open_settings_section_for(key);
                if let Some(model) = self.settings_model_for(None, None, String::new()) {
                    if let Some(scroll) =
                        crate::render::paint::settings_reveal_scroll(&model, page, key)
                    {
                        if let Some(settings) = self.settings.as_mut() {
                            settings.scroll = scroll;
                            settings.scroll_target = scroll;
                        }
                    }
                }
                self.dirty_settings = true;
            }
            SettingsHit::SectionToggle(index) => {
                let old_y = self.settings_section_y(index);
                self.close_font_dropdown(false);
                let was_open = self
                    .settings
                    .as_ref()
                    .is_some_and(|s| s.expanded_sections.contains(&index));
                if let Some(settings) = self.settings.as_mut() {
                    if let Some(pos) = settings
                        .expanded_sections
                        .iter()
                        .position(|i| *i == index)
                    {
                        settings.expanded_sections.remove(pos);
                    } else {
                        settings.expanded_sections.push(index);
                    }
                    settings.open_section = if settings.open_section == Some(index) {
                        None
                    } else {
                        Some(index)
                    };
                }
                if let (Some(old_y), Some(new_y)) = (old_y, self.settings_section_y(index)) {
                    if let Some(settings) = self.settings.as_mut() {
                        let scroll = (settings.scroll + new_y - old_y).max(0.0);
                        settings.scroll = scroll;
                        settings.scroll_target = scroll;
                    }
                }

                if !was_open {
                    if let Some(model) = self.settings_model_for(None, None, String::new()) {
                        let layout = crate::render::paint::with_pref_layout(
                            crate::render::paint::settings_layout_for(
                                &model,
                                model.height.max(900.0),
                                model.page,
                            ),
                            &model,
                        );
                        let pane = layout.pane;
                        if let Some((_, header)) =
                            layout.pref_sections.iter().find(|(i, _)| *i == index)
                        {
                            let peek_h = 180.0_f32;
                            if let Some(settings) = self.settings.as_mut() {
                                let desired_bottom = header.bottom() + peek_h;
                                let visible_bottom = settings.scroll + pane.bottom();
                                if desired_bottom > visible_bottom {
                                    let target = (desired_bottom - pane.bottom()).max(0.0);
                                    settings.scroll_target = target;
                                    settings.scroll_limit = settings.scroll_limit.max(target);
                                }
                            }
                        }
                    }
                }
                self.dirty_settings = true;
            }
            SettingsHit::BarWidgetOpen(index) => {
                self.close_font_dropdown(false);
                let reduced = self.motion.reduced;
                if let Some(settings) = self.settings.as_mut() {
                    if settings.bar_widget.is_none() {
                        settings.bar_overview_scroll = settings.scroll;
                    }
                    settings.bar_widget = Some(index);
                    settings.bar_widget_slides.reduced_motion = reduced;
                    settings.bar_widget_slides.set_page(1);
                    settings.scroll = 0.0;
                    settings.scroll_target = 0.0;
                }
                self.dirty_settings = true;
            }
            SettingsHit::BarWidgetBack => {
                self.close_font_dropdown(false);
                let reduced = self.motion.reduced;
                if let Some(settings) = self.settings.as_mut() {
                    settings.bar_widget_slides.reduced_motion = reduced;
                    settings.bar_widget_slides.set_page(0);
                    if reduced || !settings.bar_widget_slides.is_animating() {
                        settings.bar_widget = None;
                        settings.scroll = settings.bar_overview_scroll;
                        settings.scroll_target = settings.bar_overview_scroll;
                    }
                }
                self.dirty_settings = true;
            }
            SettingsHit::SectionJump(index) => {
                self.close_font_dropdown(false);
                if let Some(settings) = self.settings.as_mut() {
                    if !settings.expanded_sections.contains(&index) {
                        settings.expanded_sections.push(index);
                    }
                }
                if let Some(target_y) = self.settings_section_y(index) {
                    if let Some(settings) = self.settings.as_mut() {
                        let target = (target_y - crate::render::paint::PANE_INSET - 74.0)
                            .clamp(0.0, settings.scroll_limit.max(target_y));
                        settings.scroll_target = target;
                    }
                }
                self.dirty_settings = true;
            }
            SettingsHit::ResetPage(page) => {
                let _ = reset_confirmed;
                self.open_reset_modal(page);
            }
            SettingsHit::ResetPref(key) => {
                let mut prefs = self.prefs_to_edit();
                if bwliss_shell::prefs_schema::reset_preference(&mut prefs, key) {
                    let palette_key = matches!(
                        key,
                        "matugenScheme"
                            | "matugenContrast"
                            | "matugenSourceImage"
                            | "matugenSourceIndex"
                            | "themeColour"
                            | "colorMode"
                            | "autoColorMode"
                            | "themeId"
                            | "palettePreset"
                            | "paletteHue"
                            | "paletteSaturation"
                    );
                    self.save_preferences_direct(prefs);
                    if palette_key {
                        self.spawn_palette_regeneration(key);
                    }
                    self.dirty_settings = true;
                }
            }
            SettingsHit::PaneScrollbar | SettingsHit::RailScrollbar => {}
            SettingsHit::TextMenuItem(index) => self.activate_text_menu_item(index),
            SettingsHit::KeybindsToggle
            | SettingsHit::KeybindsAdd
            | SettingsHit::KeybindsReset
            | SettingsHit::KeybindsFilterInput
            | SettingsHit::KeybindsFilterClear
            | SettingsHit::KeybindsCategoryFilter(_)
            | SettingsHit::KeybindsRowToggle(_)
            | SettingsHit::KeybindsRowCapture(_)
            | SettingsHit::KeybindsRowEdit(_)
            | SettingsHit::KeybindsRowDelete(_)
            | SettingsHit::KeybindsDraftCapture
            | SettingsHit::KeybindsDraftCategory(_)
            | SettingsHit::KeybindsDraftPreset(_)
            | SettingsHit::KeybindsDraftCommandInput
            | SettingsHit::KeybindsDraftLabelInput
            | SettingsHit::KeybindsDraftSave
            | SettingsHit::KeybindsDraftCancel
            | SettingsHit::KeybindsDraftDelete => {}
        }
    }

    pub(super) fn save_look_preference(&mut self, key: &'static str, value: serde_json::Value) {
        let mut prefs = self.prefs_to_edit();
        prefs.extra.insert(key.to_owned(), value.clone());
        if let Err(err) = prefs.save() {
            atomical::log_error!("Bwliss: could not save preference {key}: {err}");
            return;
        }
        self.record_surface_preferences(&prefs);
        self.prefs = prefs;
        self.sync_surface_edit_history();
        self.mark_widgets_dirty();
        self.refresh_prefs_after_save();
        let next_look = LookConfig::load_with_extra(&self.prefs.extra);
        self.apply_look_config(next_look);
        self.apply_saved_preference_effect(key, &value);
        self.apply_kit_preferences(false);
        self.dirty_settings = true;
    }

    pub(super) fn apply_kit_preferences(&mut self, force_reload: bool) {
        if !part::owns(Part::Settings) {
            return;
        }
        let Some(home) = env_fonts::home_dir() else {
            return;
        };
        let palette = self
            .theme
            .with_accent_punch(self.look.accent_punch)
            .with_surface_tint_and_darkness(self.look.surface_tint, self.look.surface_darkness);
        match configure_system::kit_apply::apply_compositor_preferences(
            &home,
            &self.prefs.extra,
            &self.look,
            &palette,
            force_reload,
        ) {
            Ok(result) => {
                if result.overrides_changed
                    || result.titlebar_changed
                    || result.config_changed
                    || result.context_menus_changed
                    || result.wallpaper_transition_changed
                {
                    atomical::log_prod!(
                        "Bwliss: settings applied (kit={}, titlebar={}, config={}, menus={}, transition={})",
                        result.overrides_changed,
                        result.titlebar_changed,
                        result.config_changed,
                        result.context_menus_changed,
                        result.wallpaper_transition_changed
                    );
                }
                if result.needs_reload {
                    self.dispatch_kit_config_reload();
                }
            }
            Err(err) => atomical::log_error!("Bwliss: could not apply compositor settings: {err}"),
        }
    }

    fn dispatch_kit_config_reload(&mut self) {
        if self.send_shm_command(atomical::ShmCommand::reload_config()) {
            return;
        }
        let _ = atomical::spawn_named("bwliss-kit-reload".to_owned(), || {
            if let Ok(kit) = bwliss_shell::kit::Kit::from_env() {
                if let Err(err) = kit.reload_config() {
                    atomical::log_error!("Bwliss: Kit config reload request failed: {err}");
                }
            }
        });
    }

    pub(super) fn refresh_palette_if_changed(&mut self) -> bool {
        let palette = self.theme.refresh();
        if palette == self.theme {
            return false;
        }
        self.theme = palette;
        self.motion.start_theme(
            palette
                .with_accent_punch(self.look.accent_punch)
                .with_surface_tint_and_darkness(self.look.surface_tint, self.look.surface_darkness),
        );
        self.invalidate_notify_ui();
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
        if self.media_dialog.is_some() {
            self.dirty_media_dialog = true;
        }
        if self.control_centre.is_some() {
            self.dirty_control_centre = true;
        }
        if self.screenshot.is_some() {
            self.dirty_screenshot = true;
        }
        self.mark_widgets_dirty();
        self.apply_kit_preferences(true);
        true
    }

    pub(super) fn refresh_icon_theme(&mut self) {
        self.icons = IconCache::new(env_fonts::preferred_icon_themes(&self.prefs.extra));
        self.dock_icons.clear();
        self.sync_dock_icons();
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.set_desktop_icon_theme(
                self.prefs
                    .extra
                    .get("envIconTheme")
                    .and_then(serde_json::Value::as_str),
            );
        }
        self.mark_widgets_dirty();
        self.dirty_dock = true;
        self.dirty_bar = true;
        self.dirty_launcher = true;
        self.dirty_notifications = true;
        self.dirty_tray = true;
        self.dirty_widgets = true;
        self.dirty_settings = true;
    }

    pub(super) fn apply_saved_preference_effect(&mut self, key: &str, value: &serde_json::Value) {
        match key {
            "widgetsEnabled" | "widgetsSnap" | "widgetsPinAll" | "widgetsHideFullscreen" => {
                self.sync_widget_behaviors();
                self.sync_widget_surface_mode();
                self.mark_widgets_dirty();
            }
            "mediaArtTint" => {
                self.sync_widget_status();
                self.mark_widgets_dirty();
                if self.media_dialog.is_some() {
                    self.dirty_media_dialog = true;
                }
                if self.control_centre.is_some() {
                    self.dirty_control_centre = true;
                }
            }
            "gpsEnabled" => {
                let location = WeatherLocation::from_prefs_extra(&self.prefs.extra);
                self.weather_fetcher.request(&location);
                self.dirty_bar = true;
                if self.control_centre.is_some() {
                    self.dirty_control_centre = true;
                }
            }
            "weatherCity" => {
                if let Some(city) = value.as_str() {
                    if let Some((lat, lon, label)) =
                        configure_system::prefs_schema::weather_city_coords(city)
                    {
                        self.prefs
                            .extra
                            .insert("locationLat".to_owned(), serde_json::Value::from(lat));
                        self.prefs
                            .extra
                            .insert("locationLon".to_owned(), serde_json::Value::from(lon));
                        self.prefs
                            .extra
                            .insert("locationLabel".to_owned(), serde_json::Value::from(label));
                        let _ = self.prefs.save();
                        let location = WeatherLocation::from_prefs_extra(&self.prefs.extra);
                        self.weather_fetcher.request(&location);
                        self.dirty_bar = true;
                        if self.control_centre.is_some() {
                            self.dirty_control_centre = true;
                        }
                    }
                }
            }
            "bluetoothEnabled" => {
                if let Some(enabled) = value.as_bool() {
                    let _ = status::send_radio_command(status::RadioCommand::Bluetooth(enabled));
                }
            }
            "networkWifi" => {
                if let Some(enabled) = value.as_bool() {
                    let _ = status::send_radio_command(status::RadioCommand::Wifi(enabled));
                }
            }
            "powerProfile" => {
                if let Some(profile) = value.as_str().map(str::to_owned) {
                    if matches!(profile.as_str(), "power-saver" | "balanced" | "performance") {
                        let _ = atomical::spawn_named("bwliss-power-profile".to_owned(), move || {
                                let _ = ProcessCommand::new("powerprofilesctl")
                                    .args(["set", profile.as_str()])
                                    .stdin(Stdio::null())
                                    .stdout(Stdio::null())
                                    .stderr(Stdio::null())
                                    .status();
                            });
                    }
                }
            }

            "envIconTheme" => {
                self.refresh_icon_theme();
                if let Some(theme) = value.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    let theme = theme.to_owned();
                    let _ = atomical::spawn_named("bwliss-icon-theme".to_owned(), move || {
                        if let Some(home) = env_fonts::home_dir() {
                            let _ = env_fonts::apply_explicit_icon_theme_real(&theme, &home);
                        }
                    });
                }
            }
            "dockIconSupersample" => {
                let enabled = value.as_bool().unwrap_or(true);
                self.renderer.set_image_supersample(enabled);
                self.dirty_dock = true;
                self.dirty_bar = true;
                self.dirty_launcher = true;
                self.dirty_widgets = true;
            }
            "envCursorTheme" | "cursorSize" => {
                let theme = self
                    .prefs
                    .extra
                    .get("envCursorTheme")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let size = self
                    .prefs
                    .extra
                    .get("cursorSize")
                    .and_then(serde_json::Value::as_f64)
                    .map(|v| v.round().clamp(8.0, 128.0) as u32);
                if let Some(theme) = theme {
                    let _ = atomical::spawn_named("bwliss-cursor-theme".to_owned(), move || {
                        if let Some(home) = env_fonts::home_dir() {
                            let _ = env_fonts::apply_explicit_cursor_theme_real(&theme, size, &home);
                        }
                    });
                }
            }
            "fontFamily"
            | "envAppFont"
            | "envAppFontSize"
            | "envFontSync"
            | "envDocumentFont"
            | "envDocumentFontSize"
            | "envMonoFont"
            | "envMonoFontSize"
            | "envApplyGtk"
            | "envApplyQt"
            | "envThemeMode" => {
                spawn_env_font_apply(&self.look, &self.prefs.extra);

                if key == "envFontSync" && value.as_bool() == Some(true) {
                    if let Some(settings) = self.settings.as_mut() {
                        if settings.font_focus_key == Some("envAppFont") {
                            settings.font_focus_key = None;
                        }
                    }
                }
            }
            "audioVolume" => {
                if let Some(volume) = value.as_f64().filter(|v| v.is_finite()) {
                    let pct = volume.round().clamp(0.0, 100.0) as u8;
                    let level = format!("{:.2}", (volume / 100.0).clamp(0.0, 1.0));
                    let _ = atomical::spawn_named("bwliss-audio-volume".to_owned(), move || {
                            let _ = ProcessCommand::new("wpctl")
                                .args(["set-volume", "@DEFAULT_AUDIO_SINK@", level.as_str()])
                                .stdin(Stdio::null())
                                .stdout(Stdio::null())
                                .stderr(Stdio::null())
                                .status();

                            let pct_arg = format!("{pct}%");
                            let _ = ProcessCommand::new("pactl")
                                .args(["set-sink-volume", "easyeffects_sink", pct_arg.as_str()])
                                .stdin(Stdio::null())
                                .stdout(Stdio::null())
                                .stderr(Stdio::null())
                                .status();
                        });
                }
            }
            "matugenScheme" | "matugenContrast" | "matugenSourceImage" | "matugenSourceIndex"
            | "themeColour" | "colorMode" | "autoColorMode" | "themeId" | "palettePreset"
            | "paletteHue" | "paletteSaturation" => {

                if key == "themeId" {
                    if let Some(id) = value.as_str() {
                        self.mirror_colour_source(id);
                    }
                } else if key == "palettePreset" {
                    if let Some(id) = value.as_str() {
                        let theme_id = bwliss_shell::prefs_schema::theme_id_for_palette_preset(id);
                        self.mirror_colour_source(theme_id);
                    }
                } else if matches!(key, "paletteHue" | "paletteSaturation") {
                    self.sync_theme_colour_from_hsl();
                }
                self.spawn_palette_regeneration(key);

                if matches!(key, "colorMode" | "autoColorMode") {
                    spawn_env_font_apply(&self.look, &self.prefs.extra);
                }
            }
            _ if key.starts_with("shot")
                || key.starts_with("record")
                || key.starts_with("capture") =>
            {
                self.screenshot_settings = screenshot::CaptureSettings::from_prefs_json(
                    &serde_json::to_vec(&serde_json::Value::Object(self.prefs.extra.clone()))
                        .unwrap_or_default(),
                );
            }
            _ => {}
        }
        if key.starts_with("idle") {
            self.idle.config = IdleConfig::load(&self.prefs.extra);
            self.sync_idle_notifications();
        }
    }

    fn mirror_colour_source(&mut self, theme_id: &str) {
        let mut prefs = self.prefs_to_edit();
        prefs.extra.insert(
            "themeId".to_owned(),
            serde_json::Value::String(theme_id.to_owned()),
        );
        prefs.extra.insert(
            "palettePreset".to_owned(),
            serde_json::Value::String(
                bwliss_shell::prefs_schema::palette_preset_for_theme_id(theme_id).to_owned(),
            ),
        );
        if theme_id == "custom" && !prefs.extra.contains_key("paletteHue") {
            if let Some(hex) = prefs
                .extra
                .get("themeColour")
                .and_then(serde_json::Value::as_str)
            {
                if let Some((hue, sat)) = hex_to_hue_sat(hex) {
                    prefs
                        .extra
                        .insert("paletteHue".to_owned(), serde_json::json!(hue));
                    prefs
                        .extra
                        .insert("paletteSaturation".to_owned(), serde_json::json!(sat));
                }
            }
        }
        if let Err(err) = prefs.save() {
            atomical::log_error!("Bwliss: could not save colour source mirror: {err}");
            return;
        }
        self.prefs = prefs;
        self.refresh_prefs_after_save();
    }

    fn sync_theme_colour_from_hsl(&mut self) {
        let number = |name: &str, default: f64| -> f64 {
            self.prefs
                .extra
                .get(name)
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(default)
        };
        let hue = number("paletteHue", 250.0).clamp(0.0, 360.0);
        let sat = number("paletteSaturation", 60.0).clamp(0.0, 100.0);
        let [r, g, b] =
            glint::desktop_widgets::rgb_of_hsl((hue / 360.0) as f32, (sat / 100.0) as f32, 0.5);
        let hex = format!("#{r:02x}{g:02x}{b:02x}");
        let mut prefs = self.prefs_to_edit();
        prefs
            .extra
            .insert("themeColour".to_owned(), serde_json::Value::String(hex));
        if let Err(err) = prefs.save() {
            atomical::log_error!("Bwliss: could not save custom colour seed: {err}");
            return;
        }
        self.prefs = prefs;
        self.refresh_prefs_after_save();
    }

    pub(super) fn spawn_palette_regeneration(&self, _key: &str) {
        let Some(home) = env_fonts::home_dir() else {
            return;
        };
        let extra = self.prefs.extra.clone();
        let text = |name: &str, default: &str| -> String {
            extra
                .get(name)
                .and_then(serde_json::Value::as_str)
                .unwrap_or(default)
                .to_owned()
        };
        let number = |name: &str, default: f64| -> f64 {
            extra
                .get(name)
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(default)
        };
        let follow_wallpaper = extra
            .get("autoColorMode")
            .and_then(serde_json::Value::as_bool)
            == Some(true);
        let mode = if follow_wallpaper {
            "auto".to_owned()
        } else {
            match text("colorMode", "dark").as_str() {
                "light" => "light",
                "auto" => "auto",
                _ => "dark",
            }
            .to_owned()
        };
        let scheme = text("matugenScheme", "scheme-tonal-spot");
        let contrast = number("matugenContrast", 0.0);
        let source_image = text("matugenSourceImage", "");
        let source_index = number("matugenSourceIndex", 0.0).round() as i64;
        let theme_colour = text("themeColour", "#6750A4");

        let theme_id = text("themeId", "matugen");
        queue_palette_job(Box::new(move || {
            let lucid = home.join(".config/lucid");
            let target = match theme_id.as_str() {
                "matugen" => "matugen",
                "pywal" => "pywal",
                "custom" | "your-colour" => "colour",
                other
                    if matches!(
                        other,
                        "catppuccin-mocha" | "gruvbox" | "nord" | "tokyo-night"
                    ) =>
                {
                    other
                }
                _ => return,
            };
            let cache = home.join(".cache");
            let set_mode = lucid.join("set-mode.sh");
            if !set_mode.is_file() {
                atomical::log_error!("Bwliss: palette regeneration needs {}", set_mode.display());
                return;
            }
            if let Err(err) = fs::create_dir_all(&cache)
                .and_then(|()| fs::write(cache.join("current_theme"), target))
            {
                atomical::log_error!("Bwliss: could not set colour source: {err}");
                return;
            }
            Self::mirror_lucid_palette_prefs(
                &home,
                &scheme,
                contrast,
                &source_image,
                source_index,
                &theme_colour,
                &mode,
            );
            let renderer = lucid.join("render-templates.sh");
            if target == "matugen" && renderer.is_file() {

                if let Err(err) = apply_wallpaper_palette(
                    &cache,
                    &lucid,
                    &mode,
                    &scheme,
                    contrast,
                    &source_image,
                    source_index,
                ) {
                    atomical::log_error!("Bwliss: Matugen could not apply: {err}");
                }
                return;
            }
            match ProcessCommand::new(set_mode)
                .arg(&mode)
                .env("LUCID_MATUGEN_SCHEME", &scheme)
                .env("LUCID_MATUGEN_CONTRAST", contrast.to_string())
                .env("LUCID_MATUGEN_SOURCE_IMAGE", &source_image)
                .env("LUCID_MATUGEN_SOURCE_INDEX", source_index.to_string())
                .env("LUCID_THEME_COLOUR", &theme_colour)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .status()
            {
                Ok(status) if status.success() => {}
                Ok(status) => atomical::log_error!("Bwliss: {target} palette regeneration failed ({status})"),
                Err(err) => atomical::log_error!("Bwliss: could not start palette regeneration: {err}"),
            }
        }));
    }

    fn mirror_lucid_palette_prefs(
        home: &Path,
        scheme: &str,
        contrast: f64,
        source_image: &str,
        source_index: i64,
        theme_colour: &str,
        mode: &str,
    ) {
        let path = home.join(".config/quickshell/lucidprefs/prefs.json");
        let Ok(meta) = fs::metadata(&path) else {
            return;
        };
        if !meta.is_file() || meta.len() > 1024 * 1024 {
            return;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            return;
        };
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else {
            return;
        };
        let Some(object) = value.as_object_mut() else {
            return;
        };
        object.insert("matugenScheme".to_owned(), scheme.into());
        object.insert("matugenContrast".to_owned(), serde_json::json!(contrast));
        object.insert("matugenSourceImage".to_owned(), source_image.into());
        object.insert(
            "matugenSourceIndex".to_owned(),
            serde_json::json!(source_index),
        );
        object.insert("themeColour".to_owned(), theme_colour.into());
        object.insert("colorMode".to_owned(), mode.into());
        if let Ok(next) = serde_json::to_string_pretty(&value) {
            if next != text {
                if let Err(err) = fs::write(&path, next) {
                    atomical::log_error!(
                        "Bwliss: could not mirror palette prefs to {}: {err}",
                        path.display()
                    );
                }
            }
        }
    }

    pub(super) fn save_notification_setting(
        &mut self,
        setting: crate::render::paint::NotificationSetting,
        value: serde_json::Value,
    ) {
        let mut prefs = self.prefs_to_edit();
        prefs.extra.insert(setting.key().to_owned(), value);
        if let Err(err) = prefs.save() {
            atomical::log_error!("Bwliss: could not save notification settings: {err}");
            return;
        }
        self.prefs = prefs;
        self.refresh_prefs_after_save();
        self.apply_notification_preferences();
        self.dirty_settings = true;
    }

    pub(super) fn refresh_prefs_after_save(&mut self) {
        match Preferences::load() {
            Ok(loaded) => self.prefs = loaded,
            Err(err) => {
                atomical::log_error!("Bwliss: could not reload preferences after save: {err}");
                self.prefs.logo_color_baseline = self.prefs.logo_color;
            }
        }
        self.prefs_stamp = preferences_file_stamp();
        self.apply_notification_preferences();
        self.idle.config = IdleConfig::load(&self.prefs.extra);
        self.sync_screen_tint();
        self.sync_control_centre_night_light();

        self.screenshot_settings = screenshot::CaptureSettings::from_prefs_json(
            &serde_json::to_vec(&serde_json::Value::Object(self.prefs.extra.clone()))
                .unwrap_or_default(),
        );
        self.prefs_checked.fire_now();
    }

    pub(super) fn apply_look_config(&mut self, next_look: LookConfig) {

        let next_corner_target = next_look.corner_scale;
        if corner_retarget_resets_dt(
            self.look.corner_scale,
            self.corner_target,
            next_corner_target,
        ) {

            self.corner_reset_dt = true;
        }
        self.corner_target = next_corner_target;
        let look_changed = !looks_equal_except_corner(&next_look, &self.look);
        if !look_changed {
            self.launcher_state
                .apply_preferences(&self.look, &self.prefs);
            // Shell-only keys (see `shell_prefs`) are not part of the look.
            self.dirty_bar = true;
            return;
        }
        let old_metrics = bar_surface_metrics(&self.look);
        let old_look_bar_position = self.look.bar.position.clone();
        let old_look_bar_style = self.look.bar.style.clone();
        let old_look_bar_enabled = self.look.bar.enabled;
        let old_look_bar_auto_hide = self.look.bar.auto_hide;
        let old_look_same_row = self.look.bar_dock_same_row();
        let old_anim_style = self.look.animation_style();
        self.renderer.set_font_family(&next_look.font_family);
        self.renderer.set_mono_family(&next_look.mono_font);
        self.renderer.set_type_scale(next_look.type_scale);
        self.renderer.set_image_supersample(
            self.prefs
                .extra
                .get("dockIconSupersample")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
        );

        let animated_corner = self.look.corner_scale;
        self.look = next_look;
        self.look.corner_scale = animated_corner;
        let new_anim_style = self.look.animation_style();
        if new_anim_style != old_anim_style {
            glint::motion::set_active_style(new_anim_style);
            self.motion.launcher.apply_style(new_anim_style);
        }
        let punched = self
            .theme
            .with_accent_punch(self.look.accent_punch)
            .with_surface_tint_and_darkness(self.look.surface_tint, self.look.surface_darkness);
        if punched != self.motion.theme_to {
            self.motion.start_theme(punched);
        }
        self.launcher_state
            .apply_preferences(&self.look, &self.prefs);
        self.invalidate_notify_ui();
        self.sync_dock_visibility();
        self.sync_dock_visualiser();
        let new_metrics = bar_surface_metrics(&self.look);

        let bar_reanchored = old_metrics != new_metrics
            || old_look_bar_position != self.look.bar.position
            || old_look_bar_style != self.look.bar.style
            || old_look_bar_enabled != self.look.bar.enabled
            || old_look_bar_auto_hide != self.look.bar.auto_hide
            || old_look_same_row != self.look.bar_dock_same_row();
        if bar_reanchored {
            self.apply_bar_look_state();
        }
        self.refresh_clock();
        self.dirty_bar = true;
        if self.settings_is_visible() {
            self.dirty_settings = true;
        }
        if self.launcher.is_some() {
            self.dirty_launcher = true;
        }
        if self.dock_surface.is_some() {
            self.sync_dock_icons();
            if let Some(dock) = self.dock_surface.as_ref() {
                let dock_top = self.look.shared_row_dock_on_top();
                dock.layer.set_anchor(if dock_top {
                    Anchor::TOP | Anchor::LEFT | Anchor::RIGHT
                } else {
                    Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT
                });
                dock.layer
                    .set_exclusive_zone(dock_exclusive_zone(&self.look) as i32);
                dock.layer.commit();
                self.dirty_dock = true;
            }
        }
        self.close_dock_menu();
        if self.media_dialog.is_some() {
            self.dirty_media_dialog = true;
        }
        if self.control_centre.is_some() {
            self.dirty_control_centre = true;
        }
        if self.osd.is_some() {
            self.dirty_osd = true;
        }
        if self.screenshot.is_some() {
            self.dirty_screenshot = true;
        }
        self.mark_widgets_dirty();
    }

    pub(super) fn tick_corner_scale(&mut self, dt: f32) {
        let step_dt = if self.corner_reset_dt {
            self.corner_reset_dt = false;
            0.0
        } else {
            dt
        };
        let next = step_corner_scale(
            self.look.corner_scale,
            self.corner_target,
            step_dt,
            self.look.motion_scale,
            self.motion.reduced,
        );
        if next == self.look.corner_scale {
            return;
        }
        self.look.corner_scale = next;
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
        if self.screenshot.is_some() {
            self.dirty_screenshot = true;
        }
        self.invalidate_notify_ui();
        self.mark_widgets_dirty();
    }

    pub(super) fn apply_notification_preferences(&mut self) {
        let next = NotificationPrefs::from_preferences(&self.prefs);
        if next == self.notification_prefs {
            return;
        }
        self.notification_prefs = next;
        self.notifications.apply_prefs(&self.notification_prefs);
        self.notify_snapshot = Arc::new(self.notifications.snapshot());
        self.dirty_bar = true;
        self.invalidate_notify_ui();
        self.sync_notify_surface_lifecycle();
        if self.settings_is_visible() {
            self.dirty_settings = true;
        }
    }

    pub(super) fn apply_bar_look_state(&mut self) {
        let metrics = bar_surface_metrics(&self.look);
        let height = metrics.layer_height;

        if height as u32 != self.bar.logical_h {
            self.bar.configured = false;
        }
        self.bar.logical_h = height as u32;
        self.bar.hover = None;
        self.bar.pressed = None;
        if self.look.bar.auto_hide {
            self.bar.revealed = false;
            self.bar.leave_at = None;
        }
        if self.media_dialog.is_some() {
            self.dirty_media_dialog = true;
        }
        if self.control_centre.is_some() {
            self.dirty_control_centre = true;
        }
        let bar_bottom = self.look.bar.position == "bottom";
        self.bar.layer.set_anchor(if bar_bottom {
            Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT
        } else {
            Anchor::TOP | Anchor::LEFT | Anchor::RIGHT
        });
        self.bar.layer.set_size(0, height as u32);
        if bar_bottom {
            self.bar
                .layer
                .set_margin(0, 0, metrics.top_margin as i32, 0);
        } else {
            self.bar
                .layer
                .set_margin(metrics.top_margin as i32, 0, 0, 0);
        }
        self.bar
            .layer
            .set_exclusive_zone(metrics.exclusive_zone as i32);
        if part::owns(Part::Bar) {
            self.bar.layer.commit();
        }
        self.invalidate_notify_ui();
        self.dirty_bar = true;
        self.dirty_settings = true;
    }

    pub(super) fn set_logo_color(&mut self, choice: LogoColor) {
        if self.prefs.logo_color == choice {
            return;
        }
        let previous = self.prefs.logo_color;
        self.prefs.logo_color = choice;
        if let Err(err) = self.prefs.save() {
            self.prefs.logo_color = previous;
            atomical::log_error!("Bwliss: could not save preferences: {err}");
            return;
        }
        self.refresh_prefs_after_save();
        self.dirty_bar = true;
        self.dirty_settings = true;
        atomical::log_prod!(
            "Bwliss: logo colour {} (saved)",
            self.prefs.logo_color.label()
        );
    }

    pub(super) fn cycle_logo_color(&mut self, direction: i32) {
        let all = LogoColor::ALL;
        let index = all
            .iter()
            .position(|choice| *choice == self.prefs.logo_color)
            .unwrap_or(0) as i32;
        let next = all[(index + direction).rem_euclid(all.len() as i32) as usize];
        self.set_logo_color(next);
    }

    pub(super) fn poll_keyboard_layout(&mut self) {
        if self.atomical_shm_live {
            return;
        }
        if let Some(rx) = self.keyboard_layout_rx.take() {
            match rx.try_recv() {
                Ok(layout) => {
                    if layout != self.keyboard_layout {
                        let show_osd = self.keyboard_layout.is_some();
                        self.keyboard_layout = layout.clone();
                        self.dirty_bar = true;
                        if show_osd {
                            if let Some(label) = layout.as_deref() {
                                self.show_osd(OsdModel::keyboard_layout(label));
                            }
                        }
                    }
                    self.keyboard_layout_rx = None;
                }
                Err(TryRecvError::Empty) => self.keyboard_layout_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {
                    self.keyboard_layout_rx = None;
                }
            }
        }
        if let Some(reader) = self.atomical_reader.as_ref() {
            let snap = reader.read();
            if snap.is_compositor_alive() {
                let raw = snap.kb_layout_str();
                if !raw.is_empty() {
                    let layout = Some(raw.to_owned());
                    if layout != self.keyboard_layout {
                        let show_osd = self.keyboard_layout.is_some();
                        self.keyboard_layout = layout.clone();
                        self.dirty_bar = true;
                        if show_osd {
                            if let Some(label) = layout.as_deref() {
                                self.show_osd(OsdModel::keyboard_layout(label));
                            }
                        }
                    }
                    return;
                }
            }
        }
        if self.keyboard_layout_rx.is_none() && self.keyboard_layout_checked.poll() {
            let (tx, rx) = mpsc::channel();
            if self.atomical_pool.submit_coalesced("kb-layout", false, move || {
                let _ = tx.send(query_keyboard_layout());
            }) {
                self.keyboard_layout_rx = Some(rx);
            }
        }
    }

    pub(super) fn refresh_weather(&mut self) {
        let next = WeatherInfo::load_default();
        if next != self.weather {
            self.weather = next;
            self.dirty_bar = true;
        }
    }

    pub(super) fn poll_theme_and_preferences(&mut self) {
        if self.weather_checked.poll() {

            let location = WeatherLocation::from_prefs_extra(&self.prefs.extra);
            // The others read what the bar fetched from its cache.
            if part::owns(Part::Bar) {
                self.weather_fetcher.ensure_recent(&location);
            }
            if let Some(info) = self.weather_fetcher.poll() {
                self.weather = Some(info);
                self.dirty_bar = true;
            }
            self.refresh_weather();
        }
        if self.theme_checked.poll() {
            self.refresh_palette_if_changed();
        }

        if self.prefs_checked.poll() {
            let stamp = preferences_file_stamp();
            let mut extra_changed = false;
            if stamp != self.prefs_stamp {
                match Preferences::load() {
                    Ok(mut loaded) => {
                        if let Some(home) = env_fonts::home_dir() {
                            configure_system::kit_apply::seed_live_defaults(
                                &home,
                                &mut loaded.extra,
                            );
                        }
                        let logo_changed = loaded.logo_color != self.prefs.logo_color;
                        extra_changed = loaded.extra != self.prefs.extra;
                        let previous_extra = self.prefs.extra.clone();
                        self.prefs = loaded;
                        self.prefs_stamp = stamp;
                        if extra_changed {

                            if !env_fonts::is_adopted(&self.prefs.extra) {
                                self.adopt_env_fonts_now();
                            } else if FONT_PREFERENCE_KEYS
                                .iter()
                                .any(|key| previous_extra.get(*key) != self.prefs.extra.get(*key))
                            {
                                let look = LookConfig::load_with_extra(&self.prefs.extra);
                                spawn_env_font_apply(&look, &self.prefs.extra);
                            }
                        }
                        if logo_changed {
                            self.dirty_bar = true;
                            if self.settings.is_some() {
                                self.dirty_settings = true;
                            }
                        }
                    }
                    Err(err) => {
                        self.prefs_stamp = stamp;
                        atomical::log_error!("Bwliss: preferences reload failed: {err}");
                    }
                }
            }

            let next_look = LookConfig::load_with_extra(&self.prefs.extra);
            self.apply_look_config(next_look);
            if extra_changed {
                self.idle.config = IdleConfig::load(&self.prefs.extra);
                self.sync_idle_notifications();
                self.apply_kit_preferences(false);
                self.sync_widget_status();
                self.mark_widgets_dirty();
                if self.media_dialog.is_some() {
                    self.dirty_media_dialog = true;
                }
                if self.control_centre.is_some() {
                    self.dirty_control_centre = true;
                }
                if self.settings.is_some() {
                    self.dirty_settings = true;
                }
            }
            self.apply_notification_preferences();
        }
    }

    pub(super) fn log_settings_render_error(&mut self, message: String) {
        if self.settings_render_error.as_deref() != Some(message.as_str()) {
            atomical::log_error!("Bwliss: Configure System render failed: {message}");
            self.settings_render_error = Some(message);
        }
    }

    fn spawn_settings_health(&mut self, fix: Option<bwliss_shell::health::HealthFix>) {
        let extra = self.prefs.extra.clone();
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        if settings.health_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        settings.health_rx = Some(rx);
        settings.health_loading = fix.is_none();
        settings.health_fixing = fix;
        settings.health_loaded = true;
        let _ = atomical::spawn_named("bwliss-settings-health".to_owned(), move || {
            let result = fix.map(bwliss_shell::health::apply_fix);
            let checks = bwliss_shell::health::run_all_checks(&extra);
            let _ = tx.send((fix, result, checks));
        });
        self.sync_settings_cursor_shape();
        self.dirty_settings = true;
    }

    fn poll_settings_health(&mut self) {
        let outcome = {
            let Some(settings) = self.settings.as_ref() else {
                return;
            };
            match settings.health_rx.as_ref() {
                Some(rx) => match rx.try_recv() {
                    Ok(item) => Some(Ok(item)),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(())),
                },
                None => None,
            }
        };
        let Some(outcome) = outcome else {
            return;
        };
        let mut refreshed_fonts = false;
        if let Some(settings) = self.settings.as_mut() {
            settings.health_rx = None;
            settings.health_loading = false;
            settings.health_fixing = None;
            if let Ok((fix, result, checks)) = outcome {
                if let Some(res) = result {
                    match res {
                        Ok(msg) => atomical::log_prod!("Bwliss health: {msg}"),
                        Err(err) => atomical::log_error!("Bwliss health fix failed: {err}"),
                    }
                }
                if fix == Some(bwliss_shell::health::HealthFix::RefreshFontCache) {
                    refreshed_fonts = true;
                }
                settings.health_checks = checks;
            }
        }
        if refreshed_fonts {
            let family = self.look.font_family.clone();
            self.renderer.set_font_family(&family);
        }
        self.sync_settings_cursor_shape();
        self.dirty_settings = true;
    }

    pub(super) fn render_settings(&mut self) {
        self.poll_settings_health();
        if self.page == SettingsPage::Health
            && self
                .settings
                .as_ref()
                .is_some_and(|s| s.visible && !s.health_loaded && s.health_rx.is_none())
        {
            self.spawn_settings_health(None);
        }
        let adapter = self.adapter_label();
        let model = match self.settings.as_ref() {
            Some(settings) if settings.visible && settings.configured => {
                let hover = settings.hover.clone();
                let pressed = settings.pressed.clone();
                match self.settings_model_for(hover, pressed, adapter) {
                    Some(model) => model,
                    None => return,
                }
            }
            _ => return,
        };

        let easing_hit = |hit: &Option<SettingsHit>| {
            matches!(
                hit,
                Some(SettingsHit::PrefEasing(..) | SettingsHit::PrefEasingPress(..))
            )
        };
        self.motion.settings.easing_active =
            !self.motion.reduced && (easing_hit(&model.hover) || easing_hit(&model.pressed));
        let anim = self.motion.settings.snapshot();
        let scroll = self
            .settings
            .as_ref()
            .map_or(0.0, |settings| settings.scroll);
        let (base, content, chrome, content_height, scroll_limit) =
            settings_scene_layers(&model, self.motion.theme(), &anim, &self.look, true, scroll);
        let colour = self.settings_colour_scene(model.width, model.height);
        let (reset_modal, tz_modal) = self.settings_modal_scenes(model.width, model.height);
        let active_renderer = self.settings_renderer.as_mut().unwrap_or(&mut self.renderer);
        let outcome = self.settings.as_mut().and_then(|settings| {
            settings.content_height = content_height;
            settings.scroll_limit = scroll_limit;
            settings.scroll = scroll.min(scroll_limit);
            settings.scroll_target = settings.scroll_target.clamp(0.0, scroll_limit);
            settings.target.as_mut().map(|target| {
                active_renderer.render_layers(
                    target,
                    &[&base, &content, &chrome, &colour, &reset_modal, &tz_modal],
                )
            })
        });
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_settings = false;
                self.settings_render_error = None;
                if anim.page_alpha >= 0.999 && anim.page_offset.abs() < 0.1 {
                    if let Some(settings) = self.settings.as_mut() {
                        if settings.presented_page != Some(model.page) {
                            settings.presented_page = Some(model.page);
                            atomical::log_prod!(
                                "Bwliss: Configure System page presented: {}",
                                model.page.slug()
                            );
                        }
                    }
                }
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => self.log_settings_render_error(err.to_string()),
        }
        self.render_settings_popup();
    }

    pub(super) fn set_settings_scale(&mut self, scale: f64) {
        if let Some(settings) = self.settings.as_mut() {
            let (w, h) = (settings.logical_w, settings.logical_h);
            if (settings.scale - scale).abs() < f64::EPSILON
                && viewport_current_maps(&self.surface_viewports, &self.viewport_applied, settings.window.wl_surface(), w, h)
            {
                return;
            }
            settings.scale = scale;
            apply_buffer_scale_maps(&self.surface_viewports, &mut self.viewport_applied, settings.window.wl_surface(), w, h, scale);
            let device = self.settings_renderer.as_ref().unwrap_or(&self.renderer).device();
            if let Some(target) = settings.target.as_mut() {
                target.resize(device, w, h, scale);
            }
        }
        self.dirty_settings = true;
    }

    pub(super) fn text_field_geometry(
        &self,
        field: SettingsTextField,
    ) -> Option<(glint::render::Rect, f32, f32)> {
        let model = self.settings_model_for(None, None, String::new())?;
        let rail_size = glint::typography::role_size(
            glint::typography::TypeRole::BodyMedium,
            self.look.type_scale,
        );
        let search_size = glint::typography::role_size(
            glint::typography::TypeRole::BodyLarge,
            self.look.type_scale,
        );
        match field {
            SettingsTextField::RailSearch => {
                let layout =
                    crate::render::paint::settings_layout_for(&model, model.height, model.page);
                Some((layout.search, layout.search.x + 38.0, rail_size))
            }
            SettingsTextField::SearchPage => {
                let content_height = self
                    .settings
                    .as_ref()
                    .map_or(model.height, |s| s.content_height);
                let layout =
                    crate::render::paint::settings_layout_for(&model, content_height, model.page);
                let rect = crate::render::paint::settings_search_field_rect(&layout);
                Some((rect, rect.x + 42.0, search_size))
            }
            SettingsTextField::FontFilter => {
                let content_height = self
                    .settings
                    .as_ref()
                    .map_or(model.height, |s| s.content_height);
                let layout = crate::render::paint::with_pref_layout(
                    crate::render::paint::settings_layout_for(&model, content_height, model.page),
                    &model,
                );
                let key = model.font_dropdown.as_ref()?.key;
                let row = layout.pref_rows.iter().find(|row| row.key == key)?;
                let rect = row.font_panel.as_ref()?.search;
                Some((rect, rect.x + 14.0, 13.0))
            }
        }
    }

    pub(super) fn place_field_caret(
        &mut self,
        field: SettingsTextField,
        x: f32,
        _y: f32,
        extend: bool,
    ) -> usize {
        let Some((_, text_x, size)) = self.text_field_geometry(field) else {
            return 0;
        };
        let Some(mut edit) = self.field_edit(field) else {
            return 0;
        };
        let index = edit.place_cursor_at_x(x - text_x, extend, |s| {
            glint::field::advance_width(s, size)
        });
        self.store_field_edit(field, edit);
        index
    }

    pub(super) fn field_press(&mut self, field: SettingsTextField, x: f32, y: f32) {
        let now = Instant::now();
        let double = self
            .settings
            .as_ref()
            .and_then(|settings| settings.last_field_click)
            .is_some_and(|(f, at)| {
                f == field && now.duration_since(at) < Duration::from_millis(400)
            });
        let index = self.place_field_caret(field, x, y, false);
        if double {
            if let Some(mut edit) = self.field_edit(field) {
                edit.select_word_at(index);
                self.store_field_edit(field, edit);
            }
        }
        if let Some(settings) = self.settings.as_mut() {
            settings.last_field_click = Some((field, now));
            if field != SettingsTextField::FontFilter {
                settings.search_focus = true;
            }
        }
        self.reset_caret_blink();
        self.dirty_settings = true;
    }

    pub(super) fn field_right_press(&mut self, field: SettingsTextField, x: f32, _y: f32) {
        let Some((_, text_x, size)) = self.text_field_geometry(field) else {
            return;
        };
        let Some(mut edit) = self.field_edit(field) else {
            return;
        };
        let changed = super::text_input::right_click_edit(&mut edit, x - text_x, &|text| {
            glint::field::advance_width(text, size)
        });
        if changed {
            self.store_field_edit(field, edit);
        }
        if let Some(settings) = self.settings.as_mut() {
            settings.last_field_click = None;
            settings.pressed = None;
            if field != SettingsTextField::FontFilter {
                settings.search_focus = true;
            }
        }
        self.reset_caret_blink();
        self.dirty_settings = true;
    }

    pub(super) fn text_field_at(&self, x: f32, y: f32) -> Option<SettingsTextField> {
        if self.font_dropdown_open_key().is_some()
            && matches!(
                self.settings_hit_at(x, y),
                Some(SettingsHit::PrefFontSearch(_))
            )
        {
            return Some(SettingsTextField::FontFilter);
        }
        let model = self.settings_model_for(None, None, String::new())?;
        let layout = crate::render::paint::settings_layout_for(&model, model.height, model.page);
        if x < layout.rail_w && layout.search.contains(x, y) {
            return Some(SettingsTextField::RailSearch);
        }
        if self.page == SettingsPage::Search {
            let scroll = self.settings.as_ref().map_or(0.0, |s| s.scroll);
            let content_height = self
                .settings
                .as_ref()
                .map_or(model.height, |s| s.content_height);
            let content_layout =
                crate::render::paint::settings_layout_for(&model, content_height, model.page);
            let field = crate::render::paint::settings_search_field_rect(&content_layout);
            if field.contains(x, y + scroll) {
                return Some(SettingsTextField::SearchPage);
            }
        }
        None
    }

    pub(super) fn settings_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        if self.settings_modal_pointer(kind, position) {
            return;
        }
        if self.settings_colour_pointer(kind, position) {
            return;
        }
        let (x, y) = (position.0 as f32, position.1 as f32);
        match kind {
            PointerEventKind::Axis {
                vertical,
                horizontal,
                ..
            } => {

                let notches_v = glint::scroll::axis_notches(
                    vertical.absolute,
                    vertical.discrete,
                    vertical.value120,
                );
                let notches_h = glint::scroll::axis_notches(
                    horizontal.absolute,
                    horizontal.discrete,
                    horizontal.value120,
                );
                let viewport_h = self
                    .settings
                    .as_ref()
                    .map_or(800.0, |settings| settings.logical_h as f32);
                let delta = glint::scroll::scroll_px(notches_v, viewport_h);
                if self.font_dropdown_open_key().is_some() {

                    let over_list = matches!(
                        self.settings_hit_at(x, y),
                        Some(SettingsHit::PrefFontChoice(..) | SettingsHit::PrefFontScrollbar(..))
                    );
                    if over_list {
                        if let Some((panel, _, _)) = self.settings_popup_geometry() {
                            if let Some(settings) = self.settings.as_mut() {
                                let (current, base) = settings
                                    .font_scroll
                                    .unwrap_or((panel.scroll_rows, panel.scroll_rows));
                                let limit = panel.total.saturating_sub(panel.visible_rows) as f32;
                                let next = (base + notches_v * 1.65).clamp(0.0, limit);
                                settings.font_scroll =
                                    Some((if self.motion.reduced { next } else { current }, next));
                                settings.font_pointer_navigation = true;
                                settings.hover = None;
                                self.dirty_settings = true;
                            }
                        }
                    }
                    return;
                }

                if let Some((layout, limit, _scroll)) = self.wallpaper_strip_geometry() {
                    if limit > 0.0 {
                        let scroll_y = self.settings.as_ref().map_or(0.0, |s| s.scroll);
                        let over_strip = layout.wallpaper.as_ref().is_some_and(|wp| {
                            let y_c = y + scroll_y;
                            wp.strip.contains(x, y_c) || wp.scrollbar.contains(x, y_c)
                        });
                        if over_strip {
                            let base = self.motion.settings.wallpaper_scroll.target();
                            let vertical_mode = self.is_wallpaper_vertical();
                            let effective = if vertical_mode {
                                notches_v
                            } else if notches_h != 0.0 {
                                notches_h
                            } else {
                                notches_v
                            };
                            let step = if vertical_mode {
                                let strip_h = layout
                                    .wallpaper
                                    .as_ref()
                                    .map_or(440.0, |wallpaper| wallpaper.strip.h);
                                crate::render::paint::wallpaper_vertical_to_scroll(
                                    (strip_h * 0.16).clamp(48.0, 96.0),
                                )
                            } else {
                                let strip_w = layout
                                    .wallpaper
                                    .as_ref()
                                    .map_or(600.0, |wallpaper| wallpaper.strip.w);
                                (strip_w * 0.12).clamp(48.0, 96.0)
                            };
                            let next = (base + effective * step).clamp(0.0, limit);
                            self.set_wallpaper_scroll(next, false);
                            return;
                        }
                    }
                }
                if let Some(layout) = self
                    .settings_model_for(None, None, String::new())
                    .map(|model| {
                        crate::render::paint::settings_layout_for(&model, model.height, model.page)
                    })
                    .filter(|layout| x < layout.rail_w && y >= layout.search.bottom())
                {
                    if let Some(settings) = self.settings.as_mut() {

                        let base = settings.rail_scroll.unwrap_or(layout.rail_scroll);
                        let next = (base + delta).clamp(0.0, layout.rail_scroll_limit);
                        settings.rail_scroll = Some(next);
                        if self.motion.reduced {
                            settings.rail_scroll_current = next;
                        }
                        settings.hover = None;
                        settings.pressed = None;
                        self.dirty_settings = true;
                    }
                    return;
                }
                if let Some(settings) = self.settings.as_mut() {
                    let target = (settings.scroll_target + delta).clamp(0.0, settings.scroll_limit);
                    if target != settings.scroll_target {
                        settings.scroll_target = target;
                        if self.motion.reduced {
                            settings.scroll = target;
                        }
                        settings.hover = None;
                        settings.pressed = None;
                        self.dirty_settings = true;
                    }
                }
            }
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                let active_scrollbar = self
                    .settings
                    .as_ref()
                    .and_then(|settings| settings.pressed.clone());
                match active_scrollbar {
                    Some(SettingsHit::PrefFontScrollbar(_)) => {
                        self.font_scrollbar_to(y, false);
                        return;
                    }
                    Some(SettingsHit::PaneScrollbar) => {
                        self.pane_scrollbar_to(y);
                        return;
                    }
                    Some(SettingsHit::RailScrollbar) => {
                        self.rail_scrollbar_to(y);
                        return;
                    }
                    Some(SettingsHit::WallpaperScrollbar) => {
                        self.wallpaper_scrollbar_drag_to(x, y);
                        return;
                    }
                    Some(SettingsHit::WallpaperTile(_)) => {
                        if self
                            .settings
                            .as_ref()
                            .is_some_and(|s| s.wallpaper_drag.is_some())
                        {
                            self.wallpaper_strip_drag_to(x, y);
                            return;
                        }
                    }
                    _ => {}
                }

                if let Some(menu) = self.settings.as_ref().and_then(|s| s.text_menu) {
                    let item = crate::render::paint::settings_text_menu_item_at(
                        &menu,
                        self.settings.as_ref().map_or(0.0, |s| s.logical_w as f32),
                        self.settings.as_ref().map_or(0.0, |s| s.logical_h as f32),
                        x,
                        y,
                    );
                    if let Some(settings) = self.settings.as_mut() {
                        if settings.text_menu.as_ref().is_some_and(|m| m.hover != item) {
                            if let Some(m) = settings.text_menu.as_mut() {
                                m.hover = item;
                            }
                            self.dirty_settings = true;
                        }
                        settings.pointer_pos = Some((x, y));
                    }
                    if item.is_some() {
                        return;
                    }
                }

                let drag_field =
                    self.settings
                        .as_ref()
                        .and_then(|settings| match &settings.pressed {
                            Some(SettingsHit::SearchFocus) => {
                                if self.page == SettingsPage::Search {
                                    Some(SettingsTextField::SearchPage)
                                } else {
                                    Some(SettingsTextField::RailSearch)
                                }
                            }
                            Some(SettingsHit::PrefFontSearch(_)) => {
                                Some(SettingsTextField::FontFilter)
                            }
                            _ => None,
                        });
                if let Some(field) = drag_field {
                    self.place_field_caret(
                        field,
                        x,
                        y + self.settings.as_ref().map_or(0.0, |s| {
                            if field == SettingsTextField::RailSearch {
                                0.0
                            } else {
                                s.scroll
                            }
                        }),
                        true,
                    );
                }
                let hit = self.settings_hit_at(x, y);
                if let Some(settings) = self.settings.as_mut() {
                    settings.pointer_pos = Some((x, y));
                    if settings.hover != hit {
                        if settings.font_dropdown.is_some() {
                            settings.font_pointer_navigation = true;
                        }
                        settings.hover = hit;
                        self.dirty_settings = true;
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.pointer_pos = None;
                    settings.wallpaper_drag = None;
                    settings.wallpaper_sb_drag = None;
                    let changed =
                        settings.hover.take().is_some() | settings.pressed.take().is_some();
                    if changed {
                        self.dirty_settings = true;
                    }
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_RIGHT => {

                if let Some(field) = self.text_field_at(x, y) {
                    self.field_right_press(field, x, y);
                    self.open_text_menu(field, x, y);
                } else {
                    self.close_text_menu();
                    if let Some(settings) = self.settings.as_mut() {
                        settings.search_focus = false;
                    }
                    self.dirty_settings = true;
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                let hit = self.settings_hit_at(x, y);

                if self
                    .settings
                    .as_ref()
                    .is_some_and(|s| s.text_menu.is_some())
                {
                    if let Some(SettingsHit::TextMenuItem(index)) = hit {
                        self.activate_text_menu_item(index);
                    } else {
                        self.close_text_menu();
                    }
                    return;
                }
                if self.font_dropdown_open_key().is_some()
                    && !matches!(
                        hit,
                        Some(
                            SettingsHit::PrefFontTrigger(..)
                                | SettingsHit::PrefFontSearch(..)
                                | SettingsHit::PrefFontScrollbar(..)
                                | SettingsHit::PrefFontChoice(..)
                        )
                    )
                {

                    let chrome = matches!(
                        hit,
                        Some(
                            SettingsHit::Close
                                | SettingsHit::Nav(..)
                                | SettingsHit::SearchFocus
                                | SettingsHit::ToggleRail
                                | SettingsHit::ResetPage(..)
                                | SettingsHit::MatugenInstall
                                | SettingsHit::MatugenRegenerate
                                | SettingsHit::UserSelect(..)
                                | SettingsHit::UserChangePhoto
                                | SettingsHit::UserRemovePhoto
                                | SettingsHit::UserSetAdmin(..)
                                | SettingsHit::UserSetShell(..)
                                | SettingsHit::HealthRerun
                                | SettingsHit::HealthFix(..)
                                | SettingsHit::ReopenOnboarding
                        )
                    );
                    self.close_font_dropdown(!chrome);
                    if !chrome {
                        if let Some(settings) = self.settings.as_mut() {
                            settings.hover = None;
                            settings.pressed = None;
                        }
                        self.dirty_settings = true;
                        return;
                    }
                }

                if let Some(hit_ref) = &hit {
                    let (content_height, scroll) = self
                        .settings
                        .as_ref()
                        .map_or((0.0, 0.0), |s| (s.content_height, s.scroll));
                    if let Some(model) = self.settings_model_for(None, None, String::new()) {
                        if let Some((rect, is_window)) = crate::render::paint::settings_hit_rect(
                            &model,
                            hit_ref,
                            content_height,
                            x,
                        ) {
                            let local = if is_window {
                                (x - rect.x, y - rect.y)
                            } else {
                                (x - rect.x, y + scroll - rect.y)
                            };
                            self.motion.settings.start_ripple(
                                hit_ref.clone(),
                                if is_window {
                                    crate::render::paint::RippleSurface::Window
                                } else {
                                    crate::render::paint::RippleSurface::Content
                                },
                                local,
                            );
                        }
                    }
                }
                match self.text_field_at(x, y) {
                    Some(field) => self.field_press(field, x, y),
                    None => {
                        if let Some(settings) = self.settings.as_mut() {
                            settings.search_focus = false;
                        }
                    }
                }

                if let Some(SettingsHit::PrefFontScrollbar(_)) = &hit {
                    self.font_scrollbar_to(y, true);
                } else if matches!(hit, Some(SettingsHit::PaneScrollbar)) {
                    self.pane_scrollbar_to(y);
                } else if matches!(hit, Some(SettingsHit::RailScrollbar)) {
                    self.rail_scrollbar_to(y);
                } else if matches!(hit, Some(SettingsHit::WallpaperScrollbar)) {
                    self.wallpaper_scrollbar_press(x, y);
                } else if matches!(hit, Some(SettingsHit::WallpaperTile(_))) {
                    let start_pos = if self.is_wallpaper_vertical() { y } else { x };
                    if let Some(settings) = self.settings.as_mut() {
                        settings.wallpaper_drag = Some(WallpaperStripDrag {
                            start_pos,
                            start_scroll: self.motion.settings.wallpaper_scroll.target(),
                            moved: false,
                        });
                    }
                }
                if let Some(settings) = self.settings.as_mut() {
                    settings.pointer_pos = Some((x, y));
                    settings.hover = hit.clone();
                    settings.pressed = hit;
                    self.dirty_settings = true;
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let hit = self.settings_hit_at(x, y);
                let pressed = self
                    .settings
                    .as_mut()
                    .and_then(|settings| settings.pressed.take());

                let strip_dragged = self
                    .settings
                    .as_mut()
                    .and_then(|settings| settings.wallpaper_drag.take())
                    .is_some_and(|drag| drag.moved);
                if let Some(settings) = self.settings.as_mut() {
                    settings.font_thumb_grab = None;
                    settings.wallpaper_sb_drag = None;
                }
                if let Some(settings) = self.settings.as_mut() {
                    settings.hover = hit.clone();
                    self.dirty_settings = true;
                }
                if let (Some(pressed), Some(hit)) = (pressed, hit) {
                    let same_slider = matches!(
                        (&pressed, &hit),
                        (SettingsHit::NotificationValue(a, _), SettingsHit::NotificationValue(b, _))
                            if a == b
                    ) || matches!(
                        (&pressed, &hit),
                        (SettingsHit::PrefValue(a, _), SettingsHit::PrefValue(b, _))
                            if a == b
                    ) || matches!(
                        (&pressed, &hit),
                        (
                            SettingsHit::PrefEasingPress(a, _),
                            SettingsHit::PrefEasing(b, _)
                        ) if a == b
                    );
                    if (pressed == hit || same_slider) && !strip_dragged {
                        self.activate_settings_hit(hit);
                    }
                }
            }
            _ => {}
        }
    }
}
