// SPDX-License-Identifier: LicenseRef-Unknown
//! Native system-tray panel and DBusMenu card painted into a Bwliss scene.

use std::collections::HashMap;
use std::sync::Arc;

use bwliss_shell::icons::IconAsset;
use bwliss_shell::look::LookConfig;
use bwliss_shell::theme::ThemePalette;
use bwliss_shell::tray::{
    ordered_tray_items, tray_item_detail, tray_item_name, tray_item_wants_attention,
    tray_menu_label, TrayItem, TrayMenu, TrayMenuEntry,
};

use crate::render::{
    icon_vcenter, text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrayBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl TrayBox {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }

    #[allow(dead_code)]
    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }

    pub fn intersect(self, other: TrayBox) -> Option<TrayBox> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right > x && bottom > y {
            Some(TrayBox::new(x, y, right - x, bottom - y))
        } else {
            None
        }
    }
}

/// Pointer actions produced by the tray overlay. Both left/right/middle
/// routing and the hover/pressed comparisons share these identities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayHit {
    /// Outside the panel/card: dismiss the overlay.
    Close,
    /// Panel/card surface with no widget underneath.
    Panel,
    Settings,
    Row {
        item_key: String,
    },
    More {
        item_key: String,
    },
    RowMenuEntry {
        item_key: String,
        entry_id: i32,
        has_children: bool,
    },
    RowMenuBack,
    RowMenuBareOpen {
        item_key: String,
    },
    MenuEntry {
        item_key: String,
        entry_id: i32,
        has_children: bool,
    },
    MenuBack,
    MenuBareOpen {
        item_key: String,
    },
    /// Disabled entry or decorative area: swallow the click without closing.
    Noop,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrayUiState {
    /// Item whose row menu is grown (or animating closed) inside the panel.
    pub open_row: Option<String>,
    /// 0..1 reveal factor for the inline row menu and neighbor detachment.
    pub row_reveal: f32,
    /// Current DBusMenu submenu path (entry ids from the root).
    pub menu_path: Vec<i32>,
    /// Previous submenu path while sliding between pages.
    pub prev_menu_path: Option<Vec<i32>>,
    /// 0..1 horizontal slide progress between `prev_menu_path` and `menu_path`.
    pub menu_slide: f32,
    /// +1 when pushing into a submenu, -1 when popping back.
    pub menu_slide_dir: f32,
    /// Number of tray items hidden via `trayHidden`.
    pub hidden_count: usize,
    /// Vertical scroll offset for the panel list / standalone menu page.
    pub scroll: f32,
    /// Fractional-notch remainder for per-item wheel stepping.
    pub axis_accum: f32,
    pub hover: Option<TrayHit>,
    pub pressed: Option<TrayHit>,
}

pub struct TrayUi {
    pub scene: Scene,
    hits: Vec<(TrayBox, TrayHit)>,
    #[allow(dead_code)]
    pub panel: Option<TrayBox>,
    pub card: Option<TrayBox>,
    pub max_scroll: f32,
    pub scroll: f32,
}

impl TrayUi {
    /// Topmost hit at `(x, y)`; later-pushed widget regions win over the
    /// background panel/card and full-screen dismiss region.
    pub fn hit(&self, x: f32, y: f32) -> Option<TrayHit> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| hit.clone())
    }

    #[allow(dead_code)]
    pub fn hit_boxes(&self) -> impl Iterator<Item = (TrayBox, &TrayHit)> {
        self.hits.iter().map(|(rect, hit)| (*rect, hit))
    }
}

const DISABLED_ALPHA: f32 = glint::design::STATE_DISABLED;

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn color_alpha(color: Rgba, alpha: f32) -> Rgba {
    with_alpha(color, (color[3] * alpha).clamp(0.0, 1.0))
}

fn glass_alpha(look: &LookConfig) -> f32 {
    if look.glass_alpha.is_finite() {
        look.glass_alpha.clamp(0.0, 1.0)
    } else {
        0.32
    }
}

fn panel_surface(theme: &ThemePalette, look: &LookConfig) -> Rgba {
    // Match the control centre panel shell (surface_container at the
    // shared glass level) so tray panels don't read lighter/different.
    rgba(theme.surface_container, glass_alpha(look))
}

fn card_surface(theme: &ThemePalette, look: &LookConfig) -> Rgba {
    rgba(theme.surface_container, glass_alpha(look))
}

fn mix_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn row_surface_blended(theme: &ThemePalette, open_t: f32) -> Rgba {
    mix_rgba(
        rgba(theme.surface_container, 1.0),
        rgba(theme.surface_container_highest, 1.0),
        open_t,
    )
}

fn text_primary(theme: &ThemePalette) -> Rgba {
    rgba(theme.on_surface, 1.0)
}

fn text_secondary(theme: &ThemePalette) -> Rgba {
    rgba(theme.on_surface_variant, 1.0)
}

fn error_color(theme: &ThemePalette) -> Rgba {
    rgba(theme.error, 1.0)
}

fn outline(theme: &ThemePalette) -> Rgba {
    rgba(theme.outline_variant, 0.55)
}

fn secondary_container(theme: &ThemePalette) -> Rgba {
    rgba(theme.secondary_container, 1.0)
}

fn on_secondary_container(theme: &ThemePalette) -> Rgba {
    rgba(theme.on_secondary_container, 1.0)
}

fn estimate_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * (size * 0.56).max(1.0)
}

