// SPDX-License-Identifier: MPL-2.0

use super::*;

mod palette;
use crate::widget_layer::desktop::Reveal;
use bwliss_shell::prefs_schema::{self as prefs, PrefControl, PrefPage, PrefRow};
use bwliss_shell::shell_prefs;
use glint::context_menu::{
    paint_rotating_chevron, ContextMenuEntry, ContextMenuKey, ContextMenuKeyOutcome,
    ContextMenuMetrics,
};
use glint::dropdown::DropdownMenu;
use glint::motion::{press_morph_spring, Spring};
use glint::render::slider::{fraction_at, Slider};
use glint::render::{icon_vcenter, text_vcenter, FontFamily, Rgba, TextAnchor};
use glint::SlideView;
use palette::{hex, parse_hex, rgb_to_hsl, ColorEditor, Format};

/// Module, name, icon and the title of its page in `BAR_MODULE_PAGES`.
const MODULES: &[(FullModuleKey, &str, &str, &str)] = &[
    (FullModuleKey::Start, "Launcher", "apps", ""),
    (
        FullModuleKey::Workspaces,
        "Workspaces",
        "space_dashboard",
        "Workspaces",
    ),
    (FullModuleKey::Window, "Window title", "web_asset", "Active window"),
    (FullModuleKey::Apps, "Open apps", "stacks", ""),
    (FullModuleKey::Media, "Media", "music_note", "Media"),
    (FullModuleKey::Tray, "System tray", "expand_more", "System tray"),
    (FullModuleKey::Clock, "Clock", "schedule", "Clock"),
    (
        FullModuleKey::Notifications,
        "Notifications",
        "notifications",
        "Notifications",
    ),
    (FullModuleKey::System, "System", "tune", "System controls"),
    (FullModuleKey::Privacy, "Privacy", "privacy_tip", ""),
    (FullModuleKey::Power, "Power", "power_settings_new", ""),
];

fn module_info(key: FullModuleKey) -> (&'static str, &'static str, &'static str) {
    MODULES
        .iter()
        .find_map(|&(id, name, icon, section)| (key == id).then_some((name, icon, section)))
        .unwrap_or((key.id(), "toolbar", ""))
}

