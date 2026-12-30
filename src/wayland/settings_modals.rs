// SPDX-License-Identifier: MPL-2.0
//! Window-centered modal dialogs for Settings: reset confirmation.

use super::*;
use crate::clock_dialog;
use crate::render::{icon_vcenter, text_vcenter};
use glint::field::{paint_inline_edit, TextFieldColors, TextFieldSpec};
use glint::render::{with_alpha, FontFamily, Rect, Rgba, Scene, TextAnchor};
use glint::text_input::TextEdit;

fn col(rgb: [u8; 3], a: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        a,
    ]
}

#[derive(Clone, Debug)]
pub enum ConfirmModalKind {
    ResetPage(SettingsPage),
    ResetKeybinds,
    DeleteKeybind {
        id: String,
        label: String,
        chord: String,
    },
    /// Asks whether a new refresh rate works, while it is being tried.
    KeepRefreshRate { rate: String },
}

pub struct ResetModalState {
    pub kind: ConfirmModalKind,
    pub state: glint::modal::ConfirmDialogState,
    pub layout: glint::modal::ConfirmDialogLayout,
    pub closing: bool,
    pub progress: f32,
    pub last_tick: Instant,
}

impl ResetModalState {
    pub fn open(page: SettingsPage) -> Self {
        Self::open_kind(ConfirmModalKind::ResetPage(page))
    }

    pub fn open_kind(kind: ConfirmModalKind) -> Self {
        Self {
            kind,
            state: glint::modal::ConfirmDialogState::default(),
            layout: glint::modal::ConfirmDialogLayout::default(),
            closing: false,
            progress: 0.0,
            last_tick: Instant::now(),
        }
    }
}

pub struct TimezonePickerState {
    pub zones: Vec<String>,
    pub search_edit: TextEdit,
    pub search_dragging: bool,
    pub last_click: Option<Instant>,
    pub scroll: f32,
    pub scroll_limit: f32,
    pub hover: Option<TzHit>,
    pub pressed: Option<TzHit>,
    pub current: String,
    pub error: Option<String>,
    pub progress: f32,
    pub closing: bool,
    pub last_tick: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TzHit {
    Close,
    Auto,
    Search,
    Zone(String),
}

struct TzModalLayout {
    card: Rect,
    close: Rect,
    search: Rect,
    search_text_x: f32,
    search_text_w: f32,
    auto_btn: Rect,
    list: Rect,
    rows: Vec<(String, Rect)>,
    scroll_limit: f32,
}

impl TimezonePickerState {
    pub fn open(current: String) -> Self {
        let mut zones = clock_dialog::system_zones();
        if zones.is_empty() {
            zones = vec![
                "UTC".to_owned(),
                "Europe/London".to_owned(),
                "Europe/Berlin".to_owned(),
                "Europe/Paris".to_owned(),
                "America/New_York".to_owned(),
                "America/Chicago".to_owned(),
                "America/Denver".to_owned(),
                "America/Los_Angeles".to_owned(),
                "Asia/Tokyo".to_owned(),
                "Asia/Seoul".to_owned(),
                "Australia/Sydney".to_owned(),
            ];
        }
        Self {
            zones,
            search_edit: TextEdit::new(),
            search_dragging: false,
            last_click: None,
            scroll: 0.0,
            scroll_limit: 0.0,
            hover: None,
            pressed: None,
            current,
            error: None,
            progress: 0.0,
            closing: false,
            last_tick: Instant::now(),
        }
    }

    fn filtered(&self) -> Vec<String> {
        let q = self.search_edit.text().trim();
        if q.is_empty() {
            return self.zones.clone();
        }
        let lower = q.to_ascii_lowercase();
        let mut matches = clock_dialog::search_zones(&self.zones, q, &[], 200);
        if matches.is_empty() {
            matches = self
                .zones
                .iter()
                .filter(|z| z.to_ascii_lowercase().contains(&lower))
                .take(200)
                .cloned()
                .collect();
        }
        matches
    }