fn fit_text(text: &str, width: f32, size: f32) -> String {
    let max_chars = ((width / (size * 0.56).max(1.0)).floor() as usize).max(1);
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn push_hit(
    hits: &mut Vec<(TrayBox, TrayHit)>,
    rect: TrayBox,
    clip: TrayBox,
    hit: TrayHit,
) {
    if let Some(clipped) = rect.intersect(clip) {
        hits.push((clipped, hit));
    }
}

fn state_fill(theme: &ThemePalette, hovered: bool, pressed: bool) -> Rgba {
    glint::widgets::state_layer_color(text_primary(theme), hovered, pressed)
}

fn draw_icon_button(
    scene: &mut Scene,
    x: f32,
    y: f32,
    size: f32,
    icon: &str,
    icon_size: f32,
    theme: &ThemePalette,
    look: &LookConfig,
    hovered: bool,
    pressed: bool,
) {
    let fill = state_fill(theme, hovered, pressed);
    if fill[3] > 0.0 {
        let r = if pressed {
            look.rad(10.0).min(size * 0.5)
        } else {
            size * 0.5
        };
        scene.round_rect(x, y, size, size, r, fill);
    }
    scene.text_anchored(
        x + size * 0.5,
        icon_vcenter(y + size * 0.5, icon_size),
        icon,
        icon_size,
        400,
        text_secondary(theme),
        FontFamily::Icons,
        TextAnchor::Center,
    );
}

fn draw_item_icon(
    scene: &mut Scene,
    x: f32,
    y: f32,
    size: f32,
    item: &TrayItem,
    asset: Option<&Arc<IconAsset>>,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    if let Some(asset) = asset {
        scene.image(x, y, size, size, Arc::clone(asset), 1.0);
        return;
    }
    scene.circle(
        x + size * 0.5,
        y + size * 0.5,
        size * 0.5,
        color_alpha(text_primary(theme), 0.12),
    );
    let name = tray_item_name(item);
    let letter = name
        .trim()
        .chars()
        .next()
        .map(|ch| ch.to_uppercase().collect::<String>())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "?".to_owned());
    let letter_size = look.fs(size * 0.5).max(8.0).min(size);
    scene.text_anchored(
        x + size * 0.5,
        text_vcenter(y + size * 0.5, letter_size),
        letter,
        letter_size,
        640,
        text_secondary(theme),
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

fn entry_icon_asset(
    entry: &TrayMenuEntry,
    icons: &HashMap<String, Arc<IconAsset>>,
) -> Option<Arc<IconAsset>> {
    if let Some(name) = entry.icon_name.as_deref() {
        if let Some(asset) = icons.get(name) {
            return Some(Arc::clone(asset));
        }
    }
    entry.icon_pixmap.as_ref().and_then(|pixmap| {
        IconAsset::from_premultiplied_rgba(
            pixmap.width,
            pixmap.height,
            pixmap.premultiplied_rgba.clone(),
        )
        .ok()
        .map(Arc::new)
    })
}

fn entry_has_icon(entry: &TrayMenuEntry, icons: &HashMap<String, Arc<IconAsset>>) -> bool {
    entry.is_checked()
        || entry
            .icon_name
            .as_deref()
            .is_some_and(|name| icons.contains_key(name))
        || entry.icon_pixmap.is_some()
}

fn is_separator(entry: &TrayMenuEntry) -> bool {
    entry.separator
        || (tray_menu_label(&entry.label).trim().is_empty()
            && !entry.has_children()
            && entry.icon_name.is_none()
            && entry.icon_pixmap.is_none())
}

struct ResolvedMenu<'a> {
    back_label: Option<String>,
    entries: Vec<&'a TrayMenuEntry>,
    leads: bool,
    height: f32,
    row_h: f32,
    divider_h: f32,
    pad: f32,
}

fn resolve_menu<'a>(
    menu: Option<&'a TrayMenu>,
    path: &[i32],
    look: &LookConfig,
    icons: &HashMap<String, Arc<IconAsset>>,
) -> ResolvedMenu<'a> {
    let row_h = look.dp(look.context_menu.row_height).max(20.0);
    let divider_h = look.dp(9.0).max(5.0);
    let pad = look.dp(6.0).max(3.0);
    let Some(menu) = menu else {
        return ResolvedMenu {
            back_label: None,
            entries: Vec::new(),
            leads: false,
            height: row_h + 2.0 * pad,
            row_h,
            divider_h,
            pad,
        };
    };
    let mut current: &[TrayMenuEntry] = &menu.entries;
    let mut back_label = None;
    let mut valid = true;
    for id in path {
        let Some(entry) = current.iter().find(|entry| entry.id == *id && entry.visible) else {
            valid = false;
            break;
        };
        if entry.children.is_empty() {
            valid = false;
            break;
        }
        let label = tray_menu_label(&entry.label);
        back_label = Some(if label.trim().is_empty() {
            "Back".to_owned()
        } else {
            label
        });
        current = &entry.children;
    }
    if !valid {
        current = &menu.entries;
        back_label = None;
    }

    let mut entries: Vec<&TrayMenuEntry> = Vec::new();
    let mut last_was_sep = true;
    for entry in current.iter().filter(|entry| entry.visible) {
        if is_separator(entry) {
            if entries.is_empty() || last_was_sep {
                continue;
            }
            entries.push(entry);
            last_was_sep = true;
        } else {
            entries.push(entry);
            last_was_sep = false;
        }
    }
    while entries.last().is_some_and(|entry| is_separator(entry)) {
        entries.pop();
    }
    let leads = entries
        .iter()
        .any(|entry| !is_separator(entry) && entry_has_icon(entry, icons));
    let entries_h: f32 = entries
        .iter()
        .map(|entry| {
            if is_separator(entry) {
                divider_h
            } else {
                row_h
            }
        })
        .sum();
    let back_h = if back_label.is_some() {
        row_h + divider_h
    } else {
        0.0
    };
    let height = (2.0 * pad + back_h + entries_h).max(row_h + 2.0 * pad);
    ResolvedMenu {
        back_label,
        entries,
        leads,
        height,
        row_h,
        divider_h,
        pad,
    }
}

fn bare_open_fill(theme: &ThemePalette, hovered: bool, pressed: bool) -> Rgba {
    state_fill(theme, hovered, pressed)
}