/// Settings shown under one heading in the edit panel.
type Group = (&'static str, &'static [&'static str]);

const BAR_STYLE_GROUPS: &[Group] = &[
    ("Style", &["barStyle", "barPosition"]),
    (
        "Size and spacing",
        &[
            "barHeight",
            "barContentScale",
            "barTopMargin",
            "barSideMargin",
            "barSpacing",
            "barZoneGap",
        ],
    ),
    (
        "Shape",
        &[
            shell_prefs::BAR_RADIUS_KEY,
            "barFullCorner",
            "barNotchFlare",
            "barNotchEdge",
            "barJoinDividers",
        ],
    ),
];

const BAR_BEHAVIOR_GROUPS: &[Group] = &[
    ("Opening", &["barAutoHide", "barPanelPlacement", "barPopupGap"]),
    ("Motion", &["barHoverGrow", "barMotionScale"]),
];

const DOCK_STYLE_GROUPS: &[Group] = &[
    ("Style", &["dockStyle", "dockNotchFlare", "dockSplitGap"]),
    (
        "Size and spacing",
        &[
            "dockIconSize",
            "dockIconPadding",
            "dockSpacing",
            "dockRadius",
            "dockBottomMargin",
        ],
    ),
    ("Indicators", &["dockShowIndicators", "dockIndicatorMode"]),
];

const DOCK_BEHAVIOR_GROUPS: &[Group] = &[
    (
        "Opening",
        &[
            "dockHideMode",
            "dockShowRunning",
            "dockMultiClick",
            "dockHideLauncher",
        ],
    ),
    (
        "Hover",
        &[
            "dockShowTooltips",
            "dockHoverEffect",
            "dockMagnify",
            "dockMagnifyScale",
            "dockMagnifyWidth",
        ],
    ),
];

fn group_rows(page: Page, keys: &[&str]) -> Vec<PrefRow> {
    keys.iter()
        .filter_map(|key| {
            page.schema()
                .sections
                .iter()
                .flat_map(|section| section.rows)
                .find(|row| row.control.key() == *key)
                .copied()
        })
        .collect()
}

/// Everything on a module's own page except its show/hide switch.
fn module_rows(key: FullModuleKey) -> Vec<PrefRow> {
    if key == FullModuleKey::Apps {
        return shell_prefs::BAR_APPS_ROWS.to_vec();
    }
    let page = module_info(key).2;
    prefs::BAR_MODULE_PAGES
        .iter()
        .filter(|entry| entry.title == page)
        .flat_map(|entry| entry.sections)
        .filter(|section| section.title != "Visibility")
        .flat_map(|section| section.rows)
        .copied()
        .collect()
}

fn module_for_id(id: &str) -> Option<FullModuleKey> {
    MODULES
        .iter()
        .find_map(|&(key, ..)| (key.id() == id).then_some(key))
}

fn module_zone(look: &LookConfig, key: FullModuleKey) -> BarZone {
    if look.bar.layout.left.iter().any(|id| id == key.id()) {
        BarZone::Left
    } else if look.bar.layout.center.iter().any(|id| id == key.id()) {
        BarZone::Center
    } else {
        BarZone::Right
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Bar,
    Dock,
}

impl Page {
    fn schema(self) -> &'static PrefPage {
        match self {
            Self::Bar => &shell_prefs::BAR_PAGE,
            Self::Dock => &shell_prefs::DOCK_PAGE,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Tab {
    #[default]
    Main,
    Style,
    Behavior,
}

#[derive(Clone)]
enum View {
    Home,
    Module(FullModuleKey),
    #[allow(dead_code)]
    Choices(PrefRow),
    Color(ColorEditor),
}

#[derive(Clone, PartialEq)]
enum Action {
    Close,
    Back,
    Tab(Tab),
    Toggle(&'static str, bool),
    Module(FullModuleKey),
    TryModule(FullModuleKey),
    Join(FullModuleKey, FullModuleKey),
    MoveModule(FullModuleKey, BarZone),
    Choices(&'static str),
    SetChoice(&'static str, &'static str),
    Number(PrefControl),
    ResetBar,
    Launcher,
    OpenColor,
    ColorMode(Format),
    ColorField(usize),
    ColorPlane,
    ColorHue,
    Swatch([u8; 3]),
    PickFromScreen,
    Copy,
    Apply,
}

struct Dropdown {
    key: &'static str,
    anchor: Rect,
    widget: DropdownMenu,
}

struct ColorPopup {
    editor: ColorEditor,
    anchor: Rect,
    anchor_dirty: bool,
    rect: Rect,
    reveal: Reveal,
}

struct HeaderSnapshot {
    title: String,
    subtitle: String,
    icon: &'static str,
    back: bool,
}

struct HeaderTransition {
    from: HeaderSnapshot,
    reveal: Reveal,
    dir: f32,
}

fn dropdown_metrics() -> ContextMenuMetrics {
    ContextMenuMetrics {
        pad: 4.0,
        row_h: 32.0,
        sep_h: 7.0,
        heading_h: 22.0,
        radius: 14.0,
        icon_size: 16.0,
        font_size: 13.0,
        hint_size: 11.5,
        min_w: 128.0,
        max_w: 240.0,
    }
}

pub(super) struct SurfaceSheet {
    page: Page,
    open: bool,
    tab: Tab,
    view: View,
    stack: Vec<(View, f32)>,
    reveal: Reveal,
    content: Reveal,

    tab_slides: SlideView,

    detail_slides: SlideView,

    detail_view: Option<View>,

    scrolls: [f32; 3],

    content_dir: f32,
    scroll: f32,
    scroll_target: f32,
    hit: Vec<(Rect, Action)>,
    bounds: Option<Rect>,
    max_scroll: f32,
    hover: Option<Action>,
    focus: Option<Action>,
    switches: HashMap<&'static str, Reveal>,

    press_radii: HashMap<String, (Spring, f32)>,

    pill_rects: HashMap<&'static str, Rect>,

    header_last: Option<HeaderSnapshot>,
    header_tx: Option<HeaderTransition>,
    dropdown: Option<Dropdown>,
    color_popup: Option<ColorPopup>,
    pressed: Option<Action>,
    slider: Option<(PrefControl, f32)>,
    copied: bool,
    return_to_settings: bool,
}

impl Default for SurfaceSheet {
    fn default() -> Self {
        Self {
            page: Page::Bar,
            open: false,
            tab: Tab::Main,
            view: View::Home,
            stack: Vec::new(),
            reveal: Reveal::default(),
            content: Reveal::new(1.0),
            tab_slides: SlideView::horizontal(3),
            detail_slides: SlideView::horizontal(2).with_duration(0.28),
            detail_view: None,
            scrolls: [0.0; 3],
            content_dir: 1.0,
            scroll: 0.0,
            scroll_target: 0.0,
            hit: Vec::new(),
            bounds: None,
            max_scroll: 0.0,
            hover: None,
            focus: None,
            switches: HashMap::new(),
            press_radii: HashMap::new(),
            pill_rects: HashMap::new(),
            header_last: None,
            header_tx: None,
            dropdown: None,
            color_popup: None,
            pressed: None,
            slider: None,
            copied: false,
            return_to_settings: false,
        }
    }
}

fn tab_index(tab: Tab) -> usize {
    match tab {
        Tab::Main => 0,
        Tab::Style => 1,
        Tab::Behavior => 2,
    }
}

fn tab_at(index: usize) -> Tab {
    match index {
        1 => Tab::Style,
        2 => Tab::Behavior,
        _ => Tab::Main,
    }
}

impl SurfaceSheet {
    fn reset_scroll(&mut self, scroll: f32) {
        self.scroll = scroll;
        self.scroll_target = scroll;
        self.scrolls[tab_index(self.tab)] = scroll;
        self.content.snap_to(0.0);
        self.hover = None;
        self.focus = None;
    }

    fn push(&mut self, view: View) {
        self.dropdown = None;
        self.color_popup = None;
        self.content_dir = 1.0;
        let was_home = matches!(self.view, View::Home);
        self.detail_view = Some(view.clone());
        self.stack
            .push((std::mem::replace(&mut self.view, view), self.scroll_target));
        if was_home {
            self.detail_slides.set_page(1);
            self.scroll = 0.0;
            self.scroll_target = 0.0;
            self.content.snap_to(1.0);
            self.hover = None;
            self.focus = None;
        } else {
            self.reset_scroll(0.0);
        }
    }

    fn back(&mut self) {
        if let Some((view, scroll)) = self.stack.pop() {
            let to_home = matches!(view, View::Home);
            if !to_home {
                self.detail_view = Some(view.clone());
            }
            self.view = view;
            self.content_dir = -1.0;
            if to_home {
                self.detail_slides.set_page(0);
                self.scroll = scroll;
                self.scroll_target = scroll;
                self.content.snap_to(1.0);
                self.hover = None;
                self.focus = None;
            } else {
                self.reset_scroll(scroll);
            }
        } else {
            self.open = false;
        }
    }

    fn switch_tab(&mut self, tab: Tab) {
        if self.tab == tab {
            return;
        }
        self.scrolls[tab_index(self.tab)] = self.scroll_target;
        self.tab = tab;
        self.tab_slides.set_page(tab_index(tab));
        self.scroll = self.scrolls[tab_index(tab)];
        self.scroll_target = self.scroll;
        self.content_dir = char_dir(self.tab_slides.position(), tab_index(tab) as f32);
        self.content.snap_to(1.0);
        self.hover = None;
        self.focus = None;
        self.dropdown = None;
        self.color_popup = None;
    }

    fn bounds(&self, look: &LookConfig, screen: (f32, f32)) -> Rect {
        let (w, h) = screen;
        let dp = |n| look.dp(n);
        let width = dp(452.0).min((w - dp(24.0)).max(1.0));
        let top = if look.bar.enabled && look.bar.position != "bottom" {
            dp(62.0)
        } else {
            dp(12.0)
        }
        .min(h * 0.16);
        let bottom = if look.bar.enabled && look.bar.position == "bottom" {
            dp(62.0)
        } else {
            dp(12.0)
        };
        Rect {
            x: dp(12.0) - (1.0 - self.reveal.value) * (width + dp(36.0)),
            y: top,
            w: width,
            h: (h - top - bottom).max(1.0),
        }
    }
}

fn char_dir(from: f32, to: f32) -> f32 {
    if to < from {
        -1.0
    } else {
        1.0
    }
}

impl SurfaceSheet {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
}

impl App {
    pub(in crate::wayland) fn open_surface_edit_options(&mut self, kind: &str) {
        let page = if kind == "dock" {
            Page::Dock
        } else {
            Page::Bar
        };
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.close_panel();
            widgets.adapter.input.close_menu();
            widgets.adapter.input.close_desktop_menu();
        }
        let sheet = &mut self.surface_edit.sheet;
        sheet.return_to_settings = false;
        if sheet.open && sheet.page == page {
            sheet.open = false;
        } else {
            sheet.page = page;
            sheet.open = true;
            sheet.tab = Tab::Main;
            sheet.view = View::Home;
            sheet.stack.clear();
            sheet.tab_slides.snap_to(0);
            sheet.detail_slides.snap_to(0);
            sheet.detail_view = None;
            sheet.scrolls = [0.0; 3];
            sheet.dropdown = None;
            sheet.color_popup = None;
            sheet.reset_scroll(0.0);
        }
        sheet.pressed = None;
        sheet.slider = None;
        self.mark_widgets_dirty();
    }

    pub(super) fn open_bar_module_editor(&mut self, key: FullModuleKey) {
        if !self.surface_edit.sheet.open || self.surface_edit.sheet.page != Page::Bar {
            self.open_surface_edit_options("bar");
        }
        let sheet = &mut self.surface_edit.sheet;
        if !matches!(sheet.view, View::Module(selected) if selected == key) {
            sheet.view = View::Home;
            sheet.stack.clear();
            sheet.tab = Tab::Main;
            sheet.tab_slides.snap_to(0);
            sheet.push(View::Module(key));
        }
        self.mark_widgets_dirty();
    }

    pub(in crate::wayland) fn open_desktop_palette(&mut self) {
        let value = self
            .prefs
            .extra
            .get("paletteLastColor")
            .and_then(serde_json::Value::as_str)
            .and_then(parse_hex)
            .unwrap_or(self.motion.theme().primary);
        let sheet = &mut self.surface_edit.sheet;
        sheet.stack.clear();
        sheet.return_to_settings = false;
        sheet.open = true;
        sheet.copied = false;
        let view = View::Color(ColorEditor::new(value, false));
        sheet.detail_view = Some(view.clone());
        sheet.detail_slides.snap_to(1);
        sheet.view = view;
        sheet.reset_scroll(0.0);
        self.sync_widget_surface_mode();
        self.mark_widgets_dirty();
    }

    pub(in crate::wayland) fn surface_sheet_region(&self) -> Option<[i32; 4]> {
        let sheet = &self.surface_edit.sheet;
        let r = sheet.bounds.filter(|_| sheet.open)?;
        Some([
            r.x.floor() as i32,
            r.y.floor() as i32,
            r.w.ceil() as i32,
            r.h.ceil() as i32,
        ])
    }

    pub(super) fn outline_preview(&self) -> Option<[u8; 3]> {
        let sheet = &self.surface_edit.sheet;
        if !sheet.open {
            return None;
        }
        match &sheet.view {
            View::Color(color) if color.outline => Some(color.rgb()),
            _ => sheet
                .color_popup
                .as_ref()
                .filter(|p| p.editor.outline)
                .map(|p| p.editor.rgb()),
        }
    }

    fn leave_surface_view(&mut self, close: bool) {
        if self.surface_edit.sheet.return_to_settings {
            self.finish_widget_edit();
        } else if close {
            self.close_surface_sheet();
        } else {
            self.surface_edit.sheet.back();
        }
    }

    pub(in crate::wayland) fn close_surface_sheet(&mut self) {
        self.surface_edit.sheet.open = false;
        self.surface_edit.sheet.pressed = None;
        self.surface_edit.sheet.slider = None;
        self.surface_edit.sheet.dropdown = None;
        self.surface_edit.sheet.color_popup = None;
    }

    pub(in crate::wayland) fn surface_sheet_open(&self) -> bool {
        self.surface_edit.sheet.open
    }

    pub(in crate::wayland) fn surface_sheet_animating(&self) -> bool {
        let sheet = &self.surface_edit.sheet;
        !sheet.reveal.settled()
            || !sheet.content.settled()
            || sheet.tab_slides.is_animating()
            || sheet.detail_slides.is_animating()
            || sheet.header_tx.is_some()
            || (sheet.scroll - sheet.scroll_target).abs() > 0.2
            || sheet
                .dropdown
                .as_ref()
                .is_some_and(|d| d.widget.is_animating())
            || sheet
                .color_popup
                .as_ref()
                .is_some_and(|p| !p.reveal.settled())
            || sheet.press_radii.values().any(|(s, _)| !s.is_settled())
            || sheet.switches.values().any(|r| !r.settled())
    }

    pub(in crate::wayland) fn advance_surface_sheet(&mut self, dt: f32) {
        let sheet = &mut self.surface_edit.sheet;
        let rate = if self.motion.reduced {
            0.0
        } else {
            self.look.ms(1000.0) / 1_000_000.0
        };
        let previous = (sheet.reveal.value, sheet.content.value);
        sheet
            .reveal
            .retarget(f32::from(sheet.open), 340.0, 210.0, rate);
        sheet.content.retarget(1.0, 210.0, 120.0, rate);
        let mut moving = !sheet.reveal.settled()
            || !sheet.content.settled()
            || previous != (sheet.reveal.value, sheet.content.value)
            || (sheet.scroll - sheet.scroll_target).abs() > 0.1;
        let style = glint::motion::active_style();
        let enter = style.enter_control_points();
        let exit = style.exit_control_points();
        sheet.reveal.step(dt, enter, exit);
        sheet.content.step(dt, enter, exit);
        if self.motion.reduced {
            sheet.tab_slides.reduced_motion = true;
            sheet.detail_slides.reduced_motion = true;
        }
        moving |= sheet.tab_slides.advance(dt);
        moving |= sheet.tab_slides.is_animating();
        moving |= sheet.detail_slides.advance(dt);
        moving |= sheet.detail_slides.is_animating();
        if !sheet.detail_slides.is_animating()
            && sheet.detail_slides.page() == 0
            && matches!(sheet.view, View::Home)
        {
            sheet.detail_view = None;
        }
        let pressed_key = sheet.pressed.as_ref().and_then(action_spring_key);
        let open_choice_key = sheet
            .dropdown
            .as_ref()
            .filter(|d| d.widget.is_open())
            .map(|d| format!("choice:{}", d.key));
        for (key, (spring, _)) in &mut sheet.press_radii {
            let active = pressed_key.as_deref() == Some(key.as_str())
                || open_choice_key.as_deref() == Some(key.as_str());
            let target = f32::from(active);
            if (spring.target() - target).abs() > 0.001 {
                spring.retarget(target);
            }
            if !spring.is_settled() {
                if self.motion.reduced {
                    spring.snap();
                } else {
                    spring.step(dt);
                }
                moving = true;
            }
        }
        if let Some(key) = pressed_key {
            sheet
                .press_radii
                .entry(key)
                .or_insert_with(|| (press_morph_spring(0.0, 32.0).with_target(1.0), 32.0));
            moving = true;
        }
        if let Some(key) = open_choice_key {
            sheet
                .press_radii
                .entry(key)
                .or_insert_with(|| (press_morph_spring(0.0, 32.0).with_target(1.0), 32.0));
            moving = true;
        }
        if let Some(dropdown) = &mut sheet.dropdown {
            moving |= dropdown.widget.advance(dt);
        }
        if let Some(tx) = &mut sheet.header_tx {
            let prev = tx.reveal.value;
            tx.reveal.retarget(1.0, 240.0, 180.0, rate);
            tx.reveal.step(dt, enter, exit);
            moving |= prev != tx.reveal.value || !tx.reveal.settled();
            if tx.reveal.settled() {
                sheet.header_tx = None;
            }
        }
        if let Some(popup) = &mut sheet.color_popup {
            let previous = popup.reveal.value;
            popup.reveal.retarget(1.0, 260.0, 160.0, rate);
            popup.reveal.step(dt, enter, exit);
            moving |= previous != popup.reveal.value || !popup.reveal.settled();
        }
        for (key, tween) in &mut sheet.switches {
            let on = prefs::current_bool_with(&self.look, &self.prefs.extra, key).unwrap_or(false);
            let previous = tween.value;
            tween.retarget(f32::from(on), 210.0, 180.0, rate);
            tween.step(dt, enter, exit);
            moving |= previous != tween.value;
        }
        let distance = sheet.scroll_target - sheet.scroll;
        sheet.scroll = if rate == 0.0 || distance.abs() < 0.2 {
            sheet.scroll_target
        } else {
            sheet.scroll + distance * (1.0 - (-dt * 24.0).exp())
        };
        if moving {
            self.mark_widgets_dirty();
        }
    }

    pub(in crate::wayland) fn surface_sheet_scene(
        &mut self,
        w: f32,
        h: f32,
    ) -> (Scene, Scene, Scene) {
        let mut chrome = Scene::new([0.0; 4]);
        let mut body = Scene::new([0.0; 4]);
        let mut popup = Scene::new([0.0; 4]);
        let sheet = &mut self.surface_edit.sheet;
        sheet.hit.clear();
        sheet.pill_rects.clear();
        sheet.bounds = None;
        if sheet.reveal.value <= 0.005 {
            return (chrome, body, popup);
        }
        let look = &self.look;
        let theme = self.motion.theme();
        let bounds = sheet.bounds(look, (w, h));
        sheet.bounds = Some(bounds);
        let dp = |n| look.dp(n);
        let alpha = (sheet.reveal.value * 1.4).min(1.0);
        let panel = sheet.page.schema();
        let (title, subtitle) = match &sheet.view {
            View::Home => match sheet.page {
                Page::Bar => ("Bar", "Arrange your modules and shape the bar"),
                Page::Dock => ("Dock", "Arrange your apps and shape the dock"),
            },
            View::Module(key) => (module_info(*key).0, "Bar module"),
            View::Choices(row) => (row.title, panel.title),
            View::Color(editor) if editor.outline => {
                ("Outline colour", "Shared by the bar and dock")
            }
            View::Color(_) => ("Colour palette", "Mix a colour or pick one from your theme"),
        };

        let glass = if look.glass_alpha.is_finite() {
            look.glass_alpha.clamp(0.72, 0.90)
        } else {
            0.84
        };

        let popup_glass = if look.glass_alpha.is_finite() {
            look.glass_alpha.clamp(0.55, 0.86)
        } else {
            0.72
        };
        chrome.outlined_round_rect(
            bounds.x,
            bounds.y,
            bounds.w,
            bounds.h,
            dp(28.0),
            1.0,
            ink(theme.surface_container, alpha * glass),
            ink(theme.outline_variant, alpha * 0.55),
        );
        let cur_icon = if !sheet.stack.is_empty() {
            "arrow_back"
        } else if matches!(sheet.view, View::Color(_)) {
            "palette"
        } else {
            panel.icon
        };
        let cur_header = HeaderSnapshot {
            title: title.to_owned(),
            subtitle: subtitle.to_owned(),
            icon: cur_icon,
            back: !sheet.stack.is_empty(),
        };
        if let Some(prev) = &sheet.header_last {
            if prev.title != cur_header.title
                || prev.subtitle != cur_header.subtitle
                || prev.icon != cur_header.icon
            {
                let dir = if sheet.content_dir < 0.0 { -1.0 } else { 1.0 };
                sheet.header_tx = Some(HeaderTransition {
                    from: HeaderSnapshot {
                        title: prev.title.clone(),
                        subtitle: prev.subtitle.clone(),
                        icon: prev.icon,
                        back: prev.back,
                    },
                    reveal: Reveal::new(0.0),
                    dir,
                });
            }
        }
        sheet.header_last = Some(cur_header);

        let badge = rect(bounds.x + dp(20.0), bounds.y + dp(20.0), dp(46.0), dp(46.0));
        let back_t = sheet_press_t(&sheet.press_radii, "back");
        let badge_radius = if !sheet.stack.is_empty() {
            (dp(17.0) + (dp(12.0) - dp(17.0)) * back_t).max(dp(8.0))
        } else {
            dp(17.0)
        };
        chip(
            &mut chrome,
            badge,
            badge_radius,
            ink(
                if !sheet.stack.is_empty() && sheet.hover == Some(Action::Back) {
                    lerp_rgb(theme.primary_container, theme.on_primary_container, 0.10)
                } else {
                    theme.primary_container
                },
                alpha,
            ),
        );
        if !sheet.stack.is_empty() {
            sheet.hit.push((badge, Action::Back));
        }
        let close = rect(
            bounds.right() - dp(56.0),
            badge.y + dp(4.0),
            dp(36.0),
            dp(36.0),
        );
        let close_t = sheet_press_t(&sheet.press_radii, "close");
        let close_radius = size_morph_radius(close.h, close_t);
        if sheet.hover == Some(Action::Close) || close_t > 0.01 {
            chip(
                &mut chrome,
                close,
                close_radius,
                ink(
                    theme.on_surface,
                    alpha * if close_t > 0.01 { 0.16 } else { 0.09 },
                ),
            );
        }
        glyph(
            &mut chrome,
            close,
            "close",
            dp(20.0),
            ink(theme.on_surface_variant, alpha),
        );
        sheet.hit.push((close, Action::Close));
        let header_w = close.x - badge.right() - dp(22.0);
        let slide_dist = dp(14.0);
        let draw_header = |scene: &mut Scene, icon: &str, t: &str, sub: &str, dx: f32, a: f32| {
            if a <= 0.004 {
                return;
            }
            glyph(
                scene,
                rect(badge.x + dx * 0.35, badge.y, badge.w, badge.h),
                icon,
                dp(23.0),
                ink(theme.on_primary_container, alpha * a),
            );
            label(
                scene,
                badge.right() + dp(14.0) + dx,
                badge.y + dp(14.0),
                t,
                dp(22.0),
                650,
                ink(theme.on_surface, alpha * a),
                header_w,
            );
            label(
                scene,
                badge.right() + dp(14.0) + dx,
                badge.y + dp(37.0),
                sub,
                dp(12.0),
                450,
                ink(theme.on_surface_variant, alpha * a),
                header_w,
            );
        };
        if let Some(tx) = &sheet.header_tx {
            let p = tx.reveal.value.clamp(0.0, 1.0);
            let dir = tx.dir;
            draw_header(
                &mut chrome,
                tx.from.icon,
                &tx.from.title,
                &tx.from.subtitle,
                -dir * slide_dist * p,
                1.0 - p,
            );
            draw_header(
                &mut chrome,
                cur_icon,
                title,
                subtitle,
                dir * slide_dist * (1.0 - p),
                p,
            );
        } else {
            draw_header(&mut chrome, cur_icon, title, subtitle, 0.0, 1.0);
        }

        let home_pos = (1.0 - sheet.detail_slides.position().clamp(0.0, 1.0)).clamp(0.0, 1.0);
        let home = home_pos > 0.5 && matches!(sheet.view, View::Home);
        let x = badge.x;
        let width = (bounds.w - dp(40.0)).max(1.0);
        let tabs = rect(x, badge.bottom() + dp(16.0), width, dp(40.0));
        if home_pos > 0.005 {
            let tab_alpha = alpha * home_pos;
            chip(
                &mut chrome,
                tabs,
                dp(20.0),
                ink(theme.surface_container_high, tab_alpha * 0.9),
            );
            let names = match sheet.page {
                Page::Bar => ["Modules", "Appearance", "Behaviour"],
                Page::Dock => ["Dock", "Appearance", "Behaviour"],
            };

            let seg_w = tabs.w / 3.0;
            let pos = sheet.tab_slides.position().clamp(0.0, 2.0);
            let lo = (pos.floor() as usize).min(2);
            let hi = (lo + 1).min(2);
            let frac = (pos - lo as f32).clamp(0.0, 1.0);
            let pill_x = tabs.x + seg_w * (lo as f32 + frac * (hi - lo) as f32);
            chip(
                &mut chrome,
                rect(
                    pill_x + dp(3.0),
                    tabs.y + dp(3.0),
                    (seg_w - dp(6.0)).max(1.0),
                    (tabs.h - dp(6.0)).max(1.0),
                ),
                dp(17.0),
                ink(theme.secondary_container, tab_alpha),
            );
            for (i, tab) in [Tab::Main, Tab::Style, Tab::Behavior]
                .into_iter()
                .enumerate()
            {
                let r = rect(x + tabs.w * i as f32 / 3.0, tabs.y, tabs.w / 3.0, tabs.h);
                let selected = (pos.round() as usize) == i;
                if !selected && sheet.hover == Some(Action::Tab(tab)) {
                    chip(
                        &mut chrome,
                        rect(
                            r.x + dp(3.0),
                            r.y + dp(3.0),
                            (r.w - dp(6.0)).max(1.0),
                            (r.h - dp(6.0)).max(1.0),
                        ),
                        dp(17.0),
                        ink(theme.on_surface, tab_alpha * 0.07),
                    );
                }
                centered(
                    &mut chrome,
                    r,
                    names[i],
                    dp(13.0),
                    ink(
                        if selected {
                            theme.on_secondary_container
                        } else {
                            theme.on_surface_variant
                        },
                        tab_alpha,
                    ),
                );
                if home {
                    sheet.hit.push((r, Action::Tab(tab)));
                }
            }
        }
        let clip_top = badge.bottom()
            + dp(16.0)
            + (dp(40.0) + dp(12.0)) * home_pos
            + dp(2.0) * (1.0 - home_pos);
        let viewport = rect(
            bounds.x,
            clip_top,
            bounds.w,
            (bounds.bottom() - clip_top - dp(14.0)).max(1.0),
        );
        body.clip = Some([viewport.x, viewport.y, viewport.w, viewport.h]);
        let content_alpha = alpha * (0.55 + 0.45 * sheet.content.value);
        let dropdown_chevron: Option<(&'static str, f32)> = sheet
            .dropdown
            .as_ref()
            .map(|d| (d.key, d.widget.chevron().progress()));
        let dropdown_open_key: Option<&'static str> = sheet
            .dropdown
            .as_ref()
            .filter(|d| d.widget.is_open())
            .map(|d| d.key);
        let mut active_max_scroll = 0.0f32;
        let detail_pages: Vec<usize> = sheet.detail_slides.visible_range().collect();
        let active_detail = if sheet.detail_slides.page() == 0 && !matches!(sheet.view, View::Home)
        {
            Some(&sheet.view)
        } else {
            sheet
                .detail_view
                .as_ref()
                .or_else(|| (!matches!(sheet.view, View::Home)).then_some(&sheet.view))
        };
        let home_scroll_saved = if matches!(sheet.view, View::Home) {
            sheet.scroll
        } else {
            sheet.scrolls[tab_index(sheet.tab)]
        };
        let intersect_clip = |page_rect: Rect| Rect {
            x: page_rect.x.max(viewport.x),
            y: page_rect.y.max(viewport.y),
            w: (page_rect.right().min(viewport.right()) - page_rect.x.max(viewport.x)).max(0.0),
            h: (page_rect.bottom().min(viewport.bottom()) - page_rect.y.max(viewport.y)).max(0.0),
        };
        for detail_idx in detail_pages {
            let outer_rect = sheet.detail_slides.page_rect(detail_idx, viewport);
            if detail_idx == 0 {

                let pages: Vec<usize> = sheet.tab_slides.visible_range().collect();
                for page_idx in pages {
                    let page_rect = sheet.tab_slides.page_rect(page_idx, outer_rect);
                    let scroll_p = if page_idx == tab_index(sheet.tab) {
                        home_scroll_saved
                    } else {
                        sheet.scrolls[page_idx]
                    };
                    let top_p = page_rect.y + dp(2.0) - scroll_p;
                    let hit_viewport = intersect_clip(page_rect);
                    let mut form = Form {
                        scene: &mut body,
                        theme,
                        look,
                        alpha: if matches!(sheet.view, View::Home) {
                            alpha
                        } else {
                            alpha * 0.9
                        },
                        x: page_rect.x + dp(20.0),
                        width,
                        y: top_p,
                        viewport: hit_viewport,
                        hit: &mut sheet.hit,
                        hover: sheet.hover.as_ref(),
                        pressed: sheet.pressed.as_ref(),
                        prefs: &self.prefs.extra,
                        slider: sheet.slider,
                        switches: &mut sheet.switches,
                        press_radii: &sheet.press_radii,
                        pill_rects: &mut sheet.pill_rects,
                        dropdown_chevron,
                        dropdown_open_key,
                        group: None,
                    };
                    form.home(sheet.page, tab_at(page_idx));
                    if matches!(sheet.view, View::Home) && page_idx == tab_index(sheet.tab) {
                        active_max_scroll = (form.y - top_p + dp(4.0) - viewport.h).max(0.0);
                    }
                }
            } else if let Some(view) = active_detail {
                let scroll_d = if matches!(sheet.view, View::Home) {
                    0.0
                } else {
                    sheet.scroll
                };
                let slide_offset = if matches!(sheet.view, View::Home) {
                    0.0
                } else {
                    sheet.content_dir * (1.0 - sheet.content.value) * dp(20.0)
                };
                let top = outer_rect.y + dp(2.0) - scroll_d;
                let hit_viewport = intersect_clip(outer_rect);
                let mut form = Form {
                    scene: &mut body,
                    theme,
                    look,
                    alpha: content_alpha,
                    x: outer_rect.x + dp(20.0) + slide_offset,
                    width,
                    y: top,
                    viewport: hit_viewport,
                    hit: &mut sheet.hit,
                    hover: sheet.hover.as_ref(),
                    pressed: sheet.pressed.as_ref(),
                    prefs: &self.prefs.extra,
                    slider: sheet.slider,
                    switches: &mut sheet.switches,
                    press_radii: &sheet.press_radii,
                    pill_rects: &mut sheet.pill_rects,
                    dropdown_chevron,
                    dropdown_open_key,
                    group: None,
                };
                match view {
                    View::Home => {}
                    View::Module(key) => form.module(*key),
                    View::Choices(row) => form.choices(*row),
                    View::Color(editor) => form.color(editor, sheet.copied),
                }
                if !matches!(sheet.view, View::Home) {
                    active_max_scroll = (form.y - top + dp(4.0) - viewport.h).max(0.0);
                }
            }
        }
        sheet.max_scroll = active_max_scroll;
        sheet.scroll_target = sheet.scroll_target.clamp(0.0, sheet.max_scroll);
        if matches!(sheet.view, View::Home) {
            sheet.scrolls[tab_index(sheet.tab)] = sheet.scroll_target;
        }

        if let Some(dropdown) = &mut sheet.dropdown {
            if dropdown.widget.is_open() {
                if let Some(&pill) = sheet.pill_rects.get(dropdown.key) {
                    dropdown.anchor = pill;
                } else if let Some((r, _)) = sheet
                    .hit
                    .iter()
                    .find(|(_, a)| *a == Action::Choices(dropdown.key))
                    .cloned()
                {
                    dropdown.anchor = r;
                }
                let scale = look.dp(1.0);
                let metrics = dropdown_metrics();
                let (menu_w, _) = dropdown.widget.menu().measure(scale, &metrics);

                let anchor_x = (dropdown.anchor.right() - menu_w).max(bounds.x + dp(12.0));
                dropdown.widget.reposition(
                    (anchor_x, dropdown.anchor.bottom() + dp(4.0)),
                    bounds,
                    scale,
                    &metrics,
                );
                let theme_copy = *theme;
                dropdown
                    .widget
                    .paint_popup(&mut popup, scale, &metrics, &theme_copy, popup_glass);
            }
        }
        if let Some(color_popup) = &mut sheet.color_popup {
            if let Some((r, _)) = sheet
                .hit
                .iter()
                .find(|(_, a)| *a == Action::OpenColor)
                .cloned()
            {
                color_popup.anchor = r;
                color_popup.anchor_dirty = false;
            }
            let anchor = color_popup.anchor;
            let pw = dp(372.0).min(bounds.w - dp(24.0)).max(dp(200.0));
            let ph = dp(560.0).min(bounds.h - dp(24.0)).max(dp(300.0));
            let px = anchor.x.clamp(
                bounds.x + dp(12.0),
                (bounds.right() - pw - dp(12.0)).max(bounds.x + dp(12.0)),
            );
            let py_below = anchor.bottom() + dp(8.0);
            let py = if py_below + ph <= bounds.bottom() - dp(12.0) {
                py_below
            } else if anchor.y - ph - dp(8.0) >= bounds.y + dp(12.0) {
                anchor.y - ph - dp(8.0)
            } else {
                (bounds.bottom() - ph - dp(12.0)).max(bounds.y + dp(12.0))
            };
            let prect = rect(px, py, pw, ph);
            color_popup.rect = prect;
            let reveal = color_popup.reveal.value.clamp(0.0, 1.0);
            let eased = glint::motion::active_style().emphasized_decel_curve(reveal);
            glint::widgets::shadow(
                &mut popup,
                prect,
                dp(28.0),
                glint::widgets::Elevation::High,
                theme,
            );
            chip(
                &mut popup,
                prect,
                dp(28.0),
                ink(theme.surface_container_high, alpha * popup_glass),
            );
            let mut temp = Scene::new([0.0; 4]);
            {
                let editor = &color_popup.editor;
                let mut form = Form {
                    scene: &mut temp,
                    theme,
                    look,
                    alpha: alpha * (0.35 + 0.65 * eased),
                    x: prect.x + dp(16.0),
                    width: (prect.w - dp(32.0)).max(1.0),
                    y: prect.y + dp(16.0),
                    viewport: prect,
                    hit: &mut sheet.hit,
                    hover: sheet.hover.as_ref(),
                    pressed: sheet.pressed.as_ref(),
                    prefs: &self.prefs.extra,
                    slider: sheet.slider,
                    switches: &mut sheet.switches,
                    press_radii: &sheet.press_radii,
                    pill_rects: &mut sheet.pill_rects,
                    dropdown_chevron,
                    dropdown_open_key,
                    group: None,
                };
                form.color(editor, sheet.copied);
            }
            let scale_in = 0.94 + 0.06 * eased;
            popup.append_scaled_transformed(
                &temp,
                (anchor.cx(), anchor.cy()),
                scale_in,
                (0.0, dp(6.0) * (1.0 - eased)),
                1.0,
            );
        }
        if sheet.max_scroll > 0.0 {
            let track = viewport.h - dp(8.0);
            let thumb = (track * viewport.h / (viewport.h + sheet.max_scroll)).max(dp(22.0));
            let y = viewport.y
                + dp(4.0)
                + (track - thumb) * (sheet.scroll / sheet.max_scroll).clamp(0.0, 1.0);
            chip(
                &mut body,
                rect(bounds.right() - dp(9.0), y, dp(3.0), thumb),
                dp(2.0),
                ink(theme.on_surface_variant, 0.5 * alpha),
            );
        }
        if let Some((r, _)) = sheet
            .hit
            .iter()
            .find(|(_, action)| Some(action) == sheet.focus.as_ref())
        {
            body.outlined_round_rect(
                r.x + 1.0,
                r.y + 1.0,
                (r.w - 2.0).max(0.0),
                (r.h - 2.0).max(0.0),
                look.rad(13.0),
                dp(2.0),
                [0.0; 4],
                ink(theme.primary, alpha),
            );
            if r.y < viewport.y {
                chrome.outlined_round_rect(
                    r.x + 1.0,
                    r.y + 1.0,
                    (r.w - 2.0).max(0.0),
                    (r.h - 2.0).max(0.0),
                    look.rad(13.0),
                    dp(2.0),
                    [0.0; 4],
                    ink(theme.primary, alpha),
                );
            }
        }
        (chrome, body, popup)
    }

    pub(in crate::wayland) fn surface_sheet_pointer(
        &mut self,
        event: &PointerEventKind,
        x: f32,
        y: f32,
    ) -> bool {
        let sheet = &mut self.surface_edit.sheet;
        if !sheet.open || self.surface_edit.drag.is_some() {
            return false;
        }
        let inside = sheet.bounds.is_some_and(|r| r.contains(x, y));
        let target = sheet
            .hit
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .cloned();
        let action = target.as_ref().map(|(_, a)| a.clone());

        if sheet.dropdown.as_ref().is_some_and(|d| d.widget.is_open()) {
            let scale = self.look.dp(1.0);
            let metrics = dropdown_metrics();
            match event {
                PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                    let before = sheet
                        .dropdown
                        .as_ref()
                        .and_then(|d| d.widget.menu().hover());
                    if let Some(dropdown) = &mut sheet.dropdown {
                        dropdown.widget.pointer_motion(x, y, scale, &metrics);
                    }
                    if before
                        != sheet
                            .dropdown
                            .as_ref()
                            .and_then(|d| d.widget.menu().hover())
                    {
                        self.mark_widgets_dirty();
                    }
                    return true;
                }
                PointerEventKind::Press {
                    button: BTN_LEFT, ..
                } => {
                    if let Some(dropdown) = &mut sheet.dropdown {
                        dropdown.widget.pointer_press(x, y, scale, &metrics);
                    }
                    self.mark_widgets_dirty();
                    return true;
                }
                PointerEventKind::Release {
                    button: BTN_LEFT, ..
                } => {
                    let activation = sheet.dropdown.as_mut().and_then(|dropdown| {
                        dropdown
                            .widget
                            .pointer_release(x, y, scale, &metrics)
                            .map(|id| (dropdown.key, id))
                    });
                    if let Some((key, id)) = activation {
                        self.save_look_preference(key, id.into());
                    }
                    self.mark_widgets_dirty();
                    return true;
                }
                PointerEventKind::Axis { .. } => {
                    if let Some(dropdown) = &mut sheet.dropdown {
                        dropdown.widget.close();
                    }
                    self.mark_widgets_dirty();
                    return true;
                }
                _ => return inside,
            }
        }
        match event {
            PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                if let Some(active) = sheet.pressed.as_ref().filter(|action| {
                    matches!(
                        action,
                        Action::Number(_) | Action::ColorPlane | Action::ColorHue
                    )
                }) {
                    let active = active.clone();
                    if let Some(&(r, _)) = sheet.hit.iter().find(|(_, a)| *a == active) {
                        self.adjust_surface_value(&active, r, x, y);
                    }
                    self.mark_widgets_dirty();
                    return true;
                }
                if sheet.hover != action {
                    sheet.hover = action;
                    self.mark_widgets_dirty();
                }
            }
            PointerEventKind::Leave { .. } => {
                sheet.hover = None;
                self.mark_widgets_dirty();
            }
            PointerEventKind::Axis { vertical, .. } if inside => {
                let delta = glint::scroll::axis_notches(
                    vertical.absolute,
                    vertical.discrete,
                    vertical.value120,
                );
                sheet.scroll_target =
                    (sheet.scroll_target + delta * self.look.dp(58.0)).clamp(0.0, sheet.max_scroll);
                if self.motion.reduced {
                    sheet.scroll = sheet.scroll_target;
                }
                self.mark_widgets_dirty();
                return true;
            }
            PointerEventKind::Press {
                button: BTN_LEFT, ..
            } if inside => {

                if sheet.color_popup.is_some()
                    && !matches!(
                        action,
                        Some(
                            Action::ColorMode(_)
                                | Action::ColorField(_)
                                | Action::ColorPlane
                                | Action::ColorHue
                                | Action::Swatch(_)
                                | Action::PickFromScreen
                                | Action::Copy
                                | Action::Apply
                        )
                    )
                {
                    let toggle = action == Some(Action::OpenColor);
                    sheet.color_popup = None;
                    if toggle {

                    }
                    self.mark_widgets_dirty();
                    return true;
                }
                sheet.pressed = action;
                sheet.focus = None;
                if let Some((r, a)) = target {
                    self.adjust_surface_value(&a, r, x, y);
                }
                self.mark_widgets_dirty();
                return true;
            }
            PointerEventKind::Release {
                button: BTN_LEFT, ..
            } => {
                if let Some(pressed) = sheet.pressed.take() {
                    if let Some((control, value)) = sheet.slider.take() {
                        self.save_look_preference(
                            control.key(),
                            prefs::encode_number(control, value),
                        );
                    } else if Some(&pressed) == action.as_ref() {
                        self.activate_surface_control(pressed);
                    }
                    self.mark_widgets_dirty();
                    return true;
                }
            }
            _ => {}
        }
        inside
    }

    fn adjust_surface_value(&mut self, action: &Action, r: Rect, x: f32, y: f32) {
        let sheet = &mut self.surface_edit.sheet;
        let fx = ((x - r.x) / r.w).clamp(0.0, 1.0);
        match action {
            Action::Number(control @ PrefControl::Number { min, max, step, .. }) => {

                let handle_w = self.look.dp(4.0);
                let fraction = fraction_at(r, handle_w, x);
                let fx = fraction;
                let value = min + ((max - min) * fx / step).round() * step;
                sheet.slider = Some((*control, value.clamp(*min, *max)));
            }
            Action::ColorPlane | Action::ColorHue => {
                let color = if let Some(popup) = &mut sheet.color_popup {
                    Some(&mut popup.editor)
                } else if let View::Color(color) = &mut sheet.view {
                    Some(color)
                } else {
                    None
                };
                if let Some(color) = color {
                    color.field = None;
                    color.error = false;
                    if *action == Action::ColorHue {
                        color.hsl[0] = fx * 359.99;
                    } else {
                        color.hsl[1] = fx;
                        color.hsl[2] = (1.0 - (y - r.y) / r.h).clamp(0.0, 1.0);
                    }
                    sheet.copied = false;
                }
            }
            _ => {}
        }
    }

    fn activate_surface_control(&mut self, action: Action) {
        let sheet = &mut self.surface_edit.sheet;
        match action {
            Action::Close => self.leave_surface_view(true),
            Action::Back => self.leave_surface_view(false),
            Action::Tab(tab) => sheet.switch_tab(tab),
            Action::Toggle(key, value) => self.save_look_preference(key, value.into()),
            Action::Module(key) => sheet.push(View::Module(key)),
            Action::TryModule(key) => match key {
                FullModuleKey::Start => self.open_launcher(),
                FullModuleKey::Workspaces => self.open_overview(),
                FullModuleKey::Media => self.toggle_media_dialog(),
                FullModuleKey::Clock => self.toggle_clock_dialog(),
                FullModuleKey::Notifications => self.toggle_notifications_center(),
                FullModuleKey::System => self.toggle_control_centre(),
                _ => {}
            },
            Action::Join(a, b) => self.toggle_surface_join(a.id(), b.id()),
            Action::MoveModule(key, zone) => {
                if module_zone(&self.look, key) != zone {
                    let mut zones = self.look.bar.layout.clone();
                    move_module(&mut zones, key.id(), zone, "", false);
                    let layout = serde_json::json!({ "left": zones.left, "center": zones.center, "right": zones.right });
                    self.save_look_preference("barLayout", layout.to_string().into());
                }
            }
            Action::Choices(key) => {
                if sheet
                    .dropdown
                    .as_ref()
                    .is_some_and(|d| d.key == key && d.widget.is_open())
                {
                    if let Some(dropdown) = &mut sheet.dropdown {
                        dropdown.widget.close();
                    }
                } else if let Some(row) = sheet
                    .page
                    .schema()
                    .sections
                    .iter()
                    .flat_map(|s| s.rows)
                    .chain(OUTLINE_ROWS)
                    .chain(
                        prefs::BAR_MODULE_PAGES
                            .iter()
                            .flat_map(|page| page.sections)
                            .flat_map(|section| section.rows),
                    )
                    .find(|r| r.control.key() == key)
                {
                    let PrefControl::Choice { options, .. } = row.control else {
                        return;
                    };
                    let current = shell_prefs::current_choice_with(&self.look, &self.prefs.extra, key)
                        .unwrap_or_default();
                    let entries: Vec<ContextMenuEntry> = options
                        .iter()
                        .map(|opt| {
                            ContextMenuEntry::item(opt.value, opt.label)
                                .checked(opt.value == current)
                        })
                        .collect();
                    let mut widget = DropdownMenu::new(entries);
                    widget.set_reduced_motion(self.motion.reduced);
                    let anchor = sheet
                        .hit
                        .iter()
                        .find(|(_, a)| *a == action)
                        .map(|(r, _)| *r)
                        .unwrap_or_else(|| {
                            sheet.bounds.unwrap_or(Rect {
                                x: 0.0,
                                y: 0.0,
                                w: 1.0,
                                h: 1.0,
                            })
                        });
                    let bounds = sheet.bounds.unwrap_or(Rect {
                        x: 0.0,
                        y: 0.0,
                        w: 1920.0,
                        h: 1080.0,
                    });
                    let scale = self.look.dp(1.0);

                    let focused = widget.entries().iter().position(
                        |e| matches!(e, ContextMenuEntry::Item(item) if item.id == current),
                    );
                    widget.open_at(
                        (anchor.x, anchor.bottom() + self.look.dp(4.0)),
                        bounds,
                        scale,
                        &dropdown_metrics(),
                        focused,
                    );
                    sheet.dropdown = Some(Dropdown {
                        key,
                        anchor,
                        widget,
                    });
                    sheet.color_popup = None;
                }
            }
            Action::SetChoice(key, value) => {
                sheet.back();
                self.activate_settings_hit(SettingsHit::PrefChoice(key, value));
            }
            Action::ResetBar => {
                let mut prefs = self.prefs_to_edit();
                for key in ["barLayout", "barJoins"].into_iter().chain(
                    MODULES
                        .iter()
                        .filter_map(|(key, ..)| module_visibility_key(*key)),
                ) {
                    prefs.extra.remove(key);
                }
                self.save_preferences_direct(prefs);
            }
            Action::Launcher => self.open_launcher(),
            Action::OpenColor => {
                if sheet.color_popup.is_some() {
                    sheet.color_popup = None;
                } else {
                    let rgb = parse_hex(&self.look.bar.outline_color)
                        .unwrap_or(self.motion.theme().primary);
                    sheet.copied = false;
                    sheet.dropdown = None;
                    let anchor = sheet
                        .hit
                        .iter()
                        .find(|(_, a)| *a == Action::OpenColor)
                        .map(|(r, _)| *r)
                        .unwrap_or_else(|| {
                            sheet.bounds.unwrap_or(Rect {
                                x: 0.0,
                                y: 0.0,
                                w: 1.0,
                                h: 1.0,
                            })
                        });
                    sheet.color_popup = Some(ColorPopup {
                        editor: ColorEditor::new(rgb, true),
                        anchor,
                        anchor_dirty: true,
                        rect: anchor,
                        reveal: Reveal::default(),
                    });
                }
            }
            color_action => {
                let in_popup = sheet.color_popup.is_some();
                let color = if let Some(popup) = &mut sheet.color_popup {
                    &mut popup.editor
                } else if let View::Color(color) = &mut sheet.view {
                    color
                } else {
                    return;
                };
                match color_action {
                    Action::ColorMode(format) if color.commit_field() => color.format = format,
                    Action::ColorField(index) if color.commit_field() => {
                        color.focus_field(index);
                    }
                    Action::Swatch(rgb) => {
                        color.hsl = rgb_to_hsl(rgb);
                        color.field = None;
                        color.error = false;
                        sheet.copied = false;
                    }
                    Action::PickFromScreen => {
                        self.pending_screenshot_mode = Some(screenshot::OverlayMode::Colour);
                        self.pending_colour_pick = Some(ColourPickTarget::BarEdit);
                        self.open_screenshot();
                        return;
                    }
                    Action::Copy if color.commit_field() => {
                        let value = match color.format {
                            Format::Hex => hex(color.rgb()),
                            Format::Rgb => {
                                let [r, g, b] = color.rgb();
                                format!("rgb({r}, {g}, {b})")
                            }
                            Format::Hsl => format!(
                                "hsl({:.0}, {:.0}%, {:.0}%)",
                                color.hsl[0],
                                color.hsl[1] * 100.0,
                                color.hsl[2] * 100.0
                            ),
                        };
                        sheet.copied = true;
                        self.clipboard_copy_text(&value);
                    }
                    Action::Apply if color.commit_field() && !color.outline => {
                        let value = hex(color.rgb());
                        color.original = color.rgb();
                        self.save_look_preference("paletteLastColor", value.into());
                    }
                    Action::Apply if color.commit_field() => {
                        let value = hex(color.rgb());
                        let mut prefs = crate::wayland::parts::latest_prefs(&self.prefs);
                        prefs.extra.insert("barOutlineColor".into(), value.into());
                        prefs.extra.insert("barOutlineMode".into(), "custom".into());
                        if self.look.bar.outline_width <= 0.0 {
                            prefs.extra.insert("barOutlineWidth".into(), 1.0.into());
                        }
                        let return_to_settings = sheet.return_to_settings;
                        if in_popup {
                            sheet.color_popup = None;
                        }
                        self.save_preferences_direct(prefs);
                        if !in_popup || return_to_settings {
                            self.leave_surface_view(false);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub(in crate::wayland) fn surface_sheet_key(
        &mut self,
        key: crate::widget_layer::DesktopKey,
    ) -> bool {
        use crate::widget_layer::DesktopKey::*;
        if !self.surface_edit.sheet.open {
            return false;
        }
        let paste = matches!(key, CtrlV)
            .then(|| self.clipboard_read_text())
            .flatten();
        let sheet = &mut self.surface_edit.sheet;

        if sheet.dropdown.as_ref().is_some_and(|d| d.widget.is_open()) {
            let menu_key = match key {
                Up => Some(ContextMenuKey::Up),
                Down => Some(ContextMenuKey::Down),
                Home => Some(ContextMenuKey::Home),
                End => Some(ContextMenuKey::End),
                Enter => Some(ContextMenuKey::Enter),
                Escape => Some(ContextMenuKey::Escape),
                Char(ch) => Some(ContextMenuKey::Char(ch)),
                _ => None,
            };
            if let Some(menu_key) = menu_key {
                let outcome = sheet
                    .dropdown
                    .as_mut()
                    .map(|d| d.widget.handle_key(menu_key));
                if let Some(ContextMenuKeyOutcome::Activate(id)) = outcome {
                    let key_name = sheet.dropdown.as_ref().map(|d| d.key);
                    if let Some(key_name) = key_name {
                        self.save_look_preference(key_name, id.into());
                    }
                }
                self.mark_widgets_dirty();
                return true;
            }
        }
        let active_color = if let Some(popup) = &mut sheet.color_popup {
            Some(&mut popup.editor)
        } else if let View::Color(color) = &mut sheet.view {
            Some(color)
        } else {
            None
        };
        if let Some(color) = active_color {
            if let Some(copy) = color.edit_key(key, paste.as_deref()) {
                if let Some(copy) = copy {
                    self.clipboard_copy_text(&copy);
                }
                self.mark_widgets_dirty();
                return true;
            }
        }
        match key {
            Escape if sheet.color_popup.is_some() => sheet.color_popup = None,
            Escape => self.leave_surface_view(false),
            Tab { back } if !sheet.hit.is_empty() => {
                let current = sheet
                    .hit
                    .iter()
                    .position(|(_, a)| Some(a) == sheet.focus.as_ref());
                let len = sheet.hit.len();
                let index = current.map_or(if back { len - 1 } else { 0 }, |i| {
                    (i + if back { len - 1 } else { 1 }) % len
                });
                sheet.focus = Some(sheet.hit[index].1.clone());
            }
            Enter | Space if sheet.focus.is_some() => {
                let focused = sheet.focus.clone().unwrap();
                self.activate_surface_control(focused);
            }
            Left | Right if matches!(sheet.focus, Some(Action::Number(_))) => {
                if let Some(Action::Number(control @ PrefControl::Number { min, max, step, .. })) =
                    sheet.focus
                {
                    let value =
                        shell_prefs::current_number_with(&self.look, &self.prefs.extra, control.key())
                            .unwrap_or(min);
                    let delta = if key == Left { -step } else { step };
                    self.save_look_preference(
                        control.key(),
                        prefs::encode_number(control, (value + delta).clamp(min, max)),
                    );
                }
            }
            Up => sheet.scroll_target = (sheet.scroll_target - self.look.dp(54.0)).max(0.0),
            Down => {
                sheet.scroll_target =
                    (sheet.scroll_target + self.look.dp(54.0)).min(sheet.max_scroll)
            }
            _ => return false,
        }
        self.mark_widgets_dirty();
        true
    }
}

const OUTLINE_ROWS: &[PrefRow] = &[
    PrefRow {
        title: "Outline width",
        description: "Applies to the bar and dock.",
        control: PrefControl::Number {
            key: "barOutlineWidth",
            min: 0.0,
            max: 4.0,
            step: 0.5,
            suffix: " px",
            decimals: 1,
        },
        gate: None,
    },
    PrefRow {
        title: "Outline opacity",
        description: "",
        control: PrefControl::Number {
            key: "barOutlineOpacity",
            min: 0.0,
            max: 1.0,
            step: 0.05,
            suffix: "",
            decimals: 2,
        },
        gate: None,
    },
    PrefRow {
        title: "Outline mode",
        description: "",
        control: PrefControl::Choice {
            key: "barOutlineMode",
            options: &[
                prefs::PrefChoice {
                    value: "auto",
                    label: "Theme accent",
                },
                prefs::PrefChoice {
                    value: "custom",
                    label: "Custom colour",
                },
            ],
        },
        gate: None,
    },
];

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
fn ink(rgb: [u8; 3], alpha: f32) -> Rgba {
    let [r, g, b] = rgb.map(|v| f32::from(v) / 255.0);
    [r, g, b, alpha]
}
fn chip(scene: &mut Scene, r: Rect, radius: f32, color: Rgba) {
    scene.round_rect(r.x, r.y, r.w, r.h, radius, color);
}
fn glyph(scene: &mut Scene, r: Rect, name: &str, size: f32, color: Rgba) {
    scene.text_anchored(
        r.cx(),
        icon_vcenter(r.cy(), size),
        name,
        size,
        400,
        color,
        FontFamily::Icons,
        TextAnchor::Center,
    );
}
fn centered(scene: &mut Scene, r: Rect, value: &str, size: f32, color: Rgba) {
    scene.text_anchored(
        r.cx(),
        text_vcenter(r.cy(), size),
        value,
        size,
        630,
        color,
        FontFamily::Sans,
        TextAnchor::Center,
    );
}
fn label(
    scene: &mut Scene,
    x: f32,
    y: f32,
    value: &str,
    size: f32,
    weight: u16,
    color: Rgba,
    width: f32,
) {
    let value = glint::desktop_widgets::fit_text(value, size, weight, width.max(1.0));
    scene.text(
        x,
        text_vcenter(y, size),
        value,
        size,
        weight,
        color,
        FontFamily::Sans,
    );
}

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * t).round() as u8,
        (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * t).round() as u8,
        (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * t).round() as u8,
    ]
}
fn action_spring_key(action: &Action) -> Option<String> {
    match action {
        Action::Module(key) => Some(format!("mod:{}", key.id())),
        Action::Choices(key) => Some(format!("choice:{key}")),
        Action::Close => Some("close".to_owned()),
        Action::Back => Some("back".to_owned()),
        Action::OpenColor => Some("open_color".to_owned()),
        Action::MoveModule(key, zone) => Some(format!("seg:{}:{:?}", key.id(), *zone as u8)),
        _ => None,
    }
}
fn sheet_press_t(map: &HashMap<String, (Spring, f32)>, key: &str) -> f32 {
    map.get(key).map_or(0.0, |(spring, _)| spring.value)
}
fn size_morph_radius(height: f32, press_t: f32) -> f32 {
    let t = press_t.clamp(0.0, 1.35);
    (height * (0.5 - 0.22 * t)).clamp(height * 0.18, height * 0.5)
}

struct Form<'a> {
    scene: &'a mut Scene,
    theme: &'a ThemePalette,
    look: &'a LookConfig,
    prefs: &'a serde_json::Map<String, serde_json::Value>,
    alpha: f32,
    x: f32,
    y: f32,
    width: f32,
    viewport: Rect,
    hit: &'a mut Vec<(Rect, Action)>,
    hover: Option<&'a Action>,
    pressed: Option<&'a Action>,
    slider: Option<(PrefControl, f32)>,
    switches: &'a mut HashMap<&'static str, Reveal>,
    press_radii: &'a HashMap<String, (Spring, f32)>,
    pill_rects: &'a mut HashMap<&'static str, Rect>,

    dropdown_chevron: Option<(&'static str, f32)>,

    dropdown_open_key: Option<&'static str>,

    group: Option<(usize, usize)>,
}

impl Form<'_> {
    fn dp(&self, px: f32) -> f32 {
        self.look.dp(px)
    }

    fn begin_group(&mut self, count: usize) {
        self.group = (count > 0).then_some((0, count));
    }

    fn end_group(&mut self) {
        self.group = None;
        self.y += self.dp(5.0);
    }

    fn next_card_radii(&mut self) -> ([f32; 4], f32) {
        let outer = self.look.rad(18.0);
        let inner = self.look.rad(5.0);
        let Some((index, total)) = self.group else {
            return ([outer; 4], 5.0);
        };
        let first = index == 0;
        let last = index + 1 >= total;
        let radii = [
            if first { outer } else { inner },
            if first { outer } else { inner },
            if last { outer } else { inner },
            if last { outer } else { inner },
        ];
        if last {
            self.group = None;
        } else {
            self.group = Some((index + 1, total));
        }
        (radii, if last { 7.0 } else { 2.0 })
    }

    fn take(&mut self, height: f32, gap: f32) -> Rect {
        let r = rect(self.x, self.y, self.width, self.dp(height));
        self.y += r.h + self.dp(gap);
        r
    }

    fn interactive(&mut self, r: Rect, action: Action) {

        let x = r.x.max(self.viewport.x);
        let right = r.right().min(self.viewport.right());
        let y = r.y.max(self.viewport.y);
        let bottom = r.bottom().min(self.viewport.bottom());
        if bottom > y && right > x {
            self.hit.push((rect(x, y, right - x, bottom - y), action));
        }
    }

    fn detail_layout(&self, detail: &str, symbol: &str, end: f32) -> (Vec<String>, f32) {
        if detail.is_empty() {
            return (Vec::new(), 52.0);
        }
        let left = if symbol.is_empty() { 16.0 } else { 48.0 };
        let width = (self.width - self.dp(left + end)).max(self.dp(40.0));
        let lines = glint::desktop_widgets::wrap_text(detail, self.dp(12.0), 450, width, 4);
        let extra = (lines.len().saturating_sub(1)) as f32 * 16.0;
        (lines, 62.0 + extra)
    }

    fn visible(&self, r: Rect) -> bool {
        r.bottom() > self.viewport.y && r.y < self.viewport.bottom()
    }

    fn card_with_radii(&mut self, r: Rect, radii: [f32; 4], action: Option<&Action>) {
        let hovered = action.is_some() && self.hover == action;
        let pressed = action.is_some() && self.pressed == action;
        let color = if pressed {
            lerp_rgb(
                self.theme.surface_container_highest,
                self.theme.on_surface,
                0.06,
            )
        } else if hovered {
            self.theme.surface_container_highest
        } else {
            self.theme.surface_container_high
        };
        self.scene
            .round_rect_radii(r.x, r.y, r.w, r.h, radii, ink(color, self.alpha * 0.90));
    }

    fn card(&mut self, r: Rect, action: Option<&Action>) {
        self.card_with_radii(r, [self.look.rad(18.0); 4], action);
    }

    fn heading(&mut self, title: &str) {
        let r = self.take(32.0, 3.0);
        if self.visible(r) {
            label(
                self.scene,
                r.x + self.dp(4.0),
                r.cy(),
                title,
                self.dp(12.0),
                690,
                ink(self.theme.primary, self.alpha),
                r.w,
            );
        }
    }

    fn hint(&mut self, lines: &[&str]) {
        let r = self.take(24.0 + 19.0 * lines.len() as f32, 12.0);
        if !self.visible(r) {
            return;
        }
        chip(
            self.scene,
            r,
            self.look.rad(18.0),
            ink(self.theme.secondary_container, self.alpha),
        );
        glyph(
            self.scene,
            rect(r.x + self.dp(12.0), r.y, self.dp(25.0), r.h),
            "tips_and_updates",
            self.dp(19.0),
            ink(self.theme.on_secondary_container, self.alpha),
        );
        for (i, line) in lines.iter().enumerate() {
            label(
                self.scene,
                r.x + self.dp(48.0),
                r.y + self.dp(21.0 + 19.0 * i as f32),
                line,
                self.dp(12.0),
                470,
                ink(self.theme.on_secondary_container, self.alpha),
                r.w - self.dp(62.0),
            );
        }
    }

    fn row(&mut self, title: &str, detail: &str, symbol: &str, action: Action, end: &str) {
        let is_choice = matches!(action, Action::Choices(_));
        let reserve = if end.is_empty() {
            48.0
        } else if is_choice {
            166.0
        } else {
            144.0
        };
        let (_, height) = self.detail_layout(detail, symbol, reserve);
        let (radii, gap) = self.next_card_radii();
        let r = self.take(height, gap);
        if !self.visible(r) {
            return;
        }
        self.card_with_radii(r, radii, Some(&action));
        self.row_text(r, title, detail, symbol, reserve);
        match &action {
            Action::Choices(key) => {
                let progress = match self.dropdown_chevron {
                    Some((k, p)) if k == *key => p,
                    _ => 0.0,
                };
                let is_open = self.dropdown_open_key == Some(*key);
                let press_t = sheet_press_t(self.press_radii, &format!("choice:{key}"));
                let pill_h = self.dp(32.0);
                let max_text_w = self.dp(110.0);
                let label_text =
                    glint::desktop_widgets::fit_text(end, self.dp(12.5), 620, max_text_w);
                let text_w = glint::desktop_widgets::text_width(&label_text, self.dp(12.5), 620);
                let chevron_sz = self.dp(16.0);
                let pill_w = (self.dp(14.0) + text_w + self.dp(6.0) + chevron_sz + self.dp(10.0))
                    .max(self.dp(56.0))
                    .min(r.w * 0.48);
                let pill = rect(
                    r.right() - self.dp(12.0) - pill_w,
                    r.cy() - pill_h * 0.5,
                    pill_w,
                    pill_h,
                );
                self.pill_rects.insert(*key, pill);
                let pill_radius = size_morph_radius(pill_h, press_t);
                let fill = if is_open {
                    self.theme.secondary_container
                } else if self.hover == Some(&action) {
                    lerp_rgb(
                        self.theme.surface_container_highest,
                        self.theme.primary,
                        0.14,
                    )
                } else {
                    self.theme.surface_container_highest
                };
                chip(self.scene, pill, pill_radius, ink(fill, self.alpha));
                let fg = if is_open {
                    self.theme.on_secondary_container
                } else {
                    self.theme.on_surface
                };
                label(
                    self.scene,
                    pill.x + self.dp(13.0),
                    pill.cy(),
                    &label_text,
                    self.dp(12.5),
                    620,
                    ink(fg, self.alpha),
                    (pill.w - self.dp(36.0)).max(12.0),
                );
                let chevron_box = rect(
                    pill.right() - self.dp(10.0) - chevron_sz,
                    pill.cy() - chevron_sz * 0.5,
                    chevron_sz,
                    chevron_sz,
                );
                paint_rotating_chevron(
                    self.scene,
                    chevron_box,
                    progress,
                    ink(
                        if is_open {
                            self.theme.on_secondary_container
                        } else {
                            self.theme.on_surface_variant
                        },
                        self.alpha,
                    ),
                );
            }
            _ => {
                let trailing = rect(r.right() - self.dp(39.0), r.y, self.dp(32.0), r.h);
                if !end.is_empty() {
                    let t = rect(trailing.x - self.dp(96.0), r.y, self.dp(99.0), r.h);
                    let end = glint::desktop_widgets::fit_text(end, self.dp(12.0), 630, t.w);
                    centered(
                        self.scene,
                        t,
                        &end,
                        self.dp(12.0),
                        ink(self.theme.primary, self.alpha),
                    );
                }
                glyph(
                    self.scene,
                    trailing,
                    "chevron_right",
                    self.dp(19.0),
                    ink(self.theme.on_surface_variant, self.alpha),
                );
            }
        }
        self.interactive(r, action);
    }

    fn row_text(&mut self, r: Rect, title: &str, detail: &str, symbol: &str, end: f32) {
        let left = if symbol.is_empty() { 16.0 } else { 48.0 };
        if !symbol.is_empty() {
            glyph(
                self.scene,
                rect(r.x + self.dp(10.0), r.y, self.dp(31.0), r.h),
                symbol,
                self.dp(19.0),
                ink(self.theme.primary, self.alpha),
            );
        }
        let x = r.x + self.dp(left);
        let width = (r.w - self.dp(left + end)).max(1.0);
        let (lines, _) = self.detail_layout(detail, symbol, end);

        let block_h = self.dp(19.0) + self.dp(16.0) * lines.len() as f32;
        let title_cy = if lines.is_empty() {
            r.cy()
        } else {
            r.cy() - block_h * 0.5 + self.dp(9.0)
        };
        label(
            self.scene,
            x,
            title_cy,
            title,
            self.dp(14.0),
            610,
            ink(self.theme.on_surface, self.alpha),
            width,
        );
        for (i, line) in lines.iter().enumerate() {
            label(
                self.scene,
                x,
                title_cy + self.dp(20.0 + 16.0 * i as f32),
                line,
                self.dp(12.0),
                450,
                ink(self.theme.on_surface_variant, self.alpha),
                width,
            );
        }
    }

    fn toggle(
        &mut self,
        title: &str,
        detail: &str,
        symbol: &str,
        key: &'static str,
        module: Option<FullModuleKey>,
    ) {
        let on = prefs::current_bool_with(self.look, self.prefs, key).unwrap_or(false);
        let action = Action::Toggle(key, !on);
        let reserve = if module.is_some() { 109.0 } else { 73.0 };
        let (_, height) = self.detail_layout(detail, symbol, reserve);
        let (radii, gap) = self.next_card_radii();
        let r = self.take(height, gap);
        if !self.visible(r) {
            return;
        }
        self.card_with_radii(r, radii, Some(&action));
        self.row_text(r, title, detail, symbol, reserve);
        let w = self.dp(44.0);
        let h = self.dp(26.0);
        let trailing = if module.is_some() { 48.0 } else { 14.0 };
        let switch = rect(r.right() - self.dp(trailing) - w, r.cy() - h * 0.5, w, h);
        let position = self
            .switches
            .entry(key)
            .or_insert_with(|| Reveal::new(f32::from(on)))
            .value
            .clamp(0.0, 1.0);
        let track_fill = lerp_rgb(
            self.theme.surface_container_highest,
            self.theme.primary,
            position,
        );
        let track_border = lerp_rgb(self.theme.outline_variant, self.theme.primary, position);
        let knob_fill = lerp_rgb(self.theme.outline, self.theme.on_primary, position);
        self.scene.outlined_round_rect(
            switch.x,
            switch.y,
            w,
            h,
            h * 0.5,
            self.dp(1.5),
            ink(track_fill, self.alpha),
            ink(track_border, self.alpha),
        );
        let knob = self.dp(7.0 + 2.5 * position);
        self.scene.circle(
            switch.x + h * 0.5 + (w - h) * position,
            switch.cy(),
            knob,
            ink(knob_fill, self.alpha),
        );
        if let Some(key) = module {
            let details = rect(r.right() - self.dp(44.0), r.y, self.dp(40.0), r.h);
            let details_action = Action::Module(key);
            let btn_size = self.dp(32.0);
            let press_t = sheet_press_t(self.press_radii, &format!("mod:{}", key.id()));
            let btn_radius = size_morph_radius(btn_size, press_t);
            let hovered = self.hover == Some(&details_action);
            let btn_alpha = if press_t > 0.01 {
                0.18
            } else if hovered {
                0.12
            } else {
                0.045
            };
            chip(
                self.scene,
                rect(
                    details.cx() - btn_size * 0.5,
                    details.cy() - btn_size * 0.5,
                    btn_size,
                    btn_size,
                ),
                btn_radius,
                ink(self.theme.on_surface, self.alpha * btn_alpha),
            );
            glyph(
                self.scene,
                details,
                "chevron_right",
                self.dp(20.0),
                ink(
                    if hovered || press_t > 0.01 {
                        self.theme.on_surface
                    } else {
                        self.theme.on_surface_variant
                    },
                    self.alpha,
                ),
            );
            self.interactive(details, details_action);
            self.interactive(rect(r.x, r.y, details.x - r.x, r.h), action);
        } else {
            self.interactive(r, action);
        }
    }

    fn number(&mut self, row: &PrefRow) {
        let control = row.control;
        let PrefControl::Number {
            min,
            max,
            suffix,
            decimals,
            ..
        } = control
        else {
            return;
        };
        let (radii, gap) = self.next_card_radii();
        let r = self.take(74.0, gap);
        if !self.visible(r) {
            return;
        }
        let action = Action::Number(control);
        let value = self
            .slider
            .filter(|(c, _)| *c == control)
            .map(|(_, v)| v)
            .unwrap_or_else(|| {
                shell_prefs::current_number_with(self.look, self.prefs, control.key()).unwrap_or(min)
            });
        self.card_with_radii(r, radii, Some(&action));
        let inset = self.dp(16.0);
        label(
            self.scene,
            r.x + inset,
            r.y + self.dp(22.0),
            row.title,
            self.dp(14.0),
            610,
            ink(self.theme.on_surface, self.alpha),
            r.w - self.dp(126.0),
        );
        centered(
            self.scene,
            rect(
                r.right() - self.dp(105.0),
                r.y,
                self.dp(92.0),
                self.dp(44.0),
            ),
            &format!("{value:.prec$}{suffix}", prec = decimals as usize),
            self.dp(13.0),
            ink(self.theme.primary, self.alpha),
        );
        let bar = rect(
            r.x + inset,
            r.y + self.dp(40.0),
            (r.w - inset * 2.0).max(1.0),
            self.dp(24.0),
        );
        let fraction = ((value - min) / (max - min)).clamp(0.0, 1.0);

        let pressed = self.pressed == Some(&action);
        let hovered = self.hover == Some(&action);
        let handle_w = self.dp(if pressed {
            2.0
        } else if hovered {
            6.0
        } else {
            4.0
        });
        let slider = Slider {
            track: rect(bar.x, bar.cy() - self.dp(8.0), bar.w, self.dp(16.0)),
            handle_w,
            handle_h: self.dp(if pressed || hovered { 42.0 } else { 36.0 }),
            gap: self.dp(6.0),
            active: ink(self.theme.primary, self.alpha),
            inactive: ink(self.theme.secondary_container, self.alpha),
        };
        slider.paint(self.scene, fraction, None);
        self.interactive(bar, action);
    }

    fn settings(&mut self, rows: &[PrefRow]) {
        let visible: Vec<&PrefRow> = rows
            .iter()
            .filter(|row| {
                let key = row.control.key();
                prefs::gate_open_with(self.look, self.prefs, row.gate)
                    && !key.starts_with("barOutline")
                    && !matches!(key, "barEnabled" | "dockEnabled")
                    && matches!(
                        row.control,
                        PrefControl::Toggle { .. }
                            | PrefControl::Choice { .. }
                            | PrefControl::Number { .. }
                    )
            })
            .collect();
        self.begin_group(visible.len());
        for row in visible {
            let key = row.control.key();
            match row.control {
                PrefControl::Toggle { .. } => {
                    self.toggle(row.title, row.description, "", key, None)
                }
                PrefControl::Choice { options, .. } => {
                    let value =
                        shell_prefs::current_choice_with(self.look, self.prefs, key).unwrap_or_default();
                    let end = options
                        .iter()
                        .find(|opt| opt.value == value)
                        .map_or("", |opt| opt.label);
                    self.row(row.title, row.description, "", Action::Choices(key), end);
                }
                PrefControl::Number { .. } => self.number(row),
                _ => {}
            }
        }
        self.end_group();
    }

    fn outline(&mut self) {
        self.heading("Outline");
        let custom = self.look.bar.outline_mode == "custom";
        self.begin_group(if custom { 4 } else { 3 });
        self.number(&OUTLINE_ROWS[0]);
        self.number(&OUTLINE_ROWS[1]);
        self.row(
            "Outline mode",
            "",
            "",
            Action::Choices("barOutlineMode"),
            if custom {
                "Custom colour"
            } else {
                "Theme accent"
            },
        );
        if custom {
            let value = parse_hex(&self.look.bar.outline_color).unwrap_or(self.theme.primary);
            self.row(
                "Outline colour",
                "Hex, RGB and HSL",
                "palette",
                Action::OpenColor,
                &hex(value),
            );
        }
        self.end_group();
    }

    fn home(&mut self, page: Page, tab: Tab) {
        match (page, tab) {
            (Page::Bar, Tab::Main) => {
                self.toggle("Show the bar", "", "toolbar", "barEnabled", None);
                if !self.look.bar.enabled {
                    let r = self.take(140.0, 8.0);
                    if self.visible(r) {
                        glyph(
                            self.scene,
                            rect(
                                r.cx() - self.dp(20.0),
                                r.y + self.dp(34.0),
                                self.dp(40.0),
                                self.dp(40.0),
                            ),
                            "visibility_off",
                            self.dp(28.0),
                            ink(self.theme.on_surface_variant, self.alpha * 0.65),
                        );
                        centered(
                            self.scene,
                            rect(r.x, r.y + self.dp(82.0), r.w, self.dp(24.0)),
                            "Bar is hidden",
                            self.dp(14.0),
                            ink(self.theme.on_surface, self.alpha * 0.85),
                        );
                        centered(
                            self.scene,
                            rect(r.x, r.y + self.dp(106.0), r.w, self.dp(20.0)),
                            "Turn it back on above to arrange modules",
                            self.dp(12.0),
                            ink(self.theme.on_surface_variant, self.alpha * 0.75),
                        );
                    }
                    return;
                }
                self.hint(&[
                    "Drag modules on the bar to move them.",
                    "Drag a module away to hide it. Link neighbours to join them.",
                ]);
                self.heading("Modules");
                let visible_modules: Vec<_> = MODULES
                    .iter()
                    .copied()
                    .filter(|(key, ..)| module_visibility_key(*key).is_some())
                    .collect();
                self.begin_group(visible_modules.len());
                for (key, title, icon, _) in visible_modules {
                    let Some(pref) = module_visibility_key(key) else {
                        continue;
                    };
                    let enabled =
                        prefs::current_bool_with(self.look, self.prefs, pref).unwrap_or(false);
                    let details = if enabled {
                        match module_zone(self.look, key) {
                            BarZone::Left => "Left",
                            BarZone::Center => "Middle",
                            BarZone::Right => "Right",
                        }
                    } else {
                        "Hidden"
                    };
                    self.toggle(title, details, icon, pref, Some(key));
                }
                self.end_group();
                self.row(
                    "Reset modules",
                    "Restore the default order, links and visibility",
                    "restart_alt",
                    Action::ResetBar,
                    "",
                );
            }
            (Page::Dock, Tab::Main) => {
                self.toggle("Show the dock", "", "dock_to_bottom", "dockEnabled", None);
                if !self.look.dock.enabled {
                    let r = self.take(140.0, 8.0);
                    if self.visible(r) {
                        glyph(
                            self.scene,
                            rect(
                                r.cx() - self.dp(20.0),
                                r.y + self.dp(34.0),
                                self.dp(40.0),
                                self.dp(40.0),
                            ),
                            "visibility_off",
                            self.dp(28.0),
                            ink(self.theme.on_surface_variant, self.alpha * 0.65),
                        );
                        centered(
                            self.scene,
                            rect(r.x, r.y + self.dp(82.0), r.w, self.dp(24.0)),
                            "Dock is hidden",
                            self.dp(14.0),
                            ink(self.theme.on_surface, self.alpha * 0.85),
                        );
                        centered(
                            self.scene,
                            rect(r.x, r.y + self.dp(106.0), r.w, self.dp(20.0)),
                            "Turn it back on above to customize the dock",
                            self.dp(12.0),
                            ink(self.theme.on_surface_variant, self.alpha * 0.75),
                        );
                    }
                    return;
                }
                self.hint(&[
                    "Drag the handle above the dock to move it.",
                    "Drag pinned apps to reorder them.",
                ]);
                self.row(
                    "Try the launcher",
                    "Preview how it opens from the dock",
                    "apps",
                    Action::Launcher,
                    "",
                );
                self.groups(page, &DOCK_STYLE_GROUPS[..2]);
            }
            (Page::Bar, Tab::Style) => {
                self.outline();
                self.groups(page, BAR_STYLE_GROUPS);
            }
            (Page::Dock, Tab::Style) => {
                self.outline();
                self.groups(page, DOCK_STYLE_GROUPS);
            }
            (Page::Bar, Tab::Behavior) => self.groups(page, BAR_BEHAVIOR_GROUPS),
            (Page::Dock, Tab::Behavior) => self.groups(page, DOCK_BEHAVIOR_GROUPS),
        }
    }

    fn groups(&mut self, page: Page, groups: &[Group]) {
        for (title, keys) in groups {
            self.titled_settings(title, &group_rows(page, keys));
        }
    }

    fn titled_settings(&mut self, title: &str, rows: &[PrefRow]) {
        let any_open = rows
            .iter()
            .any(|row| prefs::gate_open_with(self.look, self.prefs, row.gate));
        if any_open {
            self.heading(title);
            self.settings(rows);
        }
    }

    fn module(&mut self, key: FullModuleKey) {
        let (name, icon, _) = module_info(key);
        let Some(pref) = module_visibility_key(key) else {
            return;
        };
        let enabled = prefs::current_bool_with(self.look, self.prefs, pref).unwrap_or(false);
        let subtitle = if enabled {
            "Shown in bar"
        } else {
            "Hidden from bar"
        };
        self.toggle(name, subtitle, icon, pref, None);
        if enabled {
            if matches!(
                key,
                FullModuleKey::Start
                    | FullModuleKey::Workspaces
                    | FullModuleKey::Media
                    | FullModuleKey::Clock
                    | FullModuleKey::Notifications
                    | FullModuleKey::System
            ) {
                self.row(
                    "Try it",
                    "Preview what opens from this module",
                    "open_in_new",
                    Action::TryModule(key),
                    "",
                );
            }
            self.heading("Placement");
            let current = module_zone(self.look, key);
            let r = self.take(40.0, 8.0);
            if self.visible(r) {
                chip(
                    self.scene,
                    r,
                    r.h * 0.5,
                    ink(self.theme.surface_container_high, self.alpha),
                );
                for (i, (zone, name)) in [
                    (BarZone::Left, "Left"),
                    (BarZone::Center, "Middle"),
                    (BarZone::Right, "Right"),
                ]
                .into_iter()
                .enumerate()
                {
                    let segment = rect(r.x + r.w * i as f32 / 3.0, r.y, r.w / 3.0, r.h);
                    if zone == current {
                        chip(
                            self.scene,
                            segment,
                            r.h * 0.5,
                            ink(self.theme.secondary_container, self.alpha),
                        );
                    }
                    centered(
                        self.scene,
                        segment,
                        name,
                        self.dp(13.0),
                        ink(self.theme.on_surface, self.alpha),
                    );
                    self.interactive(segment, Action::MoveModule(key, zone));
                }
            }
            if !self.look.bar_full() {
                let zone = match current {
                    BarZone::Left => &self.look.bar.layout.left,
                    BarZone::Center => &self.look.bar.layout.center,
                    BarZone::Right => &self.look.bar.layout.right,
                };
                let modules: Vec<_> = zone
                    .iter()
                    .filter_map(|id| module_for_id(id))
                    .filter(|id| {
                        module_visibility_key(*id).is_some_and(|pref| {
                            prefs::current_bool_with(self.look, self.prefs, pref).unwrap_or(false)
                        })
                    })
                    .collect();
                if let Some(at) = modules.iter().position(|id| *id == key) {
                    let left = at.checked_sub(1).and_then(|i| modules.get(i)).copied();
                    let right = modules.get(at + 1).copied();
                    for other in [left, right].into_iter().flatten() {
                        let joined = self.look.bar.joined(key.id(), other.id());
                        self.row(
                            &format!(
                                "{} {}",
                                if joined { "Unlink" } else { "Join" },
                                module_info(other).0
                            ),
                            "",
                            if joined { "link_off" } else { "link" },
                            Action::Join(key, other),
                            "",
                        );
                    }
                }
            }
        }
        self.titled_settings("Options", &module_rows(key));
    }

    fn choices(&mut self, row: PrefRow) {
        let PrefControl::Choice { key, options } = row.control else {
            return;
        };
        let current = shell_prefs::current_choice_with(self.look, self.prefs, key).unwrap_or_default();
        for option in options {
            let r = self.take(56.0, 6.0);
            if !self.visible(r) {
                continue;
            }
            let action = Action::SetChoice(key, option.value);
            let selected = current == option.value;
            if selected {
                chip(
                    self.scene,
                    r,
                    self.look.rad(18.0),
                    ink(self.theme.secondary_container, self.alpha),
                );
            } else {
                self.card(r, Some(&action));
            }
            label(
                self.scene,
                r.x + self.dp(18.0),
                r.cy(),
                option.label,
                self.dp(15.0),
                620,
                ink(
                    if selected {
                        self.theme.on_secondary_container
                    } else {
                        self.theme.on_surface
                    },
                    self.alpha,
                ),
                r.w - self.dp(63.0),
            );
            if selected {
                glyph(
                    self.scene,
                    rect(r.right() - self.dp(48.0), r.y, self.dp(39.0), r.h),
                    "check",
                    self.dp(20.0),
                    ink(self.theme.on_secondary_container, self.alpha),
                );
            }
            self.interactive(r, action);
        }
    }
}

pub(in crate::wayland) struct SettingsColour {
    editor: ColorEditor,
    card: Rect,
    hits: Vec<(Rect, Action)>,
    pressed: Option<Action>,
    hover: Option<Action>,
    copied: bool,
    closing: bool,
    progress: f32,
    last_tick: Instant,
}

impl App {
    pub(in crate::wayland) fn open_settings_colour(&mut self, outline: bool) {
        self.close_font_dropdown(false);
        let value = if outline {
            Some(self.look.bar.outline_color.as_str())
        } else {
            self.prefs
                .extra
                .get("themeColour")
                .and_then(serde_json::Value::as_str)
        };
        let rgb = value
            .and_then(parse_hex)
            .unwrap_or(self.motion.theme().primary);
        if let Some(settings) = self.settings.as_mut() {
            settings.colour = Some(SettingsColour {
                editor: ColorEditor::new(rgb, outline),
                card: Rect::new(0.0, 0.0, 0.0, 0.0),
                hits: Vec::new(),
                pressed: None,
                hover: None,
                copied: false,
                closing: false,
                progress: 0.0,
                last_tick: Instant::now(),
            });
        }
        self.dirty_settings = true;
    }

    pub(in crate::wayland) fn open_settings_indicator_colour(&mut self) {
        self.close_font_dropdown(false);
        let rgb = parse_hex(&self.look.dock.indicator_color).unwrap_or([255, 255, 255]);
        let mut editor = ColorEditor::new(rgb, false);
        editor.indicator = true;
        if let Some(settings) = self.settings.as_mut() {
            settings.colour = Some(SettingsColour {
                editor,
                card: Rect::new(0.0, 0.0, 0.0, 0.0),
                hits: Vec::new(),
                pressed: None,
                hover: None,
                copied: false,
                closing: false,
                progress: 0.0,
                last_tick: Instant::now(),
            });
        }
        self.dirty_settings = true;
    }

    pub(in crate::wayland) fn settings_colour_scene(&mut self, w: f32, h: f32) -> Scene {
        let mut scene = Scene::new([0.0; 4]);
        let now = Instant::now();
        let motion_scale = self.look.motion_scale;
        let reduced = self.motion.reduced;
        let mut drop_picker = false;
        let mut keep_animating = false;
        let Some(picker) = self
            .settings
            .as_mut()
            .and_then(|settings| settings.colour.as_mut())
        else {
            return scene;
        };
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
            drop_picker = true;
        }
        let frame = glint::modal::ModalFrame::new(picker.progress);
        let theme = self.motion.theme();
        let mut look = self.look.clone();
        let s = ((h - 24.0) / 546.0).clamp(0.6, 0.94);
        look.ui_scale = s;
        let dp = |value| look.dp(value);
        let pad = dp(24.0);
        let card_w = dp(404.0).min(w - 24.0);
        let card_h = dp(526.0).min(h - 24.0);
        let card = Rect::new((w - card_w) * 0.5, (h - card_h) * 0.5, card_w, card_h);
        picker.card = card;
        picker.hits.clear();
        scene.round_rect(0.0, 0.0, w, h, 0.0, ink(theme.scrim, 0.52 * frame.scrim));
        let mut card_scene = Scene::new([0.0; 4]);
        chip(
            &mut card_scene,
            card,
            dp(28.0),
            ink(theme.surface_container, frame.alpha),
        );
        label(
            &mut card_scene,
            card.x + pad,
            card.y + dp(32.0),
            if picker.editor.outline {
                "Outline colour"
            } else if picker.editor.indicator {
                "Indicator colour"
            } else {
                "Choose a colour"
            },
            dp(18.0),
            650,
            ink(theme.on_surface, frame.alpha),
            card.w - pad * 2.0 - dp(40.0),
        );
        let close = Rect::new(
            card.right() - pad - dp(26.0),
            card.y + dp(15.0),
            dp(34.0),
            dp(34.0),
        );
        if picker.hover.as_ref() == Some(&Action::Close) {
            chip(
                &mut card_scene,
                close,
                close.h * 0.5,
                ink(theme.surface_container_highest, frame.alpha),
            );
        }
        glyph(
            &mut card_scene,
            close,
            "close",
            dp(18.0),
            ink(theme.on_surface_variant, frame.alpha),
        );
        picker.hits.push((close, Action::Close));
        let viewport = Rect::new(card.x, card.y + dp(56.0), card.w, card.h - dp(56.0) - dp(18.0));
        Form {
            scene: &mut card_scene,
            theme,
            look: &look,
            prefs: &self.prefs.extra,
            alpha: frame.alpha,
            x: card.x + pad,
            y: viewport.y,
            width: card.w - pad * 2.0,
            viewport,
            hit: &mut picker.hits,
            hover: picker.hover.as_ref(),
            pressed: picker.pressed.as_ref(),
            slider: None,
            switches: &mut HashMap::new(),
            press_radii: &HashMap::new(),
            pill_rects: &mut HashMap::new(),
            dropdown_chevron: None,
            dropdown_open_key: None,
            group: None,
        }
        .color(&picker.editor, picker.copied);
        let pivot = (card.cx(), card.cy());
        let scaled_offset = (
            pivot.0 * (1.0 - frame.scale),
            pivot.1 * (1.0 - frame.scale),
        );
        scene.append_scaled_transformed(&card_scene, (0.0, 0.0), frame.scale, scaled_offset, 1.0);
        if drop_picker {
            if let Some(settings) = self.settings.as_mut() {
                settings.colour = None;
            }
        }
        if keep_animating {
            self.dirty_settings = true;
        }
        scene
    }

    pub(in crate::wayland) fn settings_colour_pointer(
        &mut self,
        kind: &PointerEventKind,
        position: (f64, f64),
    ) -> bool {
        let Some(picker) = self
            .settings
            .as_mut()
            .and_then(|settings| settings.colour.as_mut())
        else {
            return false;
        };
        let (x, y) = (position.0 as f32, position.1 as f32);
        let hit = picker
            .hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, action)| action.clone());
        let mut activate = None;
        match kind {
            PointerEventKind::Press {
                button: BTN_LEFT, ..
            } => {
                picker.pressed =
                    hit.or_else(|| (!picker.card.contains(x, y)).then_some(Action::Close));
            }
            PointerEventKind::Release {
                button: BTN_LEFT, ..
            } => {
                let pressed = picker.pressed.take();
                activate = pressed.filter(|action| {
                    hit.as_ref() == Some(action)
                        || (*action == Action::Close && !picker.card.contains(x, y))
                });
            }
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => picker.hover = hit,
            PointerEventKind::Leave { .. } => picker.hover = None,
            _ => {}
        }
        if let Some(action @ (Action::ColorPlane | Action::ColorHue)) = picker.pressed.as_ref() {
            if picker.editor.commit_field() {
                if let Some((r, _)) = picker
                    .hits
                    .iter()
                    .find(|(_, candidate)| candidate == action)
                {
                    let fx = ((x - r.x) / r.w).clamp(0.0, 1.0);
                    if *action == Action::ColorHue {
                        picker.editor.hsl[0] = 359.99 * fx;
                    } else {
                        picker.editor.hsl[1] = fx;
                        picker.editor.hsl[2] = (1.0 - (y - r.y) / r.h).clamp(0.0, 1.0);
                    }
                    picker.copied = false;
                }
            }
        }
        if let Some(action) = activate {
            self.activate_settings_colour(action);
        }
        self.dirty_settings = true;
        true
    }

    pub(in crate::wayland) fn apply_picked_colour(
        &mut self,
        rgb: [u8; 3],
        target: ColourPickTarget,
    ) {
        match target {
            ColourPickTarget::SettingsColour => {
                if let Some(picker) = self.settings.as_mut().and_then(|s| s.colour.as_mut()) {
                    picker.editor.hsl = rgb_to_hsl(rgb);
                    picker.editor.field = None;
                    picker.editor.error = false;
                    picker.copied = false;
                }
                self.dirty_settings = true;
            }
            ColourPickTarget::BarEdit => {
                let sheet = &mut self.surface_edit.sheet;
                if let Some(popup) = sheet.color_popup.as_mut() {
                    popup.editor.hsl = rgb_to_hsl(rgb);
                    popup.editor.field = None;
                    popup.editor.error = false;
                    sheet.copied = false;
                } else if let View::Color(color) = &mut sheet.view {
                    color.hsl = rgb_to_hsl(rgb);
                    color.field = None;
                    color.error = false;
                    sheet.copied = false;
                }
                self.mark_widgets_dirty();
            }
        }
    }

    fn activate_settings_colour(&mut self, action: Action) {
        if action == Action::PickFromScreen {
            self.pending_screenshot_mode = Some(screenshot::OverlayMode::Colour);
            self.pending_colour_pick = Some(ColourPickTarget::SettingsColour);
            self.open_screenshot();
            return;
        }
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        let Some(picker) = settings.colour.as_mut() else {
            return;
        };
        if action == Action::Close {
            picker.closing = true;
            return;
        }
        let editor = &mut picker.editor;
        match action {
            Action::ColorMode(format) if editor.commit_field() => editor.format = format,
            Action::ColorField(index) if editor.commit_field() => editor.focus_field(index),
            Action::Swatch(rgb) => {
                editor.hsl = rgb_to_hsl(rgb);
                editor.field = None;
                editor.error = false;
                picker.copied = false;
            }
            Action::Copy if editor.commit_field() => {
                let value = hex(editor.rgb());
                picker.copied = true;
                self.clipboard_copy_text(&value);
            }
            Action::Apply if editor.commit_field() => {
                let value = hex(editor.rgb());
                let outline = editor.outline;
                let indicator = editor.indicator;
                picker.closing = true;
                if outline {
                    let mut prefs = self.prefs_to_edit();
                    prefs.extra.insert("barOutlineColor".into(), value.into());
                    prefs.extra.insert("barOutlineMode".into(), "custom".into());
                    if self.look.bar.outline_width <= 0.0 {
                        prefs.extra.insert("barOutlineWidth".into(), 1.0.into());
                    }
                    self.save_preferences_direct(prefs);
                } else if indicator {
                    let mut prefs = self.prefs_to_edit();
                    prefs.extra.insert("dockIndicatorColor".into(), value.into());
                    prefs.extra.insert("dockIndicatorMode".into(), "custom".into());
                    self.save_preferences_direct(prefs);
                } else {
                    self.save_look_preference("themeColour", value.into());
                }
            }
            _ => {}
        }
    }

    pub(in crate::wayland) fn settings_colour_key(&mut self, event: &KeyEvent) -> bool {
        use crate::widget_layer::DesktopKey;
        let Some(picker) = self
            .settings
            .as_ref()
            .filter(|s| s.visible)
            .and_then(|s| s.colour.as_ref())
        else {
            return false;
        };
        if event.keysym == Keysym::Escape {
            self.activate_settings_colour(Action::Close);
        } else if matches!(event.keysym, Keysym::Return | Keysym::KP_Enter) {
            self.activate_settings_colour(Action::Apply);
        } else {
            let ctrl = self.ctrl_pressed;
            let shift = self.shift_pressed;
            let key = match event.keysym {
                Keysym::Tab | Keysym::ISO_Left_Tab => Some(DesktopKey::Tab { back: shift }),
                Keysym::BackSpace => Some(DesktopKey::Backspace),
                Keysym::Delete => Some(DesktopKey::Delete),
                Keysym::Home if shift => Some(DesktopKey::HomeShift),
                Keysym::End if shift => Some(DesktopKey::EndShift),
                Keysym::Home => Some(DesktopKey::Home),
                Keysym::End => Some(DesktopKey::End),
                Keysym::Left if shift => Some(DesktopKey::LeftShift),
                Keysym::Right if shift => Some(DesktopKey::RightShift),
                Keysym::Left => Some(DesktopKey::Left),
                Keysym::Right => Some(DesktopKey::Right),
                _ => {
                    match crate::wayland::text_input::text_input_key(event, ctrl, self.alt_pressed)
                    {
                        Some(glint::text_input::TextInputKey::Insert(text)) => {
                            text.chars().next().and_then(|ch| {
                                if ctrl {
                                    match ch.to_ascii_lowercase() {
                                        'a' => Some(DesktopKey::CtrlA),
                                        'c' => Some(DesktopKey::CtrlC),
                                        'v' => Some(DesktopKey::CtrlV),
                                        'x' => Some(DesktopKey::CtrlX),
                                        'z' if shift => Some(DesktopKey::CtrlY),
                                        'z' => Some(DesktopKey::CtrlZ),
                                        _ => None,
                                    }
                                } else {
                                    Some(DesktopKey::Char(ch))
                                }
                            })
                        }
                        _ => None,
                    }
                }
            };
            if let Some(key) = key {
                let focus = picker.editor.field.is_none();
                let paste = if key == DesktopKey::CtrlV {
                    self.clipboard_read_text()
                } else {
                    None
                };
                if let Some(picker) = self.settings.as_mut().and_then(|s| s.colour.as_mut()) {
                    if focus {
                        picker.editor.focus_field(0);
                    }
                    if let Some(Some(copy)) = picker.editor.edit_key(key, paste.as_deref()) {
                        self.clipboard_copy_text(&copy);
                    }
                }
            }
        }
        self.dirty_settings = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_edit_panel_setting_exists_in_the_schema() {
        for (page, groups) in [
            (Page::Bar, BAR_STYLE_GROUPS),
            (Page::Bar, BAR_BEHAVIOR_GROUPS),
            (Page::Dock, DOCK_STYLE_GROUPS),
            (Page::Dock, DOCK_BEHAVIOR_GROUPS),
        ] {
            for (title, keys) in groups {
                let found: Vec<_> = group_rows(page, keys)
                    .iter()
                    .map(|row| row.control.key())
                    .collect();
                assert_eq!(found, *keys, "{title}");
            }
        }
    }

    #[test]
    fn modules_with_a_settings_page_offer_options() {
        for (key, name, _, page) in MODULES {
            if !page.is_empty() || *key == FullModuleKey::Apps {
                assert!(!module_rows(*key).is_empty(), "{name}");
            }
        }
    }
}