    fn layout(&self, width: f32, height: f32) -> TzModalLayout {
        let w = (width - 72.0).clamp(320.0, 720.0);
        let h = (height - 72.0).clamp(280.0, 540.0);
        let card = Rect::new((width - w) * 0.5, (height - h) * 0.5, w, h);
        let pad = 22.0;
        let close = Rect::new(card.right() - pad - 34.0, card.y + 18.0, 34.0, 34.0);
        let search_y = card.y + 68.0;
        let auto_w = 112.0;
        let search = Rect::new(card.x + pad, search_y, w - pad * 2.0 - auto_w - 10.0, 40.0);
        let search_text_x = search.x + 38.0;
        let search_text_w = (search.right() - 14.0 - search_text_x).max(40.0);
        let auto_btn = Rect::new(search.right() + 10.0, search_y, auto_w, 40.0);
        let list_y = search.bottom() + 14.0;
        let err_space = if self.error.is_some() { 30.0 } else { 0.0 };
        let list = Rect::new(
            card.x + pad,
            list_y,
            w - pad * 2.0,
            (card.bottom() - pad - err_space - list_y).max(60.0),
        );

        let items = self.filtered();
        let cols = if list.w >= 460.0 { 2 } else { 1 };
        let gap = 8.0;
        let tile_w = (list.w - gap * (cols - 1) as f32) / cols as f32;
        let tile_h = 56.0;
        let total_rows = items.len().div_ceil(cols);
        let content_h = total_rows as f32 * tile_h + total_rows.saturating_sub(1) as f32 * gap;
        let scroll_limit = (content_h - list.h).max(0.0);
        let scroll = self.scroll.clamp(0.0, scroll_limit);

        let mut rows = Vec::with_capacity(items.len());
        for (idx, zone) in items.into_iter().enumerate() {
            let col = idx % cols;
            let row = idx / cols;
            let rect = Rect::new(
                list.x + col as f32 * (tile_w + gap),
                list.y + row as f32 * (tile_h + gap) - scroll,
                tile_w,
                tile_h,
            );
            rows.push((zone, rect));
        }

        TzModalLayout {
            card,
            close,
            search,
            search_text_x,
            search_text_w,
            auto_btn,
            list,
            rows,
            scroll_limit,
        }
    }
}

fn system_timezone_now() -> String {
    if let Ok(out) = std::process::Command::new("timedatectl")
        .args(["show", "-p", "Timezone", "--value"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !s.is_empty() {
                return s;
            }
        }
    }
    if let Ok(link) = std::fs::read_link("/etc/localtime") {
        let s = link.to_string_lossy();
        if let Some(rest) = s.split("zoneinfo/").nth(1) {
            if !rest.is_empty() {
                return rest.to_owned();
            }
        }
    }
    "UTC".to_owned()
}

fn apply_system_timezone(zone: &str) -> Result<(), String> {
    if zone == "auto" {
        return Ok(());
    }
    if !clock_dialog::valid_zone_name(zone) {
        return Err(format!("invalid time zone: {zone}"));
    }
    let output = std::process::Command::new("timedatectl")
        .args(["set-timezone", zone])
        .output()
        .map_err(|err| format!("timedatectl failed: {err}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if stderr.is_empty() {
        Err(format!("could not set time zone (exit {})", output.status))
    } else {
        Err(stderr)
    }
}

impl App {
    pub(super) fn open_reset_modal(&mut self, page: SettingsPage) {
        if page == SettingsPage::Keybinds {
            self.open_reset_keybinds_modal();
            return;
        }
        if let Some(settings) = self.settings.as_mut() {
            settings.armed_reset = None;
            settings.reset_modal = Some(ResetModalState::open(page));
            settings.hover = None;
            settings.pressed = None;
        }
        self.dirty_settings = true;
    }

    pub(super) fn open_reset_keybinds_modal(&mut self) {
        if let Some(settings) = self.settings.as_mut() {
            settings.reset_modal = Some(ResetModalState::open_kind(ConfirmModalKind::ResetKeybinds));
            settings.keybinds.capturing = None;
            settings.keybinds.held_mods.clear();
            settings.hover = None;
            settings.pressed = None;
        }
        self.dirty_settings = true;
    }

    pub(super) fn open_delete_keybind_modal(&mut self, id: String, label: String, chord: String) {
        if let Some(settings) = self.settings.as_mut() {
            settings.reset_modal = Some(ResetModalState::open_kind(ConfirmModalKind::DeleteKeybind {
                id,
                label,
                chord,
            }));
            settings.keybinds.capturing = None;
            settings.keybinds.held_mods.clear();
            settings.hover = None;
            settings.pressed = None;
        }
        self.dirty_settings = true;
    }

    pub(super) fn open_keep_refresh_modal(&mut self, rate: String) {
        if let Some(settings) = self.settings.as_mut() {
            settings.reset_modal =
                Some(ResetModalState::open_kind(ConfirmModalKind::KeepRefreshRate { rate }));
            settings.hover = None;
            settings.pressed = None;
        }
        self.dirty_settings = true;
    }

    pub(super) fn close_keep_refresh_modal(&mut self) {
        let modal = self.settings.as_mut().and_then(|s| s.reset_modal.as_mut());
        if let Some(modal) = modal {
            if matches!(modal.kind, ConfirmModalKind::KeepRefreshRate { .. }) {
                modal.closing = true;
                self.dirty_settings = true;
            }
        }
    }

    fn execute_confirm_modal(&mut self, kind: ConfirmModalKind) {
        match kind {
            ConfirmModalKind::KeepRefreshRate { .. } => self.keep_refresh_rate(),
            ConfirmModalKind::ResetPage(page) => self.execute_reset_page(page),
            ConfirmModalKind::ResetKeybinds => {
                let defaults = bwliss_shell::keybind_store::defaults(self.super_launcher_pref());
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.binds = defaults;
                    if let Some(d) = s.keybinds.draft.take() {
                        s.keybinds.closing_draft = Some(d);
                    }
                    s.keybinds.capturing = None;
                    s.keybinds.held_mods.clear();
                    s.keybinds.reset_armed = false;
                }
                self.persist_keybinds();
            }
            ConfirmModalKind::DeleteKeybind { id, .. } => {
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.binds.retain(|b| b.id != id);
                    if s.keybinds
                        .draft
                        .as_ref()
                        .and_then(|d| d.editing_id.as_deref())
                        == Some(id.as_str())
                    {
                        if let Some(d) = s.keybinds.draft.take() {
                            s.keybinds.closing_draft = Some(d);
                        }
                    }
                }
                self.persist_keybinds();
            }
        }
    }