#[allow(clippy::too_many_arguments)]
fn draw_bare_open(
    scene: &mut Scene,
    hits: &mut Vec<(TrayBox, TrayHit)>,
    item_key: &str,
    x: f32,
    y: f32,
    width: f32,
    row_h: f32,
    pad: f32,
    scroll: f32,
    row_clip: TrayBox,
    hover: Option<&TrayHit>,
    pressed: Option<&TrayHit>,
    standalone: bool,
    theme: &ThemePalette,
    look: &LookConfig,
) -> f32 {
    let hit = if standalone {
        TrayHit::MenuBareOpen {
            item_key: item_key.to_owned(),
        }
    } else {
        TrayHit::RowMenuBareOpen {
            item_key: item_key.to_owned(),
        }
    };
    let row_x = x + pad;
    let row_w = (width - 2.0 * pad).max(1.0);
    let row_y = y + pad - scroll;
    let lit = hover == Some(&hit);
    let down = pressed == Some(&hit);
    let lit_x = row_x + look.dp(4.0);
    let lit_w = (row_w - look.dp(8.0)).max(1.0);
    let fill = bare_open_fill(theme, lit || down, down);
    if fill[3] > 0.0 {
        scene.round_rect(
            lit_x,
            row_y + 2.0,
            lit_w,
            (row_h - 4.0).max(1.0),
            look.dp(if lit { 10.0 } else { 6.0 }),
            fill,
        );
    }
    let icon_size = look.dp(18.0).max(12.0);
    let label_size = look.fs(12.5).max(10.0);
    let cy = row_y + row_h * 0.5;
    scene.text_anchored(
        row_x + look.dp(10.0) + look.dp(10.0),
        icon_vcenter(cy, icon_size),
        "open_in_new",
        icon_size,
        400,
        text_secondary(theme),
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let text_x = row_x + look.dp(10.0) + look.dp(20.0) + look.dp(12.0);
    let text_w = (row_x + row_w - text_x - look.dp(10.0)).max(10.0);
    scene.text(
        text_x,
        text_vcenter(cy, label_size),
        fit_text("Open", text_w, label_size),
        label_size,
        520,
        text_primary(theme),
        FontFamily::Sans,
    );
    push_hit(
        hits,
        TrayBox::new(lit_x, row_y, lit_w, row_h),
        row_clip,
        hit,
    );
    (row_h + 2.0 * pad).max(1.0)
}

#[allow(clippy::too_many_arguments)]
fn draw_menu_page(
    scene: &mut Scene,
    hits: &mut Vec<(TrayBox, TrayHit)>,
    item_key: &str,
    menu: Option<&TrayMenu>,
    menu_path: &[i32],
    x: f32,
    y: f32,
    width: f32,
    scroll: f32,
    row_clip: TrayBox,
    icons: &HashMap<String, Arc<IconAsset>>,
    hover: Option<&TrayHit>,
    pressed: Option<&TrayHit>,
    standalone: bool,
    theme: &ThemePalette,
    look: &LookConfig,
) -> f32 {
    let page = resolve_menu(menu, menu_path, look, icons);
    let bare = page.back_label.is_none() && page.entries.is_empty();
    if bare {
        return draw_bare_open(
            scene,
            hits,
            item_key,
            x,
            y,
            width,
            page.row_h,
            page.pad,
            scroll,
            row_clip,
            hover,
            pressed,
            standalone,
            theme,
            look,
        );
    }

    let inner_x = x + page.pad;
    let inner_w = (width - 2.0 * page.pad).max(1.0);
    let mut cursor_y = y + page.pad - scroll;
    let label_size = look.fs(12.5).max(10.0);
    let lead_size = look.dp(18.0).max(12.0);

    if let Some(back_label) = page.back_label.as_deref() {
        let hit = if standalone {
            TrayHit::MenuBack
        } else {
            TrayHit::RowMenuBack
        };
        let lit = hover == Some(&hit);
        let down = pressed == Some(&hit);
        let row_y = cursor_y;
        let fill = state_fill(theme, lit || down, down);
        if fill[3] > 0.0 {
            scene.round_rect(
                inner_x,
                row_y + 2.0,
                inner_w,
                (page.row_h - 4.0).max(1.0),
                look.dp(if lit { 10.0 } else { 6.0 }),
                fill,
            );
        }
        let cy = row_y + page.row_h * 0.5;
        scene.text_anchored(
            inner_x + look.dp(10.0) + look.dp(10.0),
            icon_vcenter(cy, lead_size),
            "arrow_back",
            lead_size,
            400,
            text_secondary(theme),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        let text_x = inner_x + look.dp(10.0) + look.dp(20.0) + look.dp(12.0);
        let text_w = (inner_x + inner_w - text_x - look.dp(10.0)).max(10.0);
        scene.text(
            text_x,
            text_vcenter(cy, label_size),
            fit_text(back_label, text_w, label_size),
            label_size,
            600,
            text_secondary(theme),
            FontFamily::Sans,
        );
        push_hit(
            hits,
            TrayBox::new(inner_x, row_y, inner_w, page.row_h),
            row_clip,
            hit,
        );
        cursor_y += page.row_h;
        scene.rect(
            inner_x + look.dp(6.0),
            cursor_y + ((page.divider_h - 1.0) * 0.5).floor(),
            (inner_w - look.dp(12.0)).max(1.0),
            1.0,
            color_alpha(text_primary(theme), 0.1),
        );
        cursor_y += page.divider_h;
    }

    for entry in page.entries.iter().copied() {
        if is_separator(entry) {
            scene.rect(
                inner_x + look.dp(6.0),
                cursor_y + ((page.divider_h - 1.0) * 0.5).floor(),
                (inner_w - look.dp(12.0)).max(1.0),
                1.0,
                color_alpha(text_primary(theme), 0.1),
            );
            cursor_y += page.divider_h;
            continue;
        }
        let has_children = entry.has_children();
        let hit = if standalone {
            TrayHit::MenuEntry {
                item_key: item_key.to_owned(),
                entry_id: entry.id,
                has_children,
            }
        } else {
            TrayHit::RowMenuEntry {
                item_key: item_key.to_owned(),
                entry_id: entry.id,
                has_children,
            }
        };
        let off = !entry.enabled;
        let checked = entry.is_checked();
        let row_y = cursor_y;
        let lit = !off && (hover == Some(&hit) || pressed == Some(&hit));
        let down = !off && pressed == Some(&hit);
        let highlight = TrayBox::new(inner_x, row_y + 2.0, inner_w, (page.row_h - 4.0).max(1.0));
        let radius = look.dp(if lit || checked {
            look.context_menu.pill_radius
        } else {
            6.0
        });
        if checked {
            scene.round_rect(
                highlight.x,
                highlight.y,
                highlight.w,
                highlight.h,
                radius,
                secondary_container(theme),
            );
        }
        let state_base = if checked {
            on_secondary_container(theme)
        } else {
            text_primary(theme)
        };
        let state = glint::widgets::state_layer_color(state_base, lit, down);
        if state[3] > 0.0 {
            scene.round_rect(
                highlight.x,
                highlight.y,
                highlight.w,
                highlight.h,
                radius,
                state,
            );
        }
        let cy = row_y + page.row_h * 0.5;
        let label = tray_menu_label(&entry.label);
        let mut text_x = inner_x + look.dp(14.0);
        if page.leads {
            let lead_x = inner_x + look.dp(10.0);
            let lead_box_x = lead_x;
            let lead_box_w = look.dp(20.0);
            let icon_center_x = lead_box_x + lead_box_w * 0.5;
            let faded = |color: Rgba| {
                if off {
                    color_alpha(color, DISABLED_ALPHA)
                } else {
                    color
                }
            };
            if checked {
                scene.text_anchored(
                    icon_center_x,
                    icon_vcenter(cy, lead_size),
                    "check",
                    lead_size,
                    400,
                    faded(on_secondary_container(theme)),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            } else if let Some(asset) = entry_icon_asset(entry, icons) {
                scene.image(
                    icon_center_x - lead_size * 0.5,
                    cy - lead_size * 0.5,
                    lead_size,
                    lead_size,
                    asset,
                    if off { DISABLED_ALPHA } else { 1.0 },
                );
            }
            text_x = lead_x + lead_box_w + look.dp(12.0);
        }
        let chevron_w = if has_children { look.dp(24.0) } else { 0.0 };
        let right_pad = if has_children {
            look.dp(4.0)
        } else {
            look.dp(10.0)
        };
        let text_w =
            (inner_x + inner_w - right_pad - chevron_w - text_x).max(10.0);
        let text_color = if checked {
            on_secondary_container(theme)
        } else {
            text_primary(theme)
        };
        let text_color = if off {
            color_alpha(text_color, DISABLED_ALPHA)
        } else {
            text_color
        };
        if !label.is_empty() {
            scene.text(
                text_x,
                text_vcenter(cy, label_size),
                fit_text(&label, text_w, label_size),
                label_size,
                if checked { 600 } else { 520 },
                text_color,
                FontFamily::Sans,
            );
        }
        if has_children {
            scene.text_anchored(
                inner_x + inner_w - look.dp(6.0) - look.dp(9.0),
                icon_vcenter(cy, lead_size),
                "chevron_right",
                lead_size,
                400,
                if off {
                    color_alpha(text_secondary(theme), DISABLED_ALPHA)
                } else {
                    text_secondary(theme)
                },
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }
        push_hit(
            hits,
            TrayBox::new(highlight.x, row_y, highlight.w, page.row_h),
            row_clip,
            if off { TrayHit::Noop } else { hit },
        );
        cursor_y += page.row_h;
    }
    page.height
}

fn row_menu_box_height(
    menu: Option<&TrayMenu>,
    path: &[i32],
    icons: &HashMap<String, Arc<IconAsset>>,
    look: &LookConfig,
) -> f32 {
    let page = resolve_menu(menu, path, look, icons);
    let bare = page.back_label.is_none() && page.entries.is_empty();
    let menu_h = if bare { page.row_h + 2.0 * page.pad } else { page.height };
    1.0 + look.dp(4.0) + menu_h + look.dp(4.0)
}

/// Build the tray panel scene anchored to the bar. Returns the exact applied
/// vertical scroll so the host can clamp its state.
#[allow(clippy::too_many_arguments)]
pub fn build_tray_panel(
    items: &[TrayItem],
    item_icons: &HashMap<String, Arc<IconAsset>>,
    menu_icons: &HashMap<String, Arc<IconAsset>>,
    state: &TrayUiState,
    theme: &ThemePalette,
    look: &LookConfig,
    screen_w: f32,
    screen_h: f32,
    anchor: Option<TrayBox>,
    bar_offset: f32,
) -> TrayUi {
    let width = screen_w.max(1.0);
    let height = screen_h.max(1.0);
    let ordered = ordered_tray_items(items);
    let tray_count = ordered.len();
    let attention_count = ordered
        .iter()
        .filter(|item| tray_item_wants_attention(item))
        .count();

    let pad = look.dp(12.0);
    let header_h = look.dp(44.0);
    let header_gap = look.dp(4.0);
    let row_gap = look.dp(3.0);
    let side_pad = look.dp(17.0).max(look.dp(10.0)).min(width * 0.1);
    let panel_w = look
        .dp(340.0)
        .min((width - look.dp(34.0)).max(160.0))
        .min((width - 16.0).max(120.0));
    let max_panel_h = look
        .dp(760.0)
        .min((height - look.dp(90.0)).max(look.dp(200.0)))
        .min(height)
        .max(1.0);

    let row_head_h = look.dp(60.0).max(46.0);
    let row_inner_gap = row_gap;
    let mut row_info: Vec<(&TrayItem, f32, f32, f32, f32)> = Vec::with_capacity(ordered.len());
    let reveal = state.row_reveal.clamp(0.0, 1.0);
    let apart = look.dp(6.0);
    let slide_t = if state.prev_menu_path.is_some() {
        state.menu_slide.clamp(0.0, 1.0)
    } else {
        1.0
    };
    for (idx, item) in ordered.iter().enumerate() {
        let is_target = state.open_row.as_deref() == Some(item.key.as_str()) && item.has_menu();
        let row_reveal = if is_target { reveal } else { 0.0 };
        let menu_h = if row_reveal > 0.001 {
            let cur_h = row_menu_box_height(
                item.menu.as_ref(),
                &state.menu_path,
                menu_icons,
                look,
            );
            let target_h = if let Some(prev) = state.prev_menu_path.as_deref() {
                let prev_h = row_menu_box_height(item.menu.as_ref(), prev, menu_icons, look);
                prev_h + (cur_h - prev_h) * slide_t
            } else {
                cur_h
            };
            target_h * row_reveal
        } else {
            0.0
        };
        let top_gap = if idx > 0 { apart * row_reveal } else { 0.0 };
        let bot_gap = if idx + 1 < ordered.len() { apart * row_reveal } else { 0.0 };
        let card_h = row_head_h + menu_h;
        row_info.push((item, row_reveal, top_gap, bot_gap, card_h));
    }
    let rows_total: f32 = row_info
        .iter()
        .map(|(_, _, top_gap, bot_gap, card_h)| *top_gap + *card_h + *bot_gap)
        .sum::<f32>()
        + row_gap * row_info.len().saturating_sub(1) as f32;
    let footer_h = if state.hidden_count > 0 {
        look.dp(44.0)
    } else {
        0.0
    };
    let full_content_h = pad + header_h + header_gap + rows_total + footer_h + pad;
    let min_panel_h = (pad * 2.0 + header_h).min(max_panel_h);
    let panel_h = max_panel_h.min(full_content_h).max(min_panel_h);
    let panel_y = if look.bar.position == "bottom" {
        (height - bar_offset - panel_h).clamp(0.0, (height - panel_h).max(0.0))
    } else {
        bar_offset.clamp(0.0, (height - panel_h).max(0.0))
    };
    let max_panel_x = (width - panel_w).max(0.0);
    let edge_pad = side_pad.min(max_panel_x * 0.5);
    let panel_x = if let Some(anchor) = anchor {
        (anchor.cx() - panel_w * 0.5).clamp(edge_pad, (max_panel_x - edge_pad).max(edge_pad))
    } else {
        (max_panel_x - edge_pad).max(0.0)
    };
    let panel_box = TrayBox::new(panel_x, panel_y, panel_w, panel_h);
    let radius = look.rad(28.0).max(16.0).min(panel_w.min(panel_h) * 0.5);

    let list_top = panel_y + pad + header_h + header_gap;
    let list_bottom = panel_y + panel_h - pad - footer_h;
    let viewport_h = (list_bottom - list_top).max(0.0);
    let max_scroll = (rows_total - viewport_h).max(0.0);
    let scroll = if state.scroll.is_finite() {
        state.scroll.clamp(0.0, max_scroll)
    } else {
        0.0
    };

    let mut scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
    scene.clip = Some([panel_x, panel_y, panel_w, panel_h]);
    scene.outlined_round_rect(
        panel_x,
        panel_y,
        panel_w,
        panel_h,
        radius,
        1.0,
        panel_surface(theme, look),
        outline(theme),
    );

    let mut hits: Vec<(TrayBox, TrayHit)> = Vec::new();
    hits.push((
        TrayBox::new(0.0, 0.0, width, height),
        TrayHit::Close,
    ));
    hits.push((panel_box, TrayHit::Panel));

    // Header: title, count/attention summary, settings sheet button.
    let inner_x = panel_x + pad;
    let inner_w = (panel_w - 2.0 * pad).max(1.0);
    let header_cy = panel_y + pad + header_h * 0.5;
    let title_size = look.fs(16.0).max(12.0);
    scene.text(
        inner_x + look.dp(14.0),
        text_vcenter(header_cy, title_size),
        "Tray",
        title_size,
        600,
        text_primary(theme),
        FontFamily::Display,
    );
    let settings_size = look.dp(36.0).max(28.0);
    let settings_x = inner_x + inner_w - settings_size;
    let settings_y = header_cy - settings_size * 0.5;
    let settings_hit = TrayHit::Settings;
    draw_icon_button(
        &mut scene,
        settings_x,
        settings_y,
        settings_size,
        "settings",
        look.dp(20.0).max(14.0),
        theme,
        look,
        state.hover.as_ref() == Some(&settings_hit),
        state.pressed.as_ref() == Some(&settings_hit),
    );
    push_hit(
        &mut hits,
        TrayBox::new(settings_x, settings_y, settings_size, settings_size),
        panel_box,
        settings_hit,
    );
    let descriptor = if attention_count > 0 {
        if attention_count == 1 {
            "1 wants attention".to_owned()
        } else {
            format!("{attention_count} want attention")
        }
    } else if tray_count == 1 {
        "1 app".to_owned()
    } else {
        format!("{tray_count} apps")
    };
    let detail_size = look.fs(11.5).max(9.0);
    let detail_color = if attention_count > 0 {
        error_color(theme)
    } else {
        text_secondary(theme)
    };
    let detail_room = (settings_x - look.dp(8.0) - (inner_x + look.dp(46.0))).max(20.0);
    scene.text_anchored(
        settings_x - look.dp(8.0),
        text_vcenter(header_cy, detail_size),
        fit_text(&descriptor, detail_room, detail_size),
        detail_size,
        560,
        detail_color,
        FontFamily::Sans,
        TextAnchor::End,
    );

    let list_clip = TrayBox::new(panel_x, list_top, panel_w, viewport_h);
    let mut cursor_y = list_top - scroll;
    let row_x = panel_x + pad;
    let row_w = inner_w;
    let icon_size = look.dp(32.0).max(24.0);
    let name_size = look.fs(13.5).max(10.5);
    let row_detail_size = look.fs(11.5).max(9.5);
    let more_size = look.dp(36.0).max(28.0);
    let more_icon = look.dp(18.0).max(13.0);

    for (index, (item, row_reveal, top_gap, bot_gap, card_h)) in row_info.iter().enumerate() {
        cursor_y += *top_gap;
        let item_y = cursor_y;
        let open_t = *row_reveal;
        let row_rect = TrayBox::new(row_x, item_y, row_w, *card_h);
        let first = index == 0;
        let last = index + 1 == row_info.len();
        if row_rect.bottom() > list_top && row_rect.y < list_bottom {
            let open = open_t > 0.5;
            let outer = look.rad(20.0).max(12.0);
            let inner = look.dp(6.0).max(4.0);
            let top_r = if first { outer } else { inner + (outer - inner) * open_t };
            let bot_r = if last { outer } else { inner + (outer - inner) * open_t };
            let radii = [top_r, top_r, bot_r, bot_r];
            scene.round_rect_radii(
                row_rect.x,
                row_rect.y,
                row_rect.w,
                *card_h,
                radii,
                row_surface_blended(theme, open_t),
            );

            let row_hit = TrayHit::Row {
                item_key: item.key.clone(),
            };
            let hovered = state.hover.as_ref() == Some(&row_hit)
                || matches!(state.hover.as_ref(), Some(TrayHit::More { item_key }) if item_key == &item.key);
            let pressed = state.pressed.as_ref() == Some(&row_hit)
                || matches!(state.pressed.as_ref(), Some(TrayHit::More { item_key }) if item_key == &item.key);
            if hovered || open_t > 0.01 {
                let border_alpha = if open_t > 0.01 {
                    0.14 * open_t
                } else {
                    0.10
                };
                scene.outlined_round_rect_radii(
                    row_rect.x,
                    row_rect.y,
                    row_rect.w,
                    *card_h,
                    radii,
                    1.0,
                    [0.0; 4],
                    color_alpha(text_primary(theme), border_alpha),
                );
            }
            let layer_opacity =
                glint::widgets::slot_state_layer_opacity(hovered, pressed, open_t > 0.01);
            if layer_opacity > 0.0 {
                let layer_radii = if open_t > 0.01 {
                    [radii[0], radii[1], 0.0, 0.0]
                } else {
                    radii
                };
                glint::widgets::state_layer(
                    &mut scene,
                    crate::render::Rect::new(row_rect.x, row_rect.y, row_rect.w, row_head_h),
                    layer_radii,
                    text_primary(theme),
                    layer_opacity,
                );
            }

            let head_cy = item_y + row_head_h * 0.5;
            let icon_x = row_x + look.dp(14.0);
            let icon_y = head_cy - icon_size * 0.5;
            draw_item_icon(
                &mut scene,
                icon_x,
                icon_y,
                icon_size,
                item,
                item_icons.get(&item.key),
                theme,
                look,
            );
            let wants = tray_item_wants_attention(item);
            if wants {
                let dot = look.dp(9.0).max(7.0);
                scene.circle(
                    icon_x + icon_size - dot * 0.7,
                    icon_y + dot * 0.3,
                    dot * 0.5,
                    error_color(theme),
                );
            }

            let has_menu = item.has_menu();
            let more_x = row_x + row_w - more_size - look.dp(10.0);
            let text_x = icon_x + icon_size + look.dp(14.0);
            let text_right = if has_menu {
                more_x - look.dp(4.0)
            } else {
                row_x + row_w - look.dp(16.0)
            };
            let text_w = (text_right - text_x).max(20.0);
            let name = tray_item_name(item);
            let detail = tray_item_detail(item);
            let detail_line = if !detail.is_empty() {
                detail
            } else if wants {
                "Wants your attention".to_owned()
            } else {
                String::new()
            };
            let name_cy = if detail_line.is_empty() {
                head_cy
            } else {
                head_cy - look.dp(7.0)
            };
            scene.text(
                text_x,
                text_vcenter(name_cy, name_size),
                fit_text(&name, text_w, name_size),
                name_size,
                600,
                text_primary(theme),
                FontFamily::Sans,
            );
            if !detail_line.is_empty() {
                scene.text(
                    text_x,
                    text_vcenter(head_cy + look.dp(9.0), row_detail_size),
                    fit_text(&detail_line, text_w, row_detail_size),
                    row_detail_size,
                    420,
                    if wants {
                        error_color(theme)
                    } else {
                        text_secondary(theme)
                    },
                    FontFamily::Sans,
                );
            }

            push_hit(
                &mut hits,
                TrayBox::new(row_x, item_y, row_w, row_head_h),
                list_clip,
                row_hit,
            );

            if has_menu {
                let more_hit = TrayHit::More {
                    item_key: item.key.clone(),
                };
                let more_y = head_cy - more_size * 0.5;
                draw_icon_button(
                    &mut scene,
                    more_x,
                    more_y,
                    more_size,
                    if open { "expand_less" } else { "expand_more" },
                    more_icon,
                    theme,
                    look,
                    state.hover.as_ref() == Some(&more_hit),
                    state.pressed.as_ref() == Some(&more_hit),
                );
                push_hit(
                    &mut hits,
                    TrayBox::new(more_x, more_y, more_size, more_size),
                    list_clip,
                    more_hit,
                );
            }

            if open_t > 0.02 {
                let menu_top = item_y + row_head_h;
                let menu_box_h = (*card_h - row_head_h).max(0.0);
                if menu_box_h > 2.0 {
                    scene.rect(
                        row_x + look.dp(16.0),
                        menu_top + 0.5,
                        (row_w - look.dp(32.0)).max(1.0),
                        1.0,
                        color_alpha(text_primary(theme), 0.1 * open_t),
                    );
                }
                let menu_x = row_x + look.dp(4.0);
                let menu_w = (row_w - look.dp(8.0)).max(1.0);
                let menu_y = menu_top + 1.0 + look.dp(4.0);
                let menu_clip = list_clip.intersect(TrayBox::new(
                    row_x,
                    menu_top,
                    row_w,
                    menu_box_h,
                ));
                if let Some(menu_clip) = menu_clip {
                    if open_t >= 0.99 && state.prev_menu_path.is_none() {
                        draw_menu_page(
                            &mut scene,
                            &mut hits,
                            &item.key,
                            item.menu.as_ref(),
                            &state.menu_path,
                            menu_x,
                            menu_y,
                            menu_w,
                            0.0,
                            menu_clip,
                            menu_icons,
                            state.hover.as_ref(),
                            state.pressed.as_ref(),
                            false,
                            theme,
                            look,
                        );
                    } else {
                        let mut menu_scene = Scene::new([0.0; 4]);
                        let mut scratch_hits = Vec::new();
                        let slide_dx = if state.prev_menu_path.is_some() {
                            (1.0 - slide_t) * menu_w * state.menu_slide_dir
                        } else {
                            0.0
                        };
                        if let Some(prev) = state.prev_menu_path.as_deref() {
                            let mut prev_scene = Scene::new([0.0; 4]);
                            draw_menu_page(
                                &mut prev_scene,
                                &mut scratch_hits,
                                &item.key,
                                item.menu.as_ref(),
                                prev,
                                menu_x,
                                menu_y,
                                menu_w,
                                0.0,
                                menu_clip,
                                menu_icons,
                                None,
                                None,
                                false,
                                theme,
                                look,
                            );
                            let out_dx = -slide_t * menu_w * state.menu_slide_dir;
                            menu_scene.append_scaled_transformed(
                                &prev_scene,
                                (menu_x, menu_y),
                                1.0,
                                (out_dx, 0.0),
                                (1.0 - slide_t) * open_t,
                            );
                        }
                        let mut cur_scene = Scene::new([0.0; 4]);
                        draw_menu_page(
                            &mut cur_scene,
                            if open_t > 0.55 { &mut hits } else { &mut scratch_hits },
                            &item.key,
                            item.menu.as_ref(),
                            &state.menu_path,
                            menu_x,
                            menu_y,
                            menu_w,
                            0.0,
                            menu_clip,
                            menu_icons,
                            state.hover.as_ref(),
                            state.pressed.as_ref(),
                            false,
                            theme,
                            look,
                        );
                        menu_scene.append_scaled_transformed(
                            &cur_scene,
                            (menu_x, menu_y),
                            1.0,
                            (slide_dx, 0.0),
                            open_t,
                        );
                        scene.append_scaled_transformed(
                            &menu_scene,
                            (menu_x, menu_y),
                            1.0,
                            (0.0, 0.0),
                            1.0,
                        );
                    }
                }
            }
        }
        cursor_y += *card_h + *bot_gap + if index + 1 < row_info.len() { row_gap } else { 0.0 };
    }

    if state.hidden_count > 0 {
        let foot_y = panel_y + panel_h - pad - footer_h + look.dp(6.0);
        let foot_h = (footer_h - look.dp(6.0)).max(look.dp(32.0));
        let foot_hit = TrayHit::Settings;
        let hovered = state.hover.as_ref() == Some(&foot_hit);
        let pressed = state.pressed.as_ref() == Some(&foot_hit);
        let fill = state_fill(theme, hovered, pressed);
        if fill[3] > 0.0 {
            scene.round_rect(inner_x, foot_y, inner_w, foot_h, foot_h * 0.5, fill);
        }
        let foot_cy = foot_y + foot_h * 0.5;
        let eye_size = look.dp(18.0);
        scene.text_anchored(
            inner_x + look.dp(14.0) + eye_size * 0.5,
            icon_vcenter(foot_cy, eye_size),
            "visibility_off",
            eye_size,
            400,
            text_secondary(theme),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        let hidden_label = if state.hidden_count == 1 {
            "1 app hidden".to_owned()
        } else {
            format!("{} apps hidden", state.hidden_count)
        };
        let label_size = look.fs(13.0).max(10.0);
        scene.text(
            inner_x + look.dp(14.0) + eye_size + look.dp(10.0),
            text_vcenter(foot_cy, label_size),
            hidden_label,
            label_size,
            420,
            text_secondary(theme),
            FontFamily::Sans,
        );
        scene.text_anchored(
            inner_x + inner_w - look.dp(14.0),
            text_vcenter(foot_cy, label_size),
            "Manage",
            label_size,
            560,
            rgba(theme.primary, 1.0),
            FontFamily::Sans,
            TextAnchor::End,
        );
        push_hit(
            &mut hits,
            TrayBox::new(inner_x, foot_y, inner_w, foot_h),
            panel_box,
            foot_hit,
        );
    }

    // Keep the list scrollable with the wheel; the last row may end exactly at
    // the bottom padding.
    let _ = row_inner_gap;
    TrayUi {
        scene,
        hits,
        panel: Some(panel_box),
        card: None,
        max_scroll,
        scroll,
    }
}

/// Build the menu card that hangs off a bar slot for one item.
#[allow(clippy::too_many_arguments)]
pub fn build_tray_menu_card(
    item: &TrayItem,
    item_icon: Option<&Arc<IconAsset>>,
    menu_icons: &HashMap<String, Arc<IconAsset>>,
    state: &TrayUiState,
    theme: &ThemePalette,
    look: &LookConfig,
    screen_w: f32,
    screen_h: f32,
    anchor: Option<TrayBox>,
    bar_offset: f32,
) -> TrayUi {
    let width = screen_w.max(1.0);
    let height = screen_h.max(1.0);
    let pad = look.dp(12.0);
    let head_h = look.dp(52.0).max(44.0);
    let side_pad = look.dp(10.0);
    let page = resolve_menu(item.menu.as_ref(), &state.menu_path, look, menu_icons);
    let bare = page.back_label.is_none() && page.entries.is_empty();
    let menu_height = if bare { page.row_h + 2.0 * page.pad } else { page.height };

    let label_widths = page
        .entries
        .iter()
        .filter(|entry| !is_separator(entry))
        .map(|entry| {
            let label = tray_menu_label(&entry.label);
            let lead = if page.leads {
                look.dp(10.0) + look.dp(20.0) + look.dp(12.0)
            } else {
                look.dp(14.0)
            };
            let tail = if entry.has_children() {
                look.dp(24.0)
            } else {
                0.0
            };
            lead + estimate_width(&label, look.fs(12.5).max(10.0)) + tail + look.dp(16.0) + 2.0 * page.pad
        })
        .fold(look.dp(200.0), f32::max);
    let name = tray_item_name(item);
    let detail = tray_item_detail(item);
    let wants = tray_item_wants_attention(item);
    let name_size = look.fs(13.5).max(10.5);
    let detail_size = look.fs(11.0).max(9.0);
    let name_w = estimate_width(&name, name_size);
    let detail_w = if !detail.is_empty() {
        estimate_width(&detail, detail_size)
    } else if wants {
        estimate_width("Wants your attention", detail_size)
    } else {
        0.0
    };
    let icon_size = look.dp(26.0).max(20.0);
    let head_want = look.dp(13.0) + icon_size + look.dp(12.0)
        + name_w.max(detail_w)
        + look.dp(18.0);
    let desired_w = look.dp(220.0).max(head_want).max(label_widths);
    let card_w = desired_w
        .min(look.dp(320.0))
        .min((width - look.dp(20.0)).max(120.0));
    let in_submenu = !state.menu_path.is_empty();
    let radius = look.rad(if in_submenu { 24.0 } else { 20.0 }).max(12.0);
    let max_card_x = (width - card_w).max(0.0);
    let edge_pad = side_pad.min(max_card_x * 0.5);
    let card_x = if let Some(anchor) = anchor {
        (anchor.x - look.dp(2.0)).clamp(edge_pad, (max_card_x - edge_pad).max(edge_pad))
    } else {
        (max_card_x - edge_pad).max(0.0)
    };
    let full_h = head_h + 1.0 + menu_height;
    let max_h = (height - bar_offset - side_pad)
        .max(look.dp(120.0).min(height))
        .min(height)
        .max(1.0);
    let min_card_h = (head_h + 1.0 + page.row_h).min(max_h);
    let card_h = full_h.min(max_h).max(min_card_h);
    let card_y = if look.bar.position == "bottom" {
        (height - bar_offset - card_h).clamp(0.0, (height - card_h).max(0.0))
    } else {
        bar_offset.clamp(0.0, (height - card_h).max(0.0))
    };
    let card_box = TrayBox::new(card_x, card_y, card_w, card_h);
    let menu_top = card_y + head_h + 1.0;
    let menu_viewport_h = (card_y + card_h - menu_top).max(0.0);
    let max_scroll = (menu_height - menu_viewport_h).max(0.0);
    let scroll = if state.scroll.is_finite() {
        state.scroll.clamp(0.0, max_scroll)
    } else {
        0.0
    };

    let mut scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
    scene.clip = Some([card_x, card_y, card_w, card_h]);
    scene.outlined_round_rect(
        card_x,
        card_y,
        card_w,
        card_h,
        radius,
        1.0,
        card_surface(theme, look),
        outline(theme),
    );
    let mut hits: Vec<(TrayBox, TrayHit)> = Vec::new();
    hits.push((TrayBox::new(0.0, 0.0, width, height), TrayHit::Close));
    hits.push((card_box, TrayHit::Panel));

    // Header: item icon, name, detail.
    let head_cy = card_y + head_h * 0.5;
    let icon_x = card_x + look.dp(13.0);
    let icon_y = head_cy - icon_size * 0.5;
    draw_item_icon(
        &mut scene,
        icon_x,
        icon_y,
        icon_size,
        item,
        item_icon,
        theme,
        look,
    );
    let text_x = icon_x + icon_size + look.dp(12.0);
    let text_w = (card_x + card_w - look.dp(14.0) - text_x).max(20.0);
    let has_detail = !detail.is_empty() || wants;
    let name_y = if has_detail {
        text_vcenter(head_cy - look.dp(7.0), name_size)
    } else {
        text_vcenter(head_cy, name_size)
    };
    scene.text(
        text_x,
        name_y,
        fit_text(&name, text_w, name_size),
        name_size,
        600,
        text_primary(theme),
        FontFamily::Display,
    );
    if has_detail {
        let line = if !detail.is_empty() {
            detail
        } else {
            "Wants your attention".to_owned()
        };
        scene.text(
            text_x,
            text_vcenter(head_cy + look.dp(9.0), detail_size),
            fit_text(&line, text_w, detail_size),
            detail_size,
            450,
            if wants {
                error_color(theme)
            } else {
                text_secondary(theme)
            },
            FontFamily::Sans,
        );
    }
    scene.rect(
        card_x + look.dp(12.0),
        card_y + head_h + 0.5,
        (card_w - look.dp(24.0)).max(1.0),
        1.0,
        color_alpha(text_primary(theme), 0.1),
    );

    let menu_clip = TrayBox::new(card_x, menu_top, card_w, menu_viewport_h);
    let slide_t = if state.prev_menu_path.is_some() {
        state.menu_slide.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if state.prev_menu_path.is_some() && slide_t < 0.99 {
        let mut menu_scene = Scene::new([0.0; 4]);
        let mut scratch_hits = Vec::new();
        let slide_dx = (1.0 - slide_t) * card_w * state.menu_slide_dir;
        if let Some(prev) = state.prev_menu_path.as_deref() {
            let mut prev_scene = Scene::new([0.0; 4]);
            draw_menu_page(
                &mut prev_scene,
                &mut scratch_hits,
                &item.key,
                item.menu.as_ref(),
                prev,
                card_x,
                menu_top,
                card_w,
                0.0,
                menu_clip,
                menu_icons,
                None,
                None,
                true,
                theme,
                look,
            );
            let out_dx = -slide_t * card_w * state.menu_slide_dir;
            menu_scene.append_scaled_transformed(
                &prev_scene,
                (card_x, menu_top),
                1.0,
                (out_dx, 0.0),
                1.0 - slide_t,
            );
        }
        let mut cur_scene = Scene::new([0.0; 4]);
        draw_menu_page(
            &mut cur_scene,
            if slide_t > 0.55 {
                &mut hits
            } else {
                &mut scratch_hits
            },
            &item.key,
            item.menu.as_ref(),
            &state.menu_path,
            card_x,
            menu_top,
            card_w,
            scroll,
            menu_clip,
            menu_icons,
            state.hover.as_ref(),
            state.pressed.as_ref(),
            true,
            theme,
            look,
        );
        menu_scene.append_scaled_transformed(
            &cur_scene,
            (card_x, menu_top),
            1.0,
            (slide_dx, 0.0),
            slide_t,
        );
        scene.append_scaled_transformed(&menu_scene, (card_x, menu_top), 1.0, (0.0, 0.0), 1.0);
    } else {
        draw_menu_page(
            &mut scene,
            &mut hits,
            &item.key,
            item.menu.as_ref(),
            &state.menu_path,
            card_x,
            menu_top,
            card_w,
            scroll,
            menu_clip,
            menu_icons,
            state.hover.as_ref(),
            state.pressed.as_ref(),
            true,
            theme,
            look,
        );
    }
    let _ = pad;
    TrayUi {
        scene,
        hits,
        panel: None,
        card: Some(card_box),
        max_scroll,
        scroll,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::tray::{TrayMenu, TrayMenuEntry, TrayPixmap};

    fn item(key: &str, title: &str, status: &str) -> TrayItem {
        TrayItem {
            key: key.to_owned(),
            service: key.split('/').next().unwrap_or(key).to_owned(),
            path: key.split_once('/').map_or("/StatusNotifierItem", |(_, p)| p).to_owned(),
            id: title.to_lowercase(),
            title: title.to_owned(),
            status: status.to_owned(),
            category: "ApplicationStatus".to_owned(),
            icon_name: None,
            icon_theme_path: None,
            icon_pixmap: None,
            attention: status == "NeedsAttention",
            needs_attention: status == "NeedsAttention",
            attention_icon_name: None,
            attention_icon_pixmap: None,
            overlay_icon_name: None,
            overlay_icon_pixmap: None,
            item_is_menu: false,
            menu_path: None,
            tooltip_title: None,
            tooltip_body: None,
            menu: None,
        }
    }

    fn entry(id: i32, label: &str) -> TrayMenuEntry {
        TrayMenuEntry {
            id,
            label: label.to_owned(),
            enabled: true,
            visible: true,
            icon_name: None,
            icon_pixmap: None,
            toggle_type: None,
            toggle_state: 0,
            separator: false,
            children: Vec::new(),
        }
    }

    fn menu(entries: Vec<TrayMenuEntry>) -> TrayMenu {
        TrayMenu {
            revision: 1,
            entries,
        }
    }

    fn hit_center(ui: &TrayUi, hit: &TrayHit) -> (f32, f32) {
        let (rect, _) = ui
            .hit_boxes()
            .find(|(_, candidate)| *candidate == hit)
            .expect("hit box");
        (rect.cx(), rect.cy())
    }

    #[test]
    fn panel_lists_sorted_rows_and_routes_controls() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut a = item(":1.1/StatusNotifierItem", "zeta", "Passive");
        a.tooltip_body = Some("Idle".to_owned());
        let b = item(":1.2/StatusNotifierItem", "alpha", "NeedsAttention");
        let mut c = item(":1.3/StatusNotifierItem", "beta", "Active");
        c.menu_path = Some("/MenuBar".to_owned());
        c.menu = Some(menu(vec![entry(7, "_Open")]));
        let items = vec![a, b, c];
        let state = TrayUiState::default();
        let anchor = TrayBox::new(300.0, 0.0, 120.0, 35.0);
        let ui = build_tray_panel(
            &items,
            &HashMap::new(),
            &HashMap::new(),
            &state,
            &theme,
            &look,
            1280.0,
            800.0,
            Some(anchor),
            44.0,
        );
        assert!(ui.scene.texts.iter().any(|text| text.text == "Tray"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "1 wants attention"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "Alpha"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "Beta"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "Zeta"));
        // Attention sorts first, active second, passive third.
        let alpha = ui
            .hit_boxes()
            .find(|(_, hit)| matches!(hit, TrayHit::Row { item_key } if item_key == ":1.2/StatusNotifierItem"))
            .map(|(rect, _)| rect)
            .unwrap();
        let beta = ui
            .hit_boxes()
            .find(|(_, hit)| matches!(hit, TrayHit::Row { item_key } if item_key == ":1.3/StatusNotifierItem"))
            .map(|(rect, _)| rect)
            .unwrap();
        let zeta = ui
            .hit_boxes()
            .find(|(_, hit)| matches!(hit, TrayHit::Row { item_key } if item_key == ":1.1/StatusNotifierItem"))
            .map(|(rect, _)| rect)
            .unwrap();
        assert!(alpha.y < beta.y && beta.y < zeta.y);
        assert_eq!(
            ui.hit(alpha.x + 4.0, alpha.y + 4.0),
            Some(TrayHit::Row {
                item_key: ":1.2/StatusNotifierItem".to_owned()
            })
        );
        let more = TrayHit::More {
            item_key: ":1.3/StatusNotifierItem".to_owned(),
        };
        let (mx, my) = hit_center(&ui, &more);
        assert_eq!(ui.hit(mx, my), Some(more));
        let settings = TrayHit::Settings;
        let (sx, sy) = hit_center(&ui, &settings);
        assert_eq!(ui.hit(sx, sy), Some(settings));
        // Clicking outside the panel dismisses.
        assert_eq!(ui.hit(4.0, 790.0), Some(TrayHit::Close));
    }

    #[test]
    fn open_row_shows_menu_submenus_and_disabled_entries() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut sub = entry(2, "Sub");
        sub.children = vec![entry(3, "_Child")];
        let mut disabled = entry(4, "Disabled");
        disabled.enabled = false;
        let mut sep = entry(5, "");
        sep.separator = true;
        let mut item = item(":1.1/StatusNotifierItem", "App", "Active");
        item.menu_path = Some("/MenuBar".to_owned());
        item.menu = Some(menu(vec![entry(1, "_Open"), sep, sub, disabled]));
        let mut state = TrayUiState {
            open_row: Some(item.key.clone()),
            row_reveal: 1.0,
            ..TrayUiState::default()
        };
        let ui = build_tray_panel(
            &[item.clone()],
            &HashMap::new(),
            &HashMap::new(),
            &state,
            &theme,
            &look,
            1280.0,
            800.0,
            None,
            44.0,
        );
        assert!(ui.scene.texts.iter().any(|text| text.text == "Open"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "Sub"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "Disabled"));
        let open_hit = TrayHit::RowMenuEntry {
            item_key: item.key.clone(),
            entry_id: 1,
            has_children: false,
        };
        assert_eq!(
            { let (x, y) = hit_center(&ui, &open_hit); ui.hit(x, y) },
            Some(open_hit)
        );
        let sub_hit = TrayHit::RowMenuEntry {
            item_key: item.key.clone(),
            entry_id: 2,
            has_children: true,
        };
        let (sub_x, sub_y) = hit_center(&ui, &sub_hit);
        assert_eq!(ui.hit(sub_x, sub_y), Some(sub_hit));
        // Disabled rows are swallowed by the panel surface rather than fired.
        let disabled = ui
            .hit_boxes()
            .find(|(_, hit)| matches!(hit, TrayHit::RowMenuEntry { entry_id: 4, .. }));
        assert!(disabled.is_none());
        // Submenu page shows back row and the child entry.
        state.menu_path.push(2);
        let sub_ui = build_tray_panel(
            &[item.clone()],
            &HashMap::new(),
            &HashMap::new(),
            &state,
            &theme,
            &look,
            1280.0,
            800.0,
            None,
            44.0,
        );
        assert!(sub_ui.scene.texts.iter().any(|text| text.text == "Sub"));
        assert!(sub_ui.scene.texts.iter().any(|text| text.text == "Child"));
        let child_hit = TrayHit::RowMenuEntry {
            item_key: item.key.clone(),
            entry_id: 3,
            has_children: false,
        };
        let (cx, cy) = hit_center(&sub_ui, &child_hit);
        assert_eq!(sub_ui.hit(cx, cy), Some(child_hit));
        let (bx, by) = hit_center(&sub_ui, &TrayHit::RowMenuBack);
        assert_eq!(sub_ui.hit(bx, by), Some(TrayHit::RowMenuBack));
    }

    #[test]
    fn menu_card_clamps_and_has_bare_open_and_scroll_clamp() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut item = item(":1.1/StatusNotifierItem", "App", "Active");
        item.menu_path = Some("/MenuBar".to_owned());
        item.menu = Some(menu((1..=12).map(|id| entry(id, &format!("Item {id}"))).collect()));
        let state = TrayUiState::default();
        let ui = build_tray_menu_card(
            &item,
            None,
            &HashMap::new(),
            &state,
            &theme,
            &look,
            800.0,
            500.0,
            Some(TrayBox::new(780.0, 0.0, 20.0, 35.0)),
            44.0,
        );
        let card = ui.card.expect("card");
        assert!(card.right() <= 800.0 - 10.0 + 0.01);
        assert!(card.bottom() <= 500.0);
        assert!(ui.max_scroll > 0.0);
        assert!(ui.scene.texts.iter().any(|text| text.text == "App"));

        // No menu data still presents the single Open row.
        item.menu = None;
        let bare = build_tray_menu_card(
            &item,
            None,
            &HashMap::new(),
            &state,
            &theme,
            &look,
            800.0,
            500.0,
            None,
            44.0,
        );
        assert!(bare.scene.texts.iter().any(|text| text.text == "Open"));
        let open = TrayHit::MenuBareOpen {
            item_key: ":1.1/StatusNotifierItem".to_owned(),
        };
        let (x, y) = hit_center(&bare, &open);
        assert_eq!(bare.hit(x, y), Some(open));
    }

    #[test]
    fn menu_separators_collapse_and_toggle_state_checked() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut sep = entry(9, "");
        sep.separator = true;
        let mut check = entry(2, "Mute");
        check.toggle_type = Some("checkmark".to_owned());
        check.toggle_state = 1;
        let mut item = item(":1.1/StatusNotifierItem", "Sound", "Active");
        item.menu_path = Some("/MenuBar".to_owned());
        item.menu = Some(menu(vec![sep.clone(), entry(1, "Play"), sep.clone(), sep.clone(), check, sep]));
        let state = TrayUiState::default();
        let ui = build_tray_menu_card(
            &item,
            None,
            &HashMap::new(),
            &state,
            &theme,
            &look,
            960.0,
            700.0,
            None,
            44.0,
        );
        assert!(ui.scene.texts.iter().any(|text| text.text == "Play"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "Mute"));
        // A checkmark icon is drawn for the checked entry.
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "check" && text.family == FontFamily::Icons));
        let hit = TrayHit::MenuEntry {
            item_key: ":1.1/StatusNotifierItem".to_owned(),
            entry_id: 2,
            has_children: false,
        };
        let (x, y) = hit_center(&ui, &hit);
        assert_eq!(ui.hit(x, y), Some(hit));
    }

    #[test]
    fn pixmap_entry_icon_rasterizes_without_panicking() {
        let pixmap = TrayPixmap {
            width: 1,
            height: 1,
            premultiplied_rgba: vec![255, 0, 0, 255],
        };
        let mut entry = entry(1, "Icon");
        entry.icon_pixmap = Some(pixmap);
        let asset = entry_icon_asset(&entry, &HashMap::new());
        assert!(asset.is_some());
    }

    #[test]
    fn checked_entry_keeps_rounded_radius_and_renders_hover_layer() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut check = entry(2, "Mute");
        check.toggle_type = Some("checkmark".to_owned());
        check.toggle_state = 1;
        let mut item = item(":1.1/StatusNotifierItem", "Sound", "Active");
        item.menu_path = Some("/MenuBar".to_owned());
        item.menu = Some(menu(vec![check]));
        let hit = TrayHit::MenuEntry {
            item_key: item.key.clone(),
            entry_id: 2,
            has_children: false,
        };
        let rest_ui = build_tray_menu_card(
            &item,
            None,
            &HashMap::new(),
            &TrayUiState::default(),
            &theme,
            &look,
            960.0,
            700.0,
            None,
            44.0,
        );
        let hover_ui = build_tray_menu_card(
            &item,
            None,
            &HashMap::new(),
            &TrayUiState {
                hover: Some(hit),
                ..TrayUiState::default()
            },
            &theme,
            &look,
            960.0,
            700.0,
            None,
            44.0,
        );
        assert!(hover_ui.scene.rects.len() > rest_ui.scene.rects.len());
    }

    #[test]
    fn panel_uses_expand_icons_and_highlights_hovered_row() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut app = item(":1.1/StatusNotifierItem", "App", "Active");
        app.menu_path = Some("/MenuBar".to_owned());
        app.menu = Some(menu(vec![entry(1, "Open")]));
        let rest_ui = build_tray_panel(
            &[app.clone()],
            &HashMap::new(),
            &HashMap::new(),
            &TrayUiState::default(),
            &theme,
            &look,
            1280.0,
            800.0,
            None,
            44.0,
        );
        assert!(rest_ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "expand_more" && text.family == FontFamily::Icons));
        let hover_ui = build_tray_panel(
            &[app.clone()],
            &HashMap::new(),
            &HashMap::new(),
            &TrayUiState {
                hover: Some(TrayHit::Row {
                    item_key: app.key.clone(),
                }),
                ..TrayUiState::default()
            },
            &theme,
            &look,
            1280.0,
            800.0,
            None,
            44.0,
        );
        assert!(hover_ui.scene.rects.len() > rest_ui.scene.rects.len());
        let open_ui = build_tray_panel(
            &[app.clone()],
            &HashMap::new(),
            &HashMap::new(),
            &TrayUiState {
                open_row: Some(app.key),
                row_reveal: 1.0,
                ..TrayUiState::default()
            },
            &theme,
            &look,
            1280.0,
            800.0,
            None,
            44.0,
        );
        assert!(open_ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "expand_less" && text.family == FontFamily::Icons));
    }

    #[test]
    fn menu_card_morphs_radius_in_submenu_and_slides() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut sub = entry(2, "More");
        sub.children = vec![entry(3, "Nested")];
        let mut app = item(":1.1/StatusNotifierItem", "App", "Active");
        app.menu_path = Some("/MenuBar".to_owned());
        app.menu = Some(menu(vec![entry(1, "Root"), sub]));
        let root_ui = build_tray_menu_card(
            &app,
            None,
            &HashMap::new(),
            &TrayUiState::default(),
            &theme,
            &look,
            960.0,
            700.0,
            None,
            44.0,
        );
        let slide_ui = build_tray_menu_card(
            &app,
            None,
            &HashMap::new(),
            &TrayUiState {
                menu_path: vec![2],
                prev_menu_path: Some(Vec::new()),
                menu_slide: 0.7,
                menu_slide_dir: 1.0,
                ..TrayUiState::default()
            },
            &theme,
            &look,
            960.0,
            700.0,
            None,
            44.0,
        );
        assert!(slide_ui.scene.rects[0].radii[0] > root_ui.scene.rects[0].radii[0]);
        assert!(slide_ui.scene.texts.iter().any(|text| text.text == "Root"));
        assert!(slide_ui.scene.texts.iter().any(|text| text.text == "Nested"));
    }
}