    pub(super) fn open_timezone_picker(&mut self) {
        let current = self
            .prefs
            .extra
            .get("timeZone")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty() && *s != "auto")
            .map(ToOwned::to_owned)
            .unwrap_or_else(system_timezone_now);
        if let Some(settings) = self.settings.as_mut() {
            settings.tz_picker = Some(TimezonePickerState::open(current));
            settings.hover = None;
            settings.pressed = None;
            settings.search_focus = false;
        }
        self.caret_blink.reset(unix_millis_now());
        self.dirty_settings = true;
    }

    pub(super) fn execute_reset_page(&mut self, page: SettingsPage) {
        if page == SettingsPage::Appearance {
            self.close_font_dropdown(false);
            let mut prefs = self.prefs_to_edit();
            if bwliss_shell::shell_prefs::reset_page_preferences(&mut prefs, "appearance") {
                self.save_preferences_direct(prefs);
            }
            self.spawn_palette_regeneration("themeId");
        } else if page.slug() == "environment" {
            self.reset_environment_and_adopt();
        } else {
            self.close_font_dropdown(false);
            let mut prefs = self.prefs_to_edit();
            if bwliss_shell::shell_prefs::reset_page_preferences(&mut prefs, page.slug()) {
                let palette_page =
                    matches!(page.slug(), "theme" | "colours" | "palettes" | "appearance");
                self.save_preferences_direct(prefs);
                if palette_page {
                    self.spawn_palette_regeneration("themeId");
                }
            }
        }
        if let Some(settings) = self.settings.as_mut() {
            settings.scroll = 0.0;
            settings.scroll_target = 0.0;
        }
        self.dirty_settings = true;
    }

    pub(super) fn settings_modal_scenes(&mut self, width: f32, height: f32) -> (Scene, Scene) {
        let mut reset_scene = Scene::new([0.0; 4]);
        let mut tz_scene = Scene::new([0.0; 4]);
        let theme = self.motion.theme();
        let now = Instant::now();
        let motion_scale = self.look.motion_scale;
        let reduced = self.motion.reduced;
        let caret_visible = self.caret_blink.visible();
        let trial_seconds = self.refresh_trial_seconds();
        let mut keep_animating = false;

        let mut drop_reset = false;
        if let Some(modal) = self
            .settings
            .as_mut()
            .and_then(|s| s.reset_modal.as_mut())
        {
            let dt = glint::modal::modal_dt(
                now.saturating_duration_since(modal.last_tick)
                    .as_secs_f32(),
                motion_scale,
                reduced,
            );
            modal.last_tick = now;
            modal.progress = glint::modal::advance_modal(modal.progress, !modal.closing, dt);
            let target = if modal.closing { 0.0 } else { 1.0 };
            if (modal.progress - target).abs() > 0.001 {
                keep_animating = true;
            }
            if modal.closing && modal.progress <= 0.001 {
                drop_reset = true;
            } else {
                let frame = glint::modal::ModalFrame::new(modal.progress);
                let (icon, title, body_text, confirm_label): (&str, String, String, &str) =
                    match &modal.kind {
                        ConfirmModalKind::ResetPage(page) => (
                            "restart_alt",
                            format!("Reset {}?", page.title()),
                            "This restores every setting on this page to its default value."
                                .to_owned(),
                            "Reset",
                        ),
                        ConfirmModalKind::ResetKeybinds => (
                            "restart_alt",
                            "Reset keybinds?".to_owned(),
                            "This restores the default shortcuts and overwrites your custom edits."
                                .to_owned(),
                            "Reset",
                        ),
                        ConfirmModalKind::DeleteKeybind { label, chord, .. } => (
                            "delete",
                            format!("Delete \"{label}\"?"),
                            if chord.is_empty() {
                                "This removes the shortcut immediately.".to_owned()
                            } else {
                                format!("Removes {chord} from your shortcuts immediately.")
                            },
                            "Delete",
                        ),
                        ConfirmModalKind::KeepRefreshRate { rate } => (
                            "desktop_windows",
                            format!("Keep {rate}?"),
                            format!("The old rate comes back in {trial_seconds} s."),
                            "Keep",
                        ),
                    };
                let trying = matches!(modal.kind, ConfirmModalKind::KeepRefreshRate { .. });
                let style = glint::modal::ConfirmDialogStyle {
                    icon: Some(icon),
                    destructive: !trying,
                    ..Default::default()
                };
                let viewport = Rect::new(0.0, 0.0, width, height);
                reset_scene.rect(
                    0.0,
                    0.0,
                    width,
                    height,
                    [0.0, 0.0, 0.0, style.modal.scrim_alpha * frame.scrim],
                );
                modal.layout = glint::modal::paint_confirm_dialog(
                    &mut reset_scene,
                    viewport,
                    &title,
                    &body_text,
                    if trying { "Go back" } else { "Cancel" },
                    confirm_label,
                    &modal.state,
                    &style,
                    theme,
                    frame,
                );
            }
        }
        if drop_reset {
            if let Some(settings) = self.settings.as_mut() {
                settings.reset_modal = None;
            }
        }

        let mut drop_tz = false;
        if let Some(picker) = self.settings.as_mut().and_then(|s| s.tz_picker.as_mut()) {
            let dt = glint::modal::modal_dt(
                now.saturating_duration_since(picker.last_tick)
                    .as_secs_f32(),
                motion_scale,
                reduced,
            );
            picker.last_tick = now;
            picker.progress = glint::modal::advance_modal(picker.progress, !picker.closing, dt);
            let target = if picker.closing { 0.0 } else { 1.0 };
            if (picker.progress - target).abs() > 0.001 {
                keep_animating = true;
            }
            if picker.closing && picker.progress <= 0.001 {
                drop_tz = true;
            } else {
                let frame = glint::modal::ModalFrame::new(picker.progress);
                let layout = picker.layout(width, height);
                picker.scroll_limit = layout.scroll_limit;
                picker.scroll = picker.scroll.clamp(0.0, layout.scroll_limit);

                let a = frame.alpha;
                let bg_low = col(theme.surface_container_low, a);
                let bg_high = col(theme.surface_container_high, a);
                let bg_highest = col(theme.surface_container_highest, a);
                let outline = col(theme.outline_variant, 0.6 * a);
                let on_surface = col(theme.on_surface, a);
                let on_variant = col(theme.on_surface_variant, a);
                let primary = col(theme.primary, a);
                let on_primary = col(theme.on_primary, a);
                let primary_container = col(theme.primary_container, a);
                let on_primary_container = col(theme.on_primary_container, a);
                let secondary_container = col(theme.secondary_container, a);
                let on_secondary_container = col(theme.on_secondary_container, a);
                let error_col = col(theme.error, a);

                tz_scene.rect(0.0, 0.0, width, height, [0.0, 0.0, 0.0, 0.50 * frame.scrim]);
                let mut card_scene = Scene::new([0.0; 4]);
                card_scene.round_rect(
                    layout.card.x,
                    layout.card.y,
                    layout.card.w,
                    layout.card.h,
                    24.0,
                    bg_low,
                );
                card_scene.outlined_round_rect(
                    layout.card.x,
                    layout.card.y,
                    layout.card.w,
                    layout.card.h,
                    24.0,
                    1.0,
                    [0.0; 4],
                    outline,
                );

                let pad = 22.0;
                card_scene.text(
                    layout.card.x + pad,
                    text_vcenter(layout.close.cy(), 20.0),
                    "Time zone",
                    20.0,
                    600,
                    on_surface,
                    FontFamily::Sans,
                );
                let badge = format!("Now: {}", picker.current.replace('_', " "));
                let badge_w = (glint::field::advance_width(&badge, 11.5) + 22.0).min(280.0);
                let badge_rect = Rect::new(
                    layout.close.x - badge_w - 10.0,
                    layout.close.cy() - 13.0,
                    badge_w,
                    26.0,
                );
                card_scene.round_rect(
                    badge_rect.x,
                    badge_rect.y,
                    badge_rect.w,
                    badge_rect.h,
                    13.0,
                    secondary_container,
                );
                card_scene.text_anchored(
                    badge_rect.cx(),
                    text_vcenter(badge_rect.cy(), 11.5),
                    &badge,
                    11.5,
                    500,
                    on_secondary_container,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );

                if picker.hover == Some(TzHit::Close) {
                    card_scene.round_rect(
                        layout.close.x,
                        layout.close.y,
                        layout.close.w,
                        layout.close.h,
                        17.0,
                        bg_highest,
                    );
                }
                card_scene.text_anchored(
                    layout.close.cx(),
                    icon_vcenter(layout.close.cy(), 18.0),
                    "close",
                    18.0,
                    500,
                    on_surface,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );

                card_scene.outlined_round_rect(
                    layout.search.x,
                    layout.search.y,
                    layout.search.w,
                    layout.search.h,
                    20.0,
                    1.5,
                    bg_highest,
                    primary,
                );
                card_scene.text_anchored(
                    layout.search.x + 18.0,
                    icon_vcenter(layout.search.cy(), 18.0),
                    "search",
                    18.0,
                    400,
                    on_variant,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                let field_colors = TextFieldColors {
                    text: on_surface,
                    placeholder: with_alpha(on_variant, 0.8),
                    selection: with_alpha(primary, 0.34),
                    caret: primary,
                    leading: on_variant,
                    trailing: on_variant,
                };
                let spec = TextFieldSpec {
                    text: picker.search_edit.text(),
                    cursor: picker.search_edit.cursor(),
                    anchor: picker.search_edit.anchor(),
                    placeholder: "Search city, country or region…",
                    caret_visible,
                };
                paint_inline_edit(
                    &mut card_scene,
                    layout.search_text_x,
                    layout.search.cy(),
                    13.5,
                    450,
                    layout.search_text_w,
                    &spec,
                    &field_colors,
                );

                let auto_active = picker.current == "auto";
                let auto_hot = picker.hover == Some(TzHit::Auto);
                card_scene.round_rect(
                    layout.auto_btn.x,
                    layout.auto_btn.y,
                    layout.auto_btn.w,
                    layout.auto_btn.h,
                    20.0,
                    if auto_active {
                        primary
                    } else if auto_hot {
                        secondary_container
                    } else {
                        bg_high
                    },
                );
                card_scene.text_anchored(
                    layout.auto_btn.cx(),
                    text_vcenter(layout.auto_btn.cy(), 12.5),
                    "Automatic",
                    12.5,
                    600,
                    if auto_active { on_primary } else { on_surface },
                    FontFamily::Sans,
                    TextAnchor::Center,
                );

                let unix_now = crate::widget_layer::unix_now_secs();
                for (zone, rect) in &layout.rows {
                    if rect.y < layout.list.y - 2.0 || rect.bottom() > layout.list.bottom() + 2.0 {
                        continue;
                    }
                    let selected = *zone == picker.current;
                    let hot = picker
                        .hover
                        .as_ref()
                        .is_some_and(|h| matches!(h, TzHit::Zone(z) if z == zone));
                    let bg = if selected {
                        primary_container
                    } else if hot {
                        bg_highest
                    } else {
                        bg_high
                    };
                    card_scene.round_rect(rect.x, rect.y, rect.w, rect.h, 14.0, bg);
                    if selected {
                        card_scene.outlined_round_rect(
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            14.0,
                            1.5,
                            [0.0; 4],
                            primary,
                        );
                    }
                    let city = clock_dialog::city_of(zone);
                    let region = clock_dialog::region_of(zone);
                    let ink = if selected {
                        on_primary_container
                    } else {
                        on_surface
                    };
                    let sub_ink = if selected {
                        with_alpha(on_primary_container, 0.78)
                    } else {
                        on_variant
                    };
                    card_scene.text(
                        rect.x + 14.0,
                        text_vcenter(rect.y + 20.0, 13.5),
                        &city,
                        13.5,
                        if selected { 600 } else { 500 },
                        ink,
                        FontFamily::Sans,
                    );
                    card_scene.text(
                        rect.x + 14.0,
                        text_vcenter(rect.y + 39.0, 11.5),
                        &region,
                        11.5,
                        400,
                        sub_ink,
                        FontFamily::Sans,
                    );
                    if let Some(off) = clock_dialog::offset_minutes_at(zone, unix_now) {
                        let dt = bwliss_shell::widgets::DateTime::from_unix(unix_now, off);
                        let clock = format!("{:02}:{:02}", dt.hour, dt.minute);
                        let utc = clock_dialog::utc_text(off);
                        card_scene.text_anchored(
                            rect.right() - 14.0,
                            text_vcenter(rect.y + 20.0, 13.0),
                            &clock,
                            13.0,
                            600,
                            ink,
                            FontFamily::Mono,
                            TextAnchor::End,
                        );
                        card_scene.text_anchored(
                            rect.right() - 14.0,
                            text_vcenter(rect.y + 39.0, 11.0),
                            &utc,
                            11.0,
                            500,
                            sub_ink,
                            FontFamily::Mono,
                            TextAnchor::End,
                        );
                    }
                }

                if let Some(err) = picker.error.as_deref() {
                    card_scene.text(
                        layout.card.x + pad,
                        text_vcenter(layout.card.bottom() - 22.0, 12.0),
                        err,
                        12.0,
                        500,
                        error_col,
                        FontFamily::Sans,
                    );
                }

                let pivot = (layout.card.cx(), layout.card.cy());
                let scaled_offset = (
                    pivot.0 * (1.0 - frame.scale),
                    pivot.1 * (1.0 - frame.scale),
                );
                tz_scene.append_scaled_transformed(
                    &card_scene,
                    (0.0, 0.0),
                    frame.scale,
                    scaled_offset,
                    1.0,
                );
            }
        }
        if drop_tz {
            if let Some(settings) = self.settings.as_mut() {
                settings.tz_picker = None;
            }
        }
        if keep_animating {
            self.dirty_settings = true;
        }
        (reset_scene, tz_scene)
    }

    pub(super) fn settings_modal_pointer(
        &mut self,
        kind: &PointerEventKind,
        position: (f64, f64),
    ) -> bool {
        let (x, y) = (position.0 as f32, position.1 as f32);

        if self
            .settings
            .as_ref()
            .is_some_and(|s| s.reset_modal.is_some())
        {
            enum ResetAction {
                None,
                Cancel,
                Confirm(ConfirmModalKind),
            }
            let mut action = ResetAction::None;
            if let Some(modal) = self
                .settings
                .as_mut()
                .and_then(|s| s.reset_modal.as_mut())
            {
                let in_cancel = modal.layout.cancel.contains(x, y);
                let in_confirm = modal.layout.confirm.contains(x, y);
                let in_card = modal.layout.card.contains(x, y);
                match kind {
                    PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                        modal.state.hover_cancel = in_cancel;
                        modal.state.hover_confirm = in_confirm;
                    }
                    PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                        modal.state.pressed_cancel = in_cancel;
                        modal.state.pressed_confirm = in_confirm;
                        if !in_card {
                            action = ResetAction::Cancel;
                        }
                    }
                    PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                        if in_confirm && modal.state.pressed_confirm {
                            action = ResetAction::Confirm(modal.kind.clone());
                        } else if in_cancel && modal.state.pressed_cancel {
                            action = ResetAction::Cancel;
                        }
                        modal.state.pressed_cancel = false;
                        modal.state.pressed_confirm = false;
                    }
                    _ => {}
                }
            }
            match action {
                ResetAction::Cancel => {
                    if let Some(modal) = self
                        .settings
                        .as_mut()
                        .and_then(|s| s.reset_modal.as_mut())
                    {
                        modal.closing = true;
                    }
                    self.undo_refresh_rate();
                }
                ResetAction::Confirm(kind) => {
                    if let Some(modal) = self
                        .settings
                        .as_mut()
                        .and_then(|s| s.reset_modal.as_mut())
                    {
                        modal.closing = true;
                    }
                    self.execute_confirm_modal(kind);
                }
                ResetAction::None => {}
            }
            self.dirty_settings = true;
            return true;
        }

        let dims = self
            .settings
            .as_ref()
            .filter(|s| s.tz_picker.is_some())
            .map(|s| (s.logical_w as f32, s.logical_h as f32));
        if let Some((w, h)) = dims {
            enum TzAction {
                None,
                Close,
                Select(String),
            }
            let mut action = TzAction::None;
            let mut reset_blink = false;
            if let Some(picker) = self.settings.as_mut().and_then(|s| s.tz_picker.as_mut()) {
                let layout = picker.layout(w, h);
                let hit = if layout.close.contains(x, y) {
                    Some(TzHit::Close)
                } else if layout.auto_btn.contains(x, y) {
                    Some(TzHit::Auto)
                } else if layout.search.contains(x, y) {
                    Some(TzHit::Search)
                } else if layout.list.contains(x, y) {
                    layout
                        .rows
                        .iter()
                        .find(|(_, r)| r.contains(x, y))
                        .map(|(z, _)| TzHit::Zone(z.clone()))
                } else {
                    None
                };
                match kind {
                    PointerEventKind::Axis { vertical, .. } => {
                        let notches = glint::scroll::axis_notches(
                            vertical.absolute,
                            vertical.discrete,
                            vertical.value120,
                        );
                        picker.scroll =
                            (picker.scroll + notches * 58.0).clamp(0.0, layout.scroll_limit);
                    }
                    PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                        picker.hover = hit;
                        if picker.search_dragging {
                            picker.search_edit.place_cursor_at_x(
                                x - layout.search_text_x,
                                true,
                                |s| glint::field::advance_width(s, 13.5),
                            );
                            reset_blink = true;
                        }
                    }
                    PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                        if hit == Some(TzHit::Search) {
                            let now = Instant::now();
                            let double = picker
                                .last_click
                                .is_some_and(|at| now.duration_since(at) < Duration::from_millis(400));
                            let idx = picker.search_edit.place_cursor_at_x(
                                x - layout.search_text_x,
                                false,
                                |s| glint::field::advance_width(s, 13.5),
                            );
                            if double {
                                picker.search_edit.select_word_at(idx);
                            }
                            picker.last_click = Some(now);
                            picker.search_dragging = true;
                            reset_blink = true;
                        }
                        picker.pressed = hit.clone();
                        if hit.is_none() && !layout.card.contains(x, y) {
                            action = TzAction::Close;
                        }
                    }
                    PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                        picker.search_dragging = false;
                        if let Some(h) = hit {
                            if picker.pressed.as_ref() == Some(&h) {
                                action = match h {
                                    TzHit::Close => TzAction::Close,
                                    TzHit::Auto => TzAction::Select("auto".to_owned()),
                                    TzHit::Search => TzAction::None,
                                    TzHit::Zone(z) => TzAction::Select(z),
                                };
                            }
                        }
                        picker.pressed = None;
                    }
                    _ => {}
                }
            }
            if reset_blink {
                self.caret_blink.reset(unix_millis_now());
            }
            match action {
                TzAction::Close => {
                    if let Some(picker) =
                        self.settings.as_mut().and_then(|s| s.tz_picker.as_mut())
                    {
                        picker.closing = true;
                    }
                }
                TzAction::Select(zone) => match apply_system_timezone(&zone) {
                    Ok(()) => {
                        let mut prefs = self.prefs_to_edit();
                        prefs
                            .extra
                            .insert("timeZone".into(), serde_json::Value::String(zone.clone()));
                        self.save_preferences_direct(prefs);
                        if let Some(picker) =
                            self.settings.as_mut().and_then(|s| s.tz_picker.as_mut())
                        {
                            picker.current = zone;
                            picker.error = None;
                            picker.closing = true;
                        }
                    }
                    Err(err) => {
                        if let Some(picker) =
                            self.settings.as_mut().and_then(|s| s.tz_picker.as_mut())
                        {
                            picker.error = Some(err);
                        }
                    }
                },
                TzAction::None => {}
            }
            self.dirty_settings = true;
            return true;
        }
        false
    }

    pub(super) fn settings_modal_key(&mut self, event: &KeyEvent) -> bool {
        if let Some(modal) = self
            .settings
            .as_mut()
            .and_then(|s| s.reset_modal.as_mut())
        {
            match event.keysym {
                Keysym::Escape => {
                    modal.closing = true;
                    self.dirty_settings = true;
                    self.undo_refresh_rate();
                }
                Keysym::Return | Keysym::KP_Enter if !modal.closing => {
                    let kind = modal.kind.clone();
                    modal.closing = true;
                    self.execute_confirm_modal(kind);
                }
                _ => {}
            }
            return true;
        }
        if self
            .settings
            .as_ref()
            .is_some_and(|s| s.tz_picker.is_some())
        {
            let ctrl = self.ctrl_pressed;
            let shift = self.shift_pressed;
            let alt = self.alt_pressed;
            if event.keysym == Keysym::Escape {
                if let Some(picker) = self.settings.as_mut().and_then(|s| s.tz_picker.as_mut()) {
                    picker.closing = true;
                }
                self.dirty_settings = true;
                return true;
            }
            if let Some(key) = super::text_input::text_input_key(event, ctrl, alt) {
                let mut copy_text: Option<String> = None;
                let mut paste_needed = false;
                if let Some(picker) = self.settings.as_mut().and_then(|s| s.tz_picker.as_mut()) {
                    let prev = picker.search_edit.text().to_owned();
                    let edit = &mut picker.search_edit;
                    let outcome = edit.apply_key(&key, shift, ctrl);
                    if let Some(text) = outcome.copy {
                        copy_text = Some(text);
                    }
                    if outcome.paste_requested {
                        paste_needed = true;
                    }
                    if edit.text() != prev {
                        picker.scroll = 0.0;
                    }
                }
                if let Some(text) = copy_text {
                    self.clipboard_copy_text(&text);
                }
                if paste_needed {
                    if let Some(text) = self.clipboard_read_text() {
                        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
                        if let Some(picker) =
                            self.settings.as_mut().and_then(|s| s.tz_picker.as_mut())
                        {
                            let edit = &mut picker.search_edit;
                            let _ = edit.apply_key(
                                &glint::text_input::TextInputKey::Insert(clean),
                                false,
                                false,
                            );
                            picker.scroll = 0.0;
                        }
                    }
                }
            }
            self.caret_blink.reset(unix_millis_now());
            self.dirty_settings = true;
            return true;
        }
        false
    }
}
