// SPDX-License-Identifier: MPL-2.0
//! Dock layout, hit testing, animation and scene painting.

use super::*;

// ---------------------------------------------------------------------------
// Dock
// ---------------------------------------------------------------------------

/// Logical height of the transparent bottom dock layer surface (includes
/// headroom above the pill for magnified icons).
pub const DOCK_SURFACE_HEIGHT: f32 = 112.0;

/// Surface height that leaves room above a peak-magnified, lifted icon for
/// the two-line tooltip (gap + rest lift offset), on top of the bottom
/// margin and the resting icon floor offset inside the shell.
pub fn dock_surface_height(look: &LookConfig) -> f32 {
    let peak = if look.dock.magnify {
        look.dock.magnify_scale.max(1.0)
    } else {
        1.0
    };
    let tip = glint::widgets::TooltipStyle::lucid(look.dp(1.0), look.fs(1.0));
    let tip_h = tip.pad_y * 2.0 + tip.label_size * 1.22 + tip.line_gap + tip.detail_size * 1.22;
    let needed = look.dock_bottom_margin_px()
        + (look.dock_shell_height() - look.dock_slot_size()) * 0.5
        + look.dock_slot_size() * peak
        + look.dock_hover_lift(true).max(0.0)
        + look.dp(6.0)
        + tip_h
        + look.dp(4.0);
    needed.ceil().max(DOCK_SURFACE_HEIGHT)
}
pub const DOCK_SIDE_MARGIN: f32 = 16.0;
pub const DOCK_MIN_ICON: f32 = 24.0;
pub const DOCK_MIN_SPACING: f32 = 3.0;
/// Width of the capsule separator between pinned and running groups.
pub const DOCK_SEPARATOR_WIDTH: f32 = 3.0;
/// Icon assets are rasterized at peak magnification resolution by the shell;
/// this constant is kept for compatibility with older layout callers.
#[allow(dead_code)]
pub const DOCK_ICON_RASTER: u32 = 96;
/// Exclusive zone reserved from the bottom edge (visible pill + margin).
pub const DOCK_EXCLUSIVE_ZONE: f32 = 80.0;
/// Lucid magnification energy tween duration (140 ms OutCubic).
pub const DOCK_MAGNIFY_ENERGY_SECS: f32 = 0.240;
/// Lucid iconRow spacing and runningGroup lead (authored dp tokens).
pub const DOCK_ROW_SPACING: f32 = 10.0;
pub const DOCK_RUNNING_LEAD: f32 = 21.0;
pub const DOCK_LAUNCH_BOUNCE_VELOCITY: f32 = -380.0;

/// One visual dock entry, with its icon already resolved from the cache.
#[derive(Clone, Debug)]
pub struct DockEntry {
    pub key: String,
    pub name: String,
    pub pinned: bool,
    pub running: bool,
    pub focused: bool,
    pub window_count: usize,
    pub icon: Option<Arc<IconAsset>>,
}

/// Input to the pure dock layout and painter.
#[derive(Clone, Debug)]
pub struct DockModel {
    pub width: f32,
    pub height: f32,
    pub entries: Vec<DockEntry>,
    pub hover: Option<usize>,
    pub pressed: Option<usize>,
    /// Animated hover tooltip frame (libglint `TooltipTracker`);
    /// replaces the instant hover tooltip, including during exit.
    pub tip: Option<DockTip>,
    /// Latest pointer position in surface logical pixels (kept on leave so a
    /// fading magnification lobe stays anchored to the last pointer spot).
    pub pointer_x: Option<f32>,
}

/// One frame of the animated dock tooltip (tracker output + target).
#[derive(Clone, Debug)]
pub struct DockTip {
    pub index: usize,
    pub label: String,
    pub detail: Option<String>,
    pub alpha: f32,
    pub scale: f32,
    pub y_offset: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockHit {
    Item(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockSlot {
    /// Index into `DockModel::entries`.
    pub index: usize,
    /// Interaction zone including magnified icon headroom.
    pub hit: Rect,
    /// Magnified icon box on the current reflowed row, anchored to the floor.
    pub icon: Rect,
    /// Cosine-lobe magnification scale applied to this slot (>= 1).
    pub scale: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockLayout {
    pub surface: Rect,
    pub panel: Rect,
    /// [top-left, top-right, bottom-right, bottom-left] shell radii.
    pub panel_radii: [f32; 4],
    pub icon_size: f32,
    pub glyph_size: f32,
    pub icon_inset: f32,
    pub spacing: f32,
    pub slots: Vec<DockSlot>,
    pub separator: Option<Rect>,
    /// Index of the last pinned slot before the pinned/running separator.
    pub separator_after: Option<usize>,
    pub headroom_top: f32,
    /// Y coordinate of the dock floor (icon bottom at rest).
    pub slot_bottom: f32,
    pub item_count: usize,
    pub rest_width: f32,
    pub mag_width: f32,
    pub mag_energy: f32,
    pub magnify_peak: f32,
}

pub fn dock_row_width(icon: f32, gap: f32, count: usize) -> f32 {
    if count == 0 {
        0.0
    } else {
        count as f32 * icon + count.saturating_sub(1) as f32 * gap
    }
}

pub fn dock_rest_total_width(
    icon: f32,
    gap: f32,
    pinned: usize,
    running: usize,
    row_spacing: f32,
    lead: f32,
) -> f32 {
    let pinned_width = dock_row_width(icon, gap, pinned);
    let running_width = dock_row_width(icon, gap, running);
    pinned_width
        + running_width
        + if pinned > 0 && running > 0 {
            row_spacing
        } else {
            0.0
        }
        + if running > 0 { lead } else { 0.0 }
}

#[derive(Clone, Copy)]
pub struct DockRestMetrics {
    pub pinned: usize,
    pub running: usize,
    pub visible: usize,
    pub icon: f32,
    pub gap: f32,
    pub pad_left: f32,
    pub pad_total: f32,
    pub row_spacing: f32,
    pub lead: f32,
    pub pinned_width: f32,
    pub running_width: f32,
    pub rest_width: f32,
}

impl DockRestMetrics {
    pub fn pitch(&self) -> f32 {
        self.icon + self.gap
    }

    pub fn content_left(&self, width: f32) -> f32 {
        (width - (self.rest_width + self.pad_total)) * 0.5 + self.pad_left
    }

    pub fn has_separator(&self) -> bool {
        self.pinned > 0 && self.running > 0
    }

    pub fn running_row_left(&self, content_left: f32, pinned_growth: f32) -> f32 {
        content_left
            + self.pinned_width
            + pinned_growth
            + if self.has_separator() {
                self.row_spacing
            } else {
                0.0
            }
            + if self.running > 0 { self.lead } else { 0.0 }
    }
}

pub fn dock_rest_metrics(width: f32, entries: &[DockEntry], look: &LookConfig) -> DockRestMetrics {
    let base_icon = look.dock_slot_size();
    let base_gap = look.dock_spacing_px();
    let pad_left = look.dp(12.0);
    let pad_total = look.dp(24.0);
    let row_spacing = look.dp(DOCK_ROW_SPACING);
    let lead = look.dp(DOCK_RUNNING_LEAD);
    let split = entries.iter().position(|entry| !entry.pinned);
    let counts = |visible: usize| -> (usize, usize) {
        let pinned = split.map(|index| index.min(visible)).unwrap_or(visible);
        (pinned, visible - pinned)
    };
    let max_panel_w = (width - 2.0 * DOCK_SIDE_MARGIN).max(1.0).min(width);
    let mut icon = base_icon;
    let mut gap = base_gap;
    let mut visible = entries.len();
    let (pinned, running) = counts(visible);
    let base_row = dock_rest_total_width(icon, gap, pinned, running, row_spacing, lead);
    if base_row + pad_total > max_panel_w + 0.001 {
        let max_row = (max_panel_w - pad_total).max(1.0);
        // Shrink the scalable icon/gap portion while keeping the row lead
        // fixed, then hide trailing items only if the minimum still cannot
        // fit on very narrow outputs.
        for _ in 0..6 {
            let (pinned, running) = counts(visible);
            let row = dock_rest_total_width(icon, gap, pinned, running, row_spacing, lead);
            if row <= max_row + 0.001 {
                break;
            }
            let fixed = (if pinned > 0 && running > 0 {
                row_spacing
            } else {
                0.0
            }) + if running > 0 { lead } else { 0.0 };
            let variable = (row - fixed).max(0.001);
            let ratio = ((max_row - fixed).max(0.001) / variable).clamp(0.0, 1.0);
            let next_icon = (icon * ratio).max(DOCK_MIN_ICON);
            let next_gap = (gap * ratio).max(DOCK_MIN_SPACING);
            if (next_icon - icon).abs() < 1e-4 && (next_gap - gap).abs() < 1e-4 {
                break;
            }
            icon = next_icon;
            gap = next_gap;
        }
        while visible > 0 {
            let (pinned, running) = counts(visible);
            if dock_rest_total_width(icon, gap, pinned, running, row_spacing, lead) + pad_total
                <= max_panel_w + 0.001
            {
                break;
            }
            visible -= 1;
        }
    }
    let (pinned, running) = counts(visible);
    let pinned_width = dock_row_width(icon, gap, pinned);
    let running_width = dock_row_width(icon, gap, running);
    let rest_width = dock_rest_total_width(icon, gap, pinned, running, row_spacing, lead);
    DockRestMetrics {
        pinned,
        running,
        visible,
        icon,
        gap,
        pad_left,
        pad_total,
        row_spacing,
        lead,
        pinned_width,
        running_width,
        rest_width,
    }
}

/// Maps a screen-space pointer x onto the Lucid dock row that owns it at the
/// resting geometry. Each `DockRow` has its own hover area and cosine field.
pub fn dock_row_for_pointer(
    rest: &DockRestMetrics,
    width: f32,
    pointer_x: Option<f32>,
) -> Option<usize> {
    let pointer = pointer_x?;
    if !pointer.is_finite() {
        return None;
    }
    let content_left = rest.content_left(width);
    if rest.pinned > 0 && pointer >= content_left && pointer <= content_left + rest.pinned_width {
        return Some(0);
    }
    if rest.running > 0 {
        let row_left = rest.running_row_left(content_left, 0.0);
        if pointer >= row_left && pointer <= row_left + rest.running_width {
            return Some(1);
        }
    }
    None
}

/// The macOS (US patent 7,434,177) cosine lobe falloff:
/// `cos(pi * d / (2 * mag_width)) * energy` for `d < mag_width`, else 0.
pub fn dock_cosine_falloff(distance: f32, mag_width: f32, energy: f32) -> f32 {
    if energy <= 0.001 || mag_width <= 0.0 || !distance.is_finite() || distance >= mag_width {
        return 0.0;
    }
    let angle = std::f32::consts::PI * distance / (2.0 * mag_width);
    angle.cos().max(0.0) * energy.clamp(0.0, 1.0)
}

/// Settled or animated magnification scale for one slot.
#[allow(dead_code)]
pub fn dock_cosine_scale(distance: f32, mag_width: f32, peak: f32, energy: f32) -> f32 {
    1.0 + (peak.max(1.0) - 1.0) * dock_cosine_falloff(distance, mag_width, energy)
}

/// `Easing.OutCubic` for the 140 ms magnification energy tween.
pub fn dock_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

pub fn dock_row_growth(
    rest: &DockRestMetrics,
    row: usize,
    pointer_local: f32,
    mag_width: f32,
    peak: f32,
    energy: f32,
) -> f32 {
    if energy <= 0.001 || mag_width <= 0.0 {
        return 0.0;
    }
    let count = if row == 0 { rest.pinned } else { rest.running };
    let pitch = rest.pitch();
    let mut growth = 0.0;
    for index in 0..count {
        let center = index as f32 * pitch + rest.icon * 0.5;
        let distance = (pointer_local - center).abs();
        let falloff = dock_cosine_falloff(distance, mag_width, energy);
        let scale = 1.0 + (peak - 1.0) * falloff;
        growth += rest.icon * (scale - 1.0);
    }
    growth
}

/// Pure dock geometry with Lucid defaults and resting (unmagnified) layout.
#[allow(dead_code)]
pub fn dock_layout(width: f32, height: f32, entries: &[DockEntry]) -> DockLayout {
    dock_layout_animated(width, height, entries, &LookConfig::default(), None, 0.0)
}

/// Resting layout with injected look configuration.
pub fn dock_layout_look(
    width: f32,
    height: f32,
    entries: &[DockEntry],
    look: &LookConfig,
) -> DockLayout {
    dock_layout_animated(width, height, entries, look, None, 0.0)
}

/// Exact Lucid dock layout: per-row cosine magnification fields, symmetric
/// shell recentre, bottom-anchored icon scaling and pointer-aware hit zones.
pub fn dock_layout_animated(
    width: f32,
    height: f32,
    entries: &[DockEntry],
    look: &LookConfig,
    pointer_x: Option<f32>,
    energy: f32,
) -> DockLayout {
    let metrics = dock_rest_metrics(width.max(1.0), entries, look);
    let enabled = look.dock.magnify && look.dock.magnify_scale > 1.001;
    let single = if enabled { energy.clamp(0.0, 1.0) } else { 0.0 };
    let active_row = dock_row_for_pointer(&metrics, width.max(1.0), pointer_x);
    let rows = [
        if active_row == Some(0) { single } else { 0.0 },
        if active_row == Some(1) { single } else { 0.0 },
    ];
    dock_layout_animated_rows(width, height, entries, look, pointer_x, rows)
}

/// Animated dock layout with independent pinned/running row energies, as the
/// two Lucid `DockRow` hover handlers tween their own 140 ms energy terms.
pub fn dock_layout_animated_rows(
    width: f32,
    height: f32,
    entries: &[DockEntry],
    look: &LookConfig,
    pointer_x: Option<f32>,
    row_energy: [f32; 2],
) -> DockLayout {
    let width = width.max(1.0);
    let height = height.max(1.0);
    let surface = Rect {
        x: 0.0,
        y: 0.0,
        w: width,
        h: height,
    };
    let base_icon = look.dock_slot_size();
    let base_gap = look.dock_spacing_px();
    let inset = look.dock_icon_inset();
    let pad_left = look.dp(12.0);
    let pad_total = look.dp(24.0);
    let row_spacing = look.dp(DOCK_ROW_SPACING);
    let lead = look.dp(DOCK_RUNNING_LEAD);
    let entry_count = entries.len();
    let base_shell_h = base_icon + look.dp(20.0);
    let base_panel_y = (height - look.dock_bottom_margin_px() - base_shell_h).max(0.0);
    let base_radius = look.dock_shell_radius(base_shell_h);
    let base_radii = if look.dock.style == "notch" {
        [base_radius, base_radius, 0.0, 0.0]
    } else {
        [base_radius; 4]
    };
    if entry_count == 0 {
        return DockLayout {
            surface,
            panel: Rect {
                x: width * 0.5,
                y: base_panel_y,
                w: 0.0,
                h: base_shell_h,
            },
            panel_radii: base_radii,
            icon_size: base_icon,
            glyph_size: (base_icon - 2.0 * inset).max(1.0),
            icon_inset: inset,
            spacing: base_gap,
            slots: Vec::new(),
            separator: None,
            separator_after: None,
            headroom_top: base_panel_y,
            slot_bottom: base_panel_y + (base_shell_h + base_icon) * 0.5,
            item_count: 0,
            rest_width: 0.0,
            mag_width: look.dock_mag_width(),
            mag_energy: 0.0,
            magnify_peak: look.dock.magnify_scale,
        };
    }

    let rest = dock_rest_metrics(width, entries, look);
    let DockRestMetrics {
        pinned,
        visible,
        icon,
        gap,
        pinned_width,
        rest_width,
        ..
    } = rest;
    let pitch = rest.pitch();
    let split_eff = rest.has_separator().then_some(pinned);

    let peak = look.dock.magnify_scale.max(1.0);
    let mag_width = look.dock_mag_width();
    let enabled = look.dock.magnify && peak > 1.001;
    let has_pointer = pointer_x.is_some();
    let row_energy = if enabled && has_pointer {
        [row_energy[0].clamp(0.0, 1.0), row_energy[1].clamp(0.0, 1.0)]
    } else {
        [0.0, 0.0]
    };
    let energy = row_energy[0].max(row_energy[1]);
    let pointer_screen = pointer_x.unwrap_or(width * 0.5);

    // Fixed point: each row grows from its own hovered local pointer, the
    // shell recentres symmetrically on the total grown width, and the running
    // row starts after the pinned row's current (grown) width. This matches
    // the Lucid DockRow x-bindings plus the outer centred shell.
    let mut growth_pinned = 0.0_f32;
    let mut growth_running = 0.0_f32;
    if energy > 0.0005 && has_pointer && mag_width > 0.0 {
        for _ in 0..80 {
            let shell_w = rest_width + pad_total + growth_pinned + growth_running;
            let content_left = (width - shell_w) * 0.5 + pad_left;
            let local_pinned = pointer_screen - content_left;
            let running_left = rest.running_row_left(content_left, growth_pinned);
            let local_running = pointer_screen - running_left;
            let next_pinned =
                dock_row_growth(&rest, 0, local_pinned, mag_width, peak, row_energy[0]);
            let next_running =
                dock_row_growth(&rest, 1, local_running, mag_width, peak, row_energy[1]);
            let delta = (next_pinned - growth_pinned)
                .abs()
                .max((next_running - growth_running).abs());
            growth_pinned = next_pinned;
            growth_running = next_running;
            if delta < 1e-5 {
                break;
            }
        }
    }

    let shell_w = rest_width + pad_total + growth_pinned + growth_running;
    let shell_h = icon + look.dp(20.0);
    let panel_y = (height - look.dock_bottom_margin_px() - shell_h).max(0.0);
    let panel_x = (width - shell_w) * 0.5;
    let panel = Rect {
        x: panel_x,
        y: panel_y,
        w: shell_w,
        h: shell_h,
    };
    let shell_radius = look.dock_shell_radius(shell_h);
    let panel_radii = if look.dock.style == "notch" {
        [shell_radius, shell_radius, 0.0, 0.0]
    } else {
        [shell_radius; 4]
    };
    let content_left = panel_x + pad_left;
    let running_left = rest.running_row_left(content_left, growth_pinned);
    let pointer_local_pinned = pointer_x.map(|pointer| pointer - content_left);
    let pointer_local_running = pointer_x.map(|pointer| pointer - running_left);
    let floor = panel_y + (shell_h + icon) * 0.5;
    let max_scale = 1.0 + (peak - 1.0) * energy;
    let max_lift = look.dock_hover_lift(true).max(0.0);
    let headroom_top = (floor - icon * max_scale - max_lift).min(panel_y).max(0.0);

    let mut slots = Vec::with_capacity(visible);
    let mut shift_pinned = 0.0_f32;
    let mut shift_running = 0.0_f32;
    for index in 0..visible {
        let (row, slot_index) = if index < pinned {
            (0usize, index)
        } else {
            (1usize, index - pinned)
        };
        let row_ptr = if row == 0 {
            pointer_local_pinned
        } else {
            pointer_local_running
        };
        let row_energy = row_energy[row];
        let col_energy = if row_energy > 0.001 { row_energy } else { 0.0 };
        let falloff = match row_ptr {
            Some(local) if col_energy > 0.0 && mag_width > 0.0 => {
                let center = slot_index as f32 * pitch + icon * 0.5;
                let distance = (local - center).abs();
                dock_cosine_falloff(distance, mag_width, col_energy)
            }
            _ => 0.0,
        };
        let scale = 1.0 + (peak - 1.0) * falloff;
        let growth = icon * (scale - 1.0);
        let box_w = icon * scale;
        let center_x = if row == 0 {
            content_left + slot_index as f32 * pitch + icon * 0.5 + shift_pinned
        } else {
            running_left + slot_index as f32 * pitch + icon * 0.5 + shift_running
        };
        let icon_rect = Rect {
            x: center_x - box_w * 0.5,
            y: floor - box_w,
            w: box_w,
            h: box_w,
        };
        let hit = Rect {
            x: icon_rect.x - gap * 0.5,
            y: headroom_top,
            w: (icon_rect.w + gap).max(1.0),
            h: (panel.bottom() - headroom_top).max(1.0),
        };
        slots.push(DockSlot {
            index,
            hit,
            icon: icon_rect,
            scale,
        });
        if row == 0 {
            shift_pinned += growth;
        } else {
            shift_running += growth;
        }
    }

    let separator = split_eff.map(|_| {
        let sep_h = js_round_local(icon * 0.62).max(1.0);
        let center_x = content_left
            + pinned_width
            + growth_pinned
            + row_spacing
            + js_round_local(lead * 0.5)
            + 0.5;
        Rect {
            x: center_x - DOCK_SEPARATOR_WIDTH * 0.5,
            y: panel_y + shell_h * 0.5 - sep_h * 0.5,
            w: DOCK_SEPARATOR_WIDTH,
            h: sep_h,
        }
    });

    DockLayout {
        surface,
        panel,
        panel_radii,
        icon_size: icon,
        glyph_size: (icon - 2.0 * inset).max(1.0),
        icon_inset: inset,
        spacing: gap,
        slots,
        separator,
        separator_after: split_eff.map(|index| index - 1),
        headroom_top,
        slot_bottom: floor,
        item_count: visible,
        rest_width,
        mag_width,
        mag_energy: energy,
        magnify_peak: peak,
    }
}

#[inline]
pub fn js_round_local(value: f32) -> f32 {
    (value + 0.5).floor()
}

/// Returns the dock item under `(x, y)` choosing the structurally nearest
/// visual icon if magnified hit zones overlap.
pub fn dock_hit(layout: &DockLayout, x: f32, y: f32) -> Option<DockHit> {
    let mut best: Option<(f32, usize)> = None;
    for slot in &layout.slots {
        if !slot.hit.contains(x, y) {
            continue;
        }
        let dx = x - slot.icon.cx();
        let dy = y - slot.icon.cy();
        let distance = dx * dx + dy * dy;
        if best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, slot.index));
        }
    }
    best.map(|(_, index)| DockHit::Item(index))
}

pub fn intersect_rect(a: Rect, b: Rect) -> Option<Rect> {
    if a.x >= b.x && a.y >= b.y && a.right() <= b.right() && a.bottom() <= b.bottom() {
        return (a.w > 0.0 && a.h > 0.0).then_some(a);
    }
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    (x1 > x0 && y1 > y0).then_some(Rect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

/// Input-region rectangles: the visible expanded shell plus magnified-icon
/// headroom above occupied slots. Nothing outside the floating dock is
/// interactive; rectangles are clipped to the surface.
pub fn dock_input_rects(layout: &DockLayout) -> Vec<Rect> {
    if layout.slots.is_empty() {
        return Vec::new();
    }
    let mut rects = Vec::with_capacity(1 + layout.slots.len());
    if let Some(panel) = intersect_rect(layout.panel, layout.surface) {
        rects.push(panel);
    }
    let top = layout.headroom_top;
    if top < layout.panel.y - 0.001 {
        for slot in &layout.slots {
            let extra = layout.spacing.max(0.0);
            let want_w = (slot.icon.w * 1.15).max(slot.icon.w + extra);
            let x0 = (slot.icon.cx() - want_w * 0.5)
                .max(layout.panel.x)
                .max(layout.surface.x);
            let x1 = (slot.icon.cx() + want_w * 0.5)
                .min(layout.panel.right())
                .min(layout.surface.right());
            let y0 = top.max(layout.surface.y);
            let y1 = layout.panel.y.min(layout.surface.bottom());
            if x1 > x0 && y1 > y0 {
                rects.push(Rect {
                    x: x0,
                    y: y0,
                    w: x1 - x0,
                    h: y1 - y0,
                });
            }
        }
    }
    rects
}

/// The monogram letter used when no icon asset can be resolved.
pub fn dock_monogram(name: &str) -> String {
    name.chars()
        .find(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_uppercase().to_string())
        .unwrap_or_else(|| "•".to_owned())
}

/// Animated per-icon values consumed by the dock painter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockItemAnim {
    pub layer: f32,
    pub hover: f32,
    pub press: f32,
    /// Launch bounce vertical offset in logical pixels.
    pub bounce: f32,
    /// Running indicator presence in `0..=1` (fade + scale).
    pub indicator_running: f32,
    /// Focused indicator morph in `0..=1` (with slight spatial overshoot).
    pub indicator_focused: f32,
    /// Genie landing squash scale around the icon's bottom-center
    /// (`1.0` at rest, dipping toward `0.82` when a flight lands).
    pub genie_pulse: f32,
}

impl Default for DockItemAnim {
    fn default() -> Self {
        Self {
            layer: 0.0,
            hover: 0.,
            press: 0.,
            bounce: 0.0,
            indicator_running: 0.0,
            indicator_focused: 0.0,
            genie_pulse: 1.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DockAnim {
    pub items: Vec<DockItemAnim>,
    /// Magnification lobe energy in `0..=1` (140 ms OutCubic tween).
    pub energy: f32,
}

impl DockAnim {
    pub fn snap(model: &DockModel) -> Self {
        Self::snap_with_look(model, &LookConfig::default())
    }

    pub fn snap_with_look(model: &DockModel, look: &LookConfig) -> Self {
        let energy = if look.dock.magnify
            && look.dock.magnify_scale > 1.001
            && model.pointer_x.is_some()
            && model.hover.is_some()
        {
            1.0
        } else {
            0.0
        };
        let items = model
            .entries
            .iter()
            .enumerate()
            .map(|(index, _)| Self::static_item(model, index))
            .collect();
        Self { items, energy }
    }

    pub fn item_at(&self, model: &DockModel, index: usize) -> DockItemAnim {
        self.items
            .get(index)
            .copied()
            .unwrap_or_else(|| Self::static_item(model, index))
    }

    pub fn static_item(model: &DockModel, index: usize) -> DockItemAnim {
        let hovered = model.hover == Some(index);
        let pressed = hovered && model.pressed == Some(index);
        let entry = model.entries.get(index);
        let running = entry.is_some_and(|e| e.running);
        let focused = running && entry.is_some_and(|e| e.focused);
        DockItemAnim {
            layer: if pressed { STATE_PRESSED } else { 0. },
            hover: if hovered { 1. } else { 0. },
            press: if pressed { 1. } else { 0. },
            bounce: 0.,
            indicator_running: if running { 1. } else { 0. },
            indicator_focused: if focused { 1. } else { 0. },
            genie_pulse: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EnergyCurve {
    pub value: f32,
    pub from: f32,
    pub to: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub active: bool,
}

impl Default for EnergyCurve {
    fn default() -> Self {
        Self {
            value: 0.0,
            from: 0.0,
            to: 0.0,
            elapsed: 0.0,
            duration: DOCK_MAGNIFY_ENERGY_SECS,
            active: false,
        }
    }
}

impl EnergyCurve {
    pub fn set_duration(&mut self, duration: f32) {
        self.duration = duration.max(0.0);
    }

    pub fn retarget(&mut self, to: f32) {
        if (to - self.to).abs() <= 1e-6 && (self.active || (self.value - to).abs() <= 1e-6) {
            return;
        }
        if (to - self.value).abs() <= 1e-6 {
            self.value = to;
            self.from = to;
            self.to = to;
            self.elapsed = self.duration;
            self.active = false;
            return;
        }
        self.from = self.value;
        self.to = to;
        self.elapsed = 0.0;
        self.active = true;
    }

    pub fn step(&mut self, dt: f32) {
        if !self.active {
            return;
        }
        self.elapsed = (self.elapsed + dt.max(0.0)).min(self.duration);
        let t = if self.duration > 0.0 {
            (self.elapsed / self.duration).clamp(0.0, 1.0)
        } else {
            1.0
        };
        // Smoothstep avoids the 3x initial slope of OutCubic so hovering the
        // dock ramps magnification smoothly instead of jumping on entry.
        let eased = t * t * (3.0 - 2.0 * t);
        self.value = self.from + (self.to - self.from) * eased;
        if t >= 1.0 {
            self.value = self.to;
            self.active = false;
        }
    }

    pub fn snap(&mut self) {
        self.value = self.to;
        self.from = self.to;
        self.elapsed = self.duration;
        self.active = false;
    }

    pub fn is_animating(&self) -> bool {
        self.active
    }
}

/// Lucid's genie-pulse timeline (`DockItem.qml` `geniePulseAnim`): an
/// 80 ms OutQuad squash to `0.82`, then a 340 ms OutBack settle (overshoot
/// 3.2) back to `1.0`.
pub const GENIE_PULSE_SQUASH_MS: f32 = 80.0;
pub const GENIE_PULSE_SETTLE_MS: f32 = 340.0;
pub const GENIE_PULSE_SQUASH_SCALE: f32 = 0.82;

/// The genie-pulse scale at `elapsed_ms` into the landing pulse.
pub fn genie_pulse_scale_at(elapsed_ms: f32) -> f32 {
    if !elapsed_ms.is_finite() || elapsed_ms <= 0.0 {
        return 1.0;
    }
    if elapsed_ms < GENIE_PULSE_SQUASH_MS {
        let t = elapsed_ms / GENIE_PULSE_SQUASH_MS;
        let eased = 1.0 - (1.0 - t) * (1.0 - t);
        1.0 + (GENIE_PULSE_SQUASH_SCALE - 1.0) * eased
    } else if elapsed_ms < GENIE_PULSE_SQUASH_MS + GENIE_PULSE_SETTLE_MS {
        let t = (elapsed_ms - GENIE_PULSE_SQUASH_MS) / GENIE_PULSE_SETTLE_MS;
        let c1 = 3.2;
        let c3 = c1 + 1.0;
        let u = t - 1.0;
        let back = 1.0 + c3 * u * u * u + c1 * u * u;
        GENIE_PULSE_SQUASH_SCALE + (1.0 - GENIE_PULSE_SQUASH_SCALE) * back
    } else {
        1.0
    }
}

#[derive(Clone, Debug)]
pub struct DockItemSprings {
    pub key: String,
    pub state: DockItemAnim,
    pub layer: EnergyCurve,
    pub hover: EnergyCurve,
    pub press: EnergyCurve,
    pub bounce: Spring,
    pub indicator_running: EnergyCurve,
    pub indicator_focused: Spring,
    /// Current genie-pulse scale (`1.0` at rest).
    pub genie_pulse: f32,
    /// Milliseconds into the current genie pulse; negative when idle.
    pub genie_pulse_elapsed_ms: f32,
}

impl DockItemSprings {
    pub fn new(key: String) -> Self {
        let mut bounce = spatial(0.0, MotionRole::FastSpatial);
        bounce.snap();
        let mut indicator_focused = spatial(0.0, MotionRole::DefaultSpatial);
        indicator_focused.snap();
        Self {
            key,
            state: DockItemAnim::default(),
            layer: EnergyCurve::default(),
            hover: EnergyCurve::default(),
            press: EnergyCurve::default(),
            bounce,
            indicator_running: EnergyCurve::default(),
            indicator_focused,
            genie_pulse: 1.0,
            genie_pulse_elapsed_ms: -1.0,
        }
    }

    pub fn is_animating(&self) -> bool {
        self.layer.is_animating()
            || self.hover.is_animating()
            || self.press.is_animating()
            || !self.bounce.is_settled()
            || self.indicator_running.is_animating()
            || !self.indicator_focused.is_settled()
            || self.genie_pulse_elapsed_ms >= 0.0
    }

    pub fn step(&mut self, dt: f32) {
        self.layer.step(dt);
        self.hover.step(dt);
        self.press.step(dt);
        self.bounce.step(dt);
        self.indicator_running.step(dt);
        self.indicator_focused.step(dt);
        if self.genie_pulse_elapsed_ms >= 0.0 {
            self.genie_pulse_elapsed_ms += dt.max(0.0) * 1000.0;
            self.genie_pulse = genie_pulse_scale_at(self.genie_pulse_elapsed_ms);
            if self.genie_pulse_elapsed_ms >= GENIE_PULSE_SQUASH_MS + GENIE_PULSE_SETTLE_MS {
                self.genie_pulse = 1.0;
                self.genie_pulse_elapsed_ms = -1.0;
            }
        }
    }

    pub fn snap(&mut self) {
        self.layer.snap();
        self.hover.snap();
        self.press.snap();
        self.bounce.snap();
        self.indicator_running.snap();
        self.indicator_focused.snap();
        self.genie_pulse = 1.0;
        self.genie_pulse_elapsed_ms = -1.0;
    }
}

/// Persistent magnification energy, state-layer and launch-bounce springs.
#[derive(Clone, Debug)]
pub struct DockMotion {
    pub items: Vec<DockItemSprings>,
    /// Independent 140 ms OutCubic energy terms for the pinned and running
    /// DockRows, matching Lucid's two HoverHandler-driven rows.
    pub energy: [EnergyCurve; 2],
    pub pointer_x: Option<f32>,
    pub magnify_enabled: bool,
    pub peak: f32,
    pub initialized: bool,
}

impl Default for DockMotion {
    fn default() -> Self {
        Self::new()
    }
}

impl DockMotion {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            energy: [EnergyCurve::default(), EnergyCurve::default()],
            pointer_x: None,
            magnify_enabled: true,
            peak: 2.0,
            initialized: false,
        }
    }

    #[allow(dead_code)]
    pub fn sync(&mut self, model: &DockModel) {
        let look = LookConfig::default();
        self.sync_with_look(model, &look);
    }

    pub fn sync_with_look(&mut self, model: &DockModel, look: &LookConfig) {
        let mut previous = std::mem::take(&mut self.items);
        let mut next = Vec::with_capacity(model.entries.len());
        let first_sync = !self.initialized;
        for (index, entry) in model.entries.iter().enumerate() {
            let state = DockAnim::static_item(model, index);
            let mut is_new = false;
            let mut springs = match previous.iter().position(|item| item.key == entry.key) {
                Some(position) => previous.swap_remove(position),
                None => {
                    is_new = true;
                    DockItemSprings::new(entry.key.clone())
                }
            };
            springs.state = state;
            springs.layer.set_duration(look.ms(150.) / 1000.);
            springs.layer.retarget(state.layer);
            for (curve, target) in [
                (&mut springs.hover, state.hover),
                (&mut springs.press, state.press),
            ] {
                curve.set_duration(look.ms(180.) / 1000.);
                curve.retarget(target);
            }
            springs
                .indicator_running
                .set_duration(look.ms(200.) / 1000.);
            springs.indicator_running.retarget(state.indicator_running);
            springs.indicator_focused.retarget(state.indicator_focused);
            // Snap initial indicators on startup so already-running apps do
            // not all pop in simultaneously when the shell launches.
            if first_sync {
                springs.indicator_running.snap();
                springs.indicator_focused.snap();
                springs.layer.snap();
            } else if is_new && entry.running {
                // Newly launched running-only app starts dot width at focused/unfocused target.
                springs.indicator_focused.snap();
            }
            next.push(springs);
        }
        self.initialized = true;
        self.items = next;
        self.pointer_x = model.pointer_x.or(self.pointer_x);
        self.magnify_enabled = look.dock.magnify && look.dock.magnify_scale > 1.001;
        self.peak = look.dock.magnify_scale;
        let duration = look.ms(DOCK_MAGNIFY_ENERGY_SECS * 1000.0) / 1000.0;
        for curve in &mut self.energy {
            curve.set_duration(duration);
        }
        let pinned_count = model
            .entries
            .iter()
            .take_while(|entry| entry.pinned)
            .count();
        let hover_row = model.hover.and_then(|index| {
            (index < model.entries.len()).then_some(if index < pinned_count { 0 } else { 1 })
        });
        let active = self.magnify_enabled && self.peak > 1.001 && model.pointer_x.is_some();
        self.energy[0].retarget(if active && hover_row == Some(0) {
            1.0
        } else {
            0.0
        });
        self.energy[1].retarget(if active && hover_row == Some(1) {
            1.0
        } else {
            0.0
        });
    }

    /// Current magnification energy in `0..=1` (maximum of both dock rows).
    #[allow(dead_code)]
    pub fn energy(&self) -> f32 {
        self.energy[0].value.max(self.energy[1].value)
    }

    /// Independent pinned/running magnification row energies in `0..=1`.
    pub fn row_energies(&self) -> [f32; 2] {
        [self.energy[0].value, self.energy[1].value]
    }

    /// Latest pointer x handed to sync (kept for anchored fade-out).
    #[allow(dead_code)]
    pub fn pointer_x(&self) -> Option<f32> {
        self.pointer_x
    }

    /// Starts the genie landing pulse (squash-and-settle) for `key`.
    pub fn pulse(&mut self, key: &str) -> bool {
        let Some(item) = self.items.iter_mut().find(|item| item.key == key) else {
            return false;
        };
        item.genie_pulse_elapsed_ms = 0.0;
        item.genie_pulse = 1.0;
        true
    }

    /// Starts a one-shot launch bounce for the item with `key`.
    pub fn bounce(&mut self, key: &str) -> bool {
        let Some(item) = self.items.iter_mut().find(|item| item.key == key) else {
            return false;
        };
        // Impulse from the current offset (no teleport to rest on a
        // retrigger): the spring keeps its value and gains the upward
        // launch velocity, then settles cleanly back to 0 once the window
        // opens — syncs preserve this spring by key across snapshots.
        if item.bounce.value > 0.0 {
            item.bounce.value = 0.0;
        }
        item.bounce.velocity = DOCK_LAUNCH_BOUNCE_VELOCITY;
        item.bounce.retarget(0.0);
        true
    }

    pub fn is_animating(&self) -> bool {
        self.energy.iter().any(EnergyCurve::is_animating)
            || self.items.iter().any(DockItemSprings::is_animating)
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        let was_animating = self.is_animating();
        if was_animating {
            for curve in &mut self.energy {
                curve.step(dt);
            }
            for item in &mut self.items {
                item.step(dt);
            }
        }
        was_animating || self.is_animating()
    }

    pub fn snap(&mut self) {
        for curve in &mut self.energy {
            curve.snap();
        }
        for item in &mut self.items {
            item.snap();
        }
    }

    pub fn snapshot(&self) -> DockAnim {
        DockAnim {
            items: self
                .items
                .iter()
                .map(|item| DockItemAnim {
                    layer: item.layer.value,
                    hover: item.hover.value,
                    press: item.press.value,
                    bounce: item.bounce.value,
                    indicator_running: item.indicator_running.value,
                    indicator_focused: item.indicator_focused.value,
                    genie_pulse: item.genie_pulse,
                })
                .collect(),
            energy: self.energy[0].value.max(self.energy[1].value),
        }
    }
}

#[allow(dead_code)]
pub fn dock_scene(model: &DockModel) -> Scene {
    dock_scene_with_palette(model, &ThemePalette::default())
}

pub fn dock_scene_with_palette(model: &DockModel, palette: &ThemePalette) -> Scene {
    dock_scene_animated_with_look(
        model,
        palette,
        &DockAnim::snap(model),
        &LookConfig::default(),
    )
}

#[allow(dead_code)]
pub fn dock_scene_with_palette_and_look(
    model: &DockModel,
    palette: &ThemePalette,
    look: &LookConfig,
) -> Scene {
    dock_scene_animated_with_look(model, palette, &DockAnim::snap_with_look(model, look), look)
}

#[allow(dead_code)]
pub fn dock_scene_animated(model: &DockModel, palette: &ThemePalette, anim: &DockAnim) -> Scene {
    dock_scene_animated_with_look(model, palette, anim, &LookConfig::default())
}

pub fn dock_legacy_row_energies(model: &DockModel, look: &LookConfig, energy: f32) -> [f32; 2] {
    if !look.dock.magnify || look.dock.magnify_scale <= 1.001 || energy <= 0.0 {
        return [0.0, 0.0];
    }
    let width = model.width.max(1.0);
    let rest = dock_rest_metrics(width, &model.entries, look);
    let active = dock_row_for_pointer(&rest, width, model.pointer_x);
    let energy = energy.clamp(0.0, 1.0);
    [
        if active == Some(0) { energy } else { 0.0 },
        if active == Some(1) { energy } else { 0.0 },
    ]
}

pub fn dock_scene_animated_with_look(
    model: &DockModel,
    palette: &ThemePalette,
    anim: &DockAnim,
    look: &LookConfig,
) -> Scene {
    let rows = dock_legacy_row_energies(model, look, anim.energy);
    dock_scene_animated_rows_with_look(model, palette, anim, rows, look)
}

/// Paints the dock with independent pinned/running row magnification energy.
pub fn dock_scene_animated_rows_with_look(
    model: &DockModel,
    palette: &ThemePalette,
    anim: &DockAnim,
    row_energy: [f32; 2],
    look: &LookConfig,
) -> Scene {
    dock_scene_animated_rows_dragging_with_look(model, palette, anim, row_energy, look, None)
}

/// Paints the dock while omitting the slot at `dragging` (the caller draws
/// the lifted copy directly under the pointer so no monogram fallback shows).
pub fn dock_scene_animated_rows_dragging_with_look(
    model: &DockModel,
    palette: &ThemePalette,
    anim: &DockAnim,
    row_energy: [f32; 2],
    look: &LookConfig,
    dragging: Option<usize>,
) -> Scene {
    let palette = Palette::from_theme_with_glass(palette, look.glass_alpha.max(0.84));
    dock_scene_in_with_drag(model, &palette, anim, look, row_energy, dragging)
}

/// Dock icon tint colour. Dark themes take the primary verbatim.
/// Light docks normalize the primary's luminance into a mid-tone
/// band: the mono tint shader multiplies the tint by each icon's
/// own luminance, so a mid-dark primary (typical in light themes)
/// compounds into near-black silhouettes, while a pastel primary
/// would wash out against the pale dock. Mid-tone keeps the hue,
/// stays legible after the luminance multiply, and never crushes
/// to black.
pub fn dock_icon_tint_color_for_theme(theme: &ThemePalette, look: &LookConfig) -> Rgba {
    let palette = Palette::from_theme_with_glass(theme, look.glass_alpha.max(0.84));
    dock_icon_tint_color(&palette, look.dock.icon_tint_amount)
}

pub fn dock_icon_tint_color(palette: &Palette, _amount: f32) -> Rgba {
    let luma = |c: &[f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let bg_luma = luma(&palette.container);
    if bg_luma <= 0.55 {
        return palette.primary;
    }
    let primary_luma = luma(&palette.primary);
    let target = primary_luma.clamp(0.48, 0.62);
    let mut tint = palette.primary;
    if primary_luma < target {
        let f = ((target - primary_luma) / (1.0 - primary_luma).max(1e-4)).clamp(0.0, 1.0);
        for channel in tint.iter_mut().take(3) {
            *channel += (1.0 - *channel) * f;
        }
    } else if primary_luma > target {
        let on_luma = luma(&palette.on_surface);
        let f = ((primary_luma - target) / (primary_luma - on_luma).max(1e-4)).clamp(0.0, 1.0);
        for (index, channel) in tint.iter_mut().take(3).enumerate() {
            *channel = *channel * (1.0 - f) + palette.on_surface[index] * f;
        }
    }
    tint
}

pub fn resolve_palette_color(
    palette: &Palette,
    mode: &str,
    custom_hex: &str,
    default: Rgba,
) -> Rgba {
    match mode {
        "white" => [1.0, 1.0, 1.0, 1.0],
        "primary" | "auto" => palette.primary,
        "secondary" => palette.secondary,
        "on_surface" => palette.on_surface,
        "on_surface_variant" => palette.on_surface_variant,
        "outline" => palette.outline,
        "outline_variant" => palette.outline_variant,
        "secondary_container" => palette.secondary_container,
        "error" => palette.error,
        "custom" => parse_hex_rgb(custom_hex)
            .map(|[r, g, b]| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0])
            .unwrap_or(default),
        _ => default,
    }
}

pub fn dock_outline_color(palette: &Palette, look: &LookConfig) -> Rgba {
    let base = resolve_palette_color(
        palette,
        &look.bar.outline_mode,
        &look.bar.outline_color,
        palette.primary,
    );
    with_alpha(base, look.bar.outline_opacity)
}

pub fn dock_indicator_color(palette: &Palette, look: &LookConfig) -> Rgba {
    resolve_palette_color(
        palette,
        &look.dock.indicator_mode,
        &look.dock.indicator_color,
        [1.0, 1.0, 1.0, 1.0],
    )
}

fn dock_flare_outline(right: bool) -> Arc<ShapeGeometry> {
    static LEFT: OnceLock<Arc<ShapeGeometry>> = OnceLock::new();
    static RIGHT: OnceLock<Arc<ShapeGeometry>> = OnceLock::new();
    let build = || {
        let k = 0.552_284_8_f32;
        let cubics = if right {
            // Right bottom flare: concave arc from (1,1) on bottom edge to (0,0) on dock side.
            vec![
                Cubic::from_points([1.0, 1.0], [1.0 - k, 1.0], [0.0, k], [0.0, 0.0]),
                Cubic::straight_line(0.0, 0.0, 0.0, 1.0),
                Cubic::straight_line(0.0, 1.0, 1.0, 1.0),
            ]
        } else {
            // Left bottom flare: concave arc from (0,1) on bottom edge to (1,0) on dock side.
            vec![
                Cubic::from_points([0.0, 1.0], [k, 1.0], [1.0, k], [1.0, 0.0]),
                Cubic::straight_line(1.0, 0.0, 1.0, 1.0),
                Cubic::straight_line(1.0, 1.0, 0.0, 1.0),
            ]
        };
        Arc::new(ShapeGeometry::new(cubics, [0.5, 0.5]))
    };
    if right {
        Arc::clone(RIGHT.get_or_init(build))
    } else {
        Arc::clone(LEFT.get_or_init(build))
    }
}

/// Computes the two concave bottom-edge flare rects for a notch dock, if active.
pub fn dock_notch_flares(layout: &DockLayout, look: &LookConfig) -> Option<(Rect, Rect)> {
    if look.dock.style != "notch" || look.dock_bottom_margin_px() > 1.0 || layout.panel.w <= 0.0 {
        return None;
    }
    let flare = look.dp(look.dock.notch_flare).max(0.0);
    if flare <= 0.5 {
        return None;
    }
    let top_r = layout.panel_radii[0].max(0.0);
    let depth = flare.min((layout.panel.h - top_r).max(0.0));
    if depth <= 0.5 {
        return None;
    }
    let left_w = flare.min(layout.panel.x.max(0.0));
    let right_w = flare.min((layout.surface.w - layout.panel.right()).max(0.0));
    let y = layout.panel.bottom() - depth;
    Some((
        Rect {
            x: layout.panel.x - left_w,
            y,
            w: left_w,
            h: depth,
        },
        Rect {
            x: layout.panel.right(),
            y,
            w: right_w,
            h: depth,
        },
    ))
}

fn paint_dock_notch_flares(
    scene: &mut Scene,
    layout: &DockLayout,
    look: &LookConfig,
    palette: &Palette,
) {
    let Some((left, right)) = dock_notch_flares(layout, look) else {
        return;
    };
    if left.w > 0.5 && left.h > 0.5 {
        scene.shape_outline(
            left.x,
            left.y,
            left.w,
            left.h,
            dock_flare_outline(false),
            palette.container,
        );
    }
    if right.w > 0.5 && right.h > 0.5 {
        scene.shape_outline(
            right.x,
            right.y,
            right.w,
            right.h,
            dock_flare_outline(true),
            palette.container,
        );
    }
}

/// Closed perimeter outline for a flush notch dock including its concave
/// bottom-edge flares, normalized into `(panel.x - left_w, panel.y, panel.w + left_w + right_w, panel.h)`.
pub fn dock_notch_outline_geometry(
    w: f32,
    h: f32,
    top_r: f32,
    left_w: f32,
    right_w: f32,
    depth: f32,
    lw: f32,
) -> ShapeGeometry {
    let bw = (left_w + w + right_w).max(1.0);
    let bh = h.max(1.0);
    let half = (lw * 0.5).clamp(0.0, bh * 0.25);
    let k = 0.552_284_8_f32;
    let tr = top_r.clamp(0.0, (bh - depth).max(0.0).min(w * 0.5));
    let norm = |p: [f32; 2]| [p[0] / bw, p[1] / bh];
    let line = |a: [f32; 2], b: [f32; 2]| {
        let a = norm(a);
        let b = norm(b);
        Cubic::straight_line(a[0], a[1], b[0], b[1])
    };
    let lx = left_w + half;
    let rx = left_w + w - half;
    let top_y = half;
    let bot_y = bh - half;
    let flare_top = (bh - depth).max(tr);
    let mut cubics = Vec::with_capacity(10);

    // Top edge left -> right.
    let top_l = [left_w + tr, top_y];
    let top_r_pt = [left_w + w - tr, top_y];
    cubics.push(line(top_l, top_r_pt));
    if tr > 0.5 {
        let p1 = [rx, top_y + tr];
        let sx = p1[0] - top_r_pt[0];
        let sy = p1[1] - top_r_pt[1];
        cubics.push(Cubic::from_points(
            norm(top_r_pt),
            norm([top_r_pt[0] + k * sx, top_r_pt[1]]),
            norm([p1[0], p1[1] - k * sy]),
            norm(p1),
        ));
    }
    // Right wall + right concave flare.
    cubics.push(line([rx, top_y + tr], [rx, flare_top]));
    if right_w > 0.5 && depth > 0.5 {
        let p0 = [rx, flare_top];
        let p1 = [bw - half, bot_y];
        let sx = p1[0] - p0[0];
        let sy = p1[1] - p0[1];
        cubics.push(Cubic::from_points(
            norm(p0),
            norm([p0[0], p0[1] + k * sy]),
            norm([p1[0] - k * sx, p1[1]]),
            norm(p1),
        ));
        cubics.push(line(p1, [half, bot_y]));
    } else {
        cubics.push(line([rx, flare_top], [rx, bot_y]));
        cubics.push(line([rx, bot_y], [lx, bot_y]));
    }
    // Left concave flare + left wall.
    if left_w > 0.5 && depth > 0.5 {
        let p0 = [half, bot_y];
        let p1 = [lx, flare_top];
        let sx = p1[0] - p0[0];
        let sy = p0[1] - p1[1];
        cubics.push(Cubic::from_points(
            norm(p0),
            norm([p0[0] + k * sx, p0[1]]),
            norm([p1[0], p1[1] + k * sy]),
            norm(p1),
        ));
        cubics.push(line(p1, [lx, top_y + tr]));
    } else {
        cubics.push(line([lx, bot_y], [lx, top_y + tr]));
    }
    if tr > 0.5 {
        let p0 = [lx, top_y + tr];
        let sx = top_l[0] - p0[0];
        let sy = p0[1] - top_l[1];
        cubics.push(Cubic::from_points(
            norm(p0),
            norm([p0[0], p0[1] - k * sy]),
            norm([top_l[0] - k * sx, top_l[1]]),
            norm(top_l),
        ));
    }
    ShapeGeometry::new(cubics, [0.5, 0.5])
}

pub fn dock_scene_in(
    model: &DockModel,
    palette: &Palette,
    anim: &DockAnim,
    look: &LookConfig,
    row_energy: [f32; 2],
) -> Scene {
    dock_scene_in_with_drag(model, palette, anim, look, row_energy, None)
}

pub fn dock_scene_in_with_drag(
    model: &DockModel,
    palette: &Palette,
    anim: &DockAnim,
    look: &LookConfig,
    row_energy: [f32; 2],
    dragging: Option<usize>,
) -> Scene {
    let layout = dock_layout_animated_rows(
        model.width,
        model.height,
        &model.entries,
        look,
        model.pointer_x,
        row_energy,
    );
    let mut scene = Scene::new(hex(0x000000, 0.0));
    if layout.slots.is_empty() {
        return scene;
    }

    let panel = layout.panel;
    if look.dock.style == "split" {
        // Split islands: launcher/pins and running apps sit on their own shells.
        let gap = look.dp(look.dock.split_gap).max(look.dp(4.0));
        let pinned: Vec<&DockSlot> = layout
            .slots
            .iter()
            .filter(|slot| {
                model
                    .entries
                    .get(slot.index)
                    .is_some_and(|entry| entry.pinned)
            })
            .collect();
        let running: Vec<&DockSlot> = layout
            .slots
            .iter()
            .filter(|slot| {
                model
                    .entries
                    .get(slot.index)
                    .is_some_and(|entry| !entry.pinned)
            })
            .collect();
        let draw_island = |scene: &mut Scene, slots: &[&DockSlot], extra_right_gap: f32| {
            let Some(first) = slots.first() else {
                return;
            };
            let mut x0 = first.hit.x;
            let mut x1 = first.hit.right();
            for slot in slots.iter().skip(1) {
                x0 = x0.min(slot.hit.x);
                x1 = x1.max(slot.hit.right());
            }
            let pad = look.dp(8.0);
            let x0 = (x0 - pad).max(0.0);
            let x1 = if extra_right_gap > 0.0 {
                (x1 + pad - extra_right_gap).max(x0 + 1.0)
            } else {
                (x1 + pad).min(model.width)
            };
            let w = (x1 - x0).max(1.0);
            let radii = layout.panel_radii;
            scene.round_rect_radii(x0, panel.y, w, panel.h, radii, palette.container);
            let outline_h = if look.dock.style == "notch" && look.dock_bottom_margin_px() <= 0.0 {
                panel.h + look.bar.outline_width
            } else {
                panel.h
            };
            if look.bar.outline_width > 0.0 {
                scene.outlined_round_rect_radii(
                    x0,
                    panel.y,
                    w,
                    outline_h,
                    radii,
                    look.bar.outline_width,
                    [0.0; 4],
                    dock_outline_color(palette, look),
                );
            }
        };
        if !pinned.is_empty() {
            draw_island(
                &mut scene,
                &pinned,
                if running.is_empty() { 0.0 } else { gap * 0.5 },
            );
        }
        if !running.is_empty() {
            if !pinned.is_empty() {
                let gap_half = gap * 0.5;
                // Shift the running island away from the pinned one.
                let Some(first) = running.first() else {
                    return scene;
                };
                let mut x0 = first.hit.x + gap_half;
                let mut x1 = first.hit.right() + gap_half;
                for slot in running.iter().skip(1) {
                    x0 = x0.min(slot.hit.x + gap_half);
                    x1 = x1.max(slot.hit.right() + gap_half);
                }
                let pad = look.dp(8.0);
                let x0 = (x0 - pad).max(0.0);
                let x1 = (x1 + pad).min(model.width);
                let w = (x1 - x0).max(1.0);
                let radii = layout.panel_radii;
                scene.round_rect_radii(x0, panel.y, w, panel.h, radii, palette.container);
                if look.bar.outline_width > 0.0 {
                    let outline_h =
                        if look.dock.style == "notch" && look.dock_bottom_margin_px() <= 0.0 {
                            panel.h + look.bar.outline_width
                        } else {
                            panel.h
                        };
                    scene.outlined_round_rect_radii(
                        x0,
                        panel.y,
                        w,
                        outline_h,
                        radii,
                        look.bar.outline_width,
                        [0.0; 4],
                        dock_outline_color(palette, look),
                    );
                }
            } else {
                draw_island(&mut scene, &running, 0.0);
            }
        }
    } else {
        // Lucid shell fill is Theme.bg (container at the configured glass alpha,
        // so Kit's layer blur shows through instead of an opaque slab).
        let flares = dock_notch_flares(&layout, look);
        paint_dock_notch_flares(&mut scene, &layout, look, palette);
        scene.round_rect_radii(
            panel.x,
            panel.y,
            panel.w,
            panel.h,
            layout.panel_radii,
            palette.container,
        );
        if look.bar.outline_width > 0.0 {
            if let Some((left, right)) = flares {
                let lw = look.bar.outline_width;
                let geom = dock_notch_outline_geometry(
                    panel.w,
                    panel.h,
                    layout.panel_radii[0],
                    left.w,
                    right.w,
                    left.h.max(right.h),
                    lw,
                );
                scene.shape_outline_bordered(
                    panel.x - left.w,
                    panel.y,
                    panel.w + left.w + right.w,
                    panel.h,
                    Arc::new(geom),
                    [0.0; 4],
                    lw,
                    dock_outline_color(palette, look),
                );
            } else {
                let outline_h = if look.dock.style == "notch" && look.dock_bottom_margin_px() <= 0.0
                {
                    panel.h + look.bar.outline_width
                } else {
                    panel.h
                };
                scene.outlined_round_rect_radii(
                    panel.x,
                    panel.y,
                    panel.w,
                    outline_h,
                    layout.panel_radii,
                    look.bar.outline_width,
                    [0.0; 4],
                    dock_outline_color(palette, look),
                );
            }
        }
        if let Some(separator) = layout.separator {
            scene.round_rect(
                separator.x,
                separator.y,
                separator.w,
                separator.h,
                separator.w * 0.5,
                with_alpha(palette.outline_variant, 0.65),
            );
        }
    }

    let icon_size = layout.icon_size.max(1.0);
    let item_radius = look.dock_item_radius();
    let peak = look.dock.magnify_scale.max(0.001);
    let indicator_unit = (icon_size / 46.0) * peak;
    for slot in &layout.slots {
        let Some(entry) = model.entries.get(slot.index) else {
            continue;
        };
        if dragging == Some(slot.index) {
            continue;
        }
        let item_anim = anim.item_at(model, slot.index);
        let hover = item_anim.hover * (1. - item_anim.press);
        let factor = 1. + look.dock_hover_swell(entry.running) * hover - 0.06 * item_anim.press;
        let lift = look.dock_hover_lift(entry.running) * hover
            + look.dock_press_offset() * item_anim.press;
        let size = slot.icon.w * factor * item_anim.genie_pulse.max(0.05);
        let bottom = slot.icon.bottom() - lift + item_anim.bounce;
        let box_rect = Rect {
            x: slot.icon.cx() - size * 0.5,
            y: bottom - size,
            w: size,
            h: size,
        };
        let scale_visual = box_rect.w / icon_size;
        let radius = (item_radius * scale_visual).max(0.0);
        let inset = layout.icon_inset * scale_visual;
        let glyph = Rect {
            x: box_rect.x + inset,
            y: box_rect.y + inset,
            w: (box_rect.w - inset * 2.0).max(1.0),
            h: (box_rect.h - inset * 2.0).max(1.0),
        };

        let layer = item_anim.layer.max(0.0);
        if layer > 0.0005 {
            scene.round_rect(
                box_rect.x,
                box_rect.y,
                box_rect.w,
                box_rect.h,
                radius,
                with_alpha(palette.on_surface, layer),
            );
        }
        if let Some(asset) = &entry.icon {
            scene.image(glyph.x, glyph.y, glyph.w, glyph.h, Arc::clone(asset), 1.0);
            if look.dock.icon_tint_master && look.dock.icon_tint {
                let tint_color = dock_icon_tint_color(palette, look.dock.icon_tint_amount);
                scene.tint_last_image(
                    tint_color,
                    look.dock.icon_tint_amount,
                    look.dock.icon_tint_mono,
                );
            }
        } else {
            let mono_radius =
                ((item_radius - look.dock_icon_inset()).max(0.0) * scale_visual).max(0.0);
            scene.round_rect(
                glyph.x,
                glyph.y,
                glyph.w,
                glyph.h,
                mono_radius,
                palette.container_highest,
            );
            let font_size = (glyph.h * 0.42).max(11.0);
            scene.text_anchored(
                glyph.cx(),
                text_vcenter(glyph.cy(), font_size),
                dock_monogram(&entry.name),
                font_size,
                600,
                palette.primary,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }

        if look.dock.show_indicators && item_anim.indicator_running > 0.01 {
            let to_rest = |value: f32| -> f32 {
                let raw = (value * indicator_unit + 0.5).floor();
                raw / peak * scale_visual
            };
            let presence = item_anim.indicator_running.clamp(0.0, 1.0);
            let focus_t = item_anim.indicator_focused.clamp(0.0, 1.3);
            let extra = look.dp(3.0) * (scale_visual / peak) * hover;
            let indicator_rgba = with_alpha(dock_indicator_color(palette, look), presence);
            let dot_count = entry.window_count.max(1).min(4);
            if dot_count == 1 {
                let base_w = to_rest(6.0) + (to_rest(18.0) - to_rest(6.0)) * focus_t;
                let seg_w = (base_w * (0.4 + 0.6 * presence)).max(0.5);
                let seg_h = (to_rest(3.5).max(1.0) * presence).max(0.5);
                let top = box_rect.bottom()
                    + to_rest(3.0)
                    + extra
                    + (to_rest(3.5).max(1.0) - seg_h) * 0.5;
                scene.round_rect(
                    box_rect.cx() - seg_w * 0.5,
                    top,
                    seg_w,
                    seg_h,
                    seg_h * 0.5,
                    indicator_rgba,
                );
            } else {
                let dot_h = (to_rest(3.2).max(1.0) * presence).max(0.5);
                let dot_w =
                    (to_rest(4.0) + to_rest(1.0) * focus_t.min(1.0)) * (0.4 + 0.6 * presence);
                let gap = to_rest(3.0) * presence;
                let total_w = dot_count as f32 * dot_w + (dot_count - 1) as f32 * gap;
                let start_x = box_rect.cx() - total_w * 0.5;
                let top = box_rect.bottom()
                    + to_rest(3.0)
                    + extra
                    + (to_rest(3.5).max(1.0) - dot_h) * 0.5;
                for i in 0..dot_count {
                    scene.round_rect(
                        start_x + i as f32 * (dot_w + gap),
                        top,
                        dot_w.max(0.5),
                        dot_h,
                        dot_h * 0.5,
                        indicator_rgba,
                    );
                }
            }
        }
    }

    // Hover tooltip matching DockTooltip.qml, painted in the dock surface's
    // headroom above the icon row. Motion (fade/shift/scale, Lucid
    // curves) comes from the libglint TooltipTracker via the model.
    if let Some(tip) = &model.tip {
        if let Some(slot) = layout.slots.iter().find(|slot| slot.index == tip.index) {
            if !tip.label.trim().is_empty() && look.dock.show_tooltips {
                let mut tip_style = glint::widgets::TooltipStyle::lucid(look.dp(1.0), look.fs(1.0));
                tip_style.alpha = tip.alpha;
                tip_style.scale = tip.scale;
                tip_style.y_offset = tip.y_offset;
                let tip_theme = palette.to_tooltip_theme();
                glint::widgets::tooltip(
                    &mut scene,
                    Rect::new(0.0, 0.0, model.width, model.height),
                    glint::widgets::TooltipAnchor::Above {
                        center_x: slot.icon.cx(),
                        bottom_y: slot.icon.y - look.dp(6.0),
                    },
                    &tip.label,
                    tip.detail.as_deref(),
                    &tip_theme,
                    tip_style,
                );
            }
        }
    }
    scene
}

// ---------------------------------------------------------------------------
// Dock audio visualiser strip
// ---------------------------------------------------------------------------
//
// Full-width bars along the bottom edge on their own layer surface, stacked
// directly beneath the dock surface (same Top band, mapped first). KitWM's
// layer glass captures the scene beneath the dock — including this strip —
// and frosts it behind the translucent dock panel, so the panel reflects
// the bars live. Geometry mirrors Lucid's `VisualiserWidget` columns:
// integer bar edges, density slot periods (fine 5 / normal 9 / wide 18 px),
// a minimum bar so a dead band reads as a dot, and peak-folded levels.

/// Idle fade step for the dock visualiser strip: fast attack while sound is
/// moving, slower release into silence (Lucid fades a silent visualiser out
/// instead of leaving minimum bars standing).
pub fn dock_visualiser_fade_step(fade: f32, active: bool, dt: f32) -> f32 {
    let fade = fade.clamp(0.0, 1.0);
    let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    if active {
        (fade + dt * 8.0).min(1.0)
    } else {
        (fade - dt * 2.5).max(0.0)
    }
}

/// Pure bar rectangles for the strip, baseline on the surface bottom edge.
/// `levels` are folded (peak) to the density-derived bar count for `width`.
pub fn dock_visualiser_bars(
    width: f32,
    height: f32,
    levels: &[f32],
    density: bwliss_shell::widgets::Density,
    min_bar_floor: f32,
) -> Vec<Rect> {
    use bwliss_shell::widgets::{fold_visualiser_levels, visualiser_bar_count};
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let count = visualiser_bar_count(width, density);
    if count == 0 {
        return Vec::new();
    }
    let folded = fold_visualiser_levels(levels, count);
    let slot = width / count as f32;
    let gap = (slot * density.gap_ratio()).max(1.0);
    // A dead band while the rest are moving reads as a dot, not a gap.
    let min_bar = min_bar_floor.max((slot - gap).min(height * 0.045)).max(1.0);
    let mut bars = Vec::with_capacity(count);
    for (index, level) in folded.iter().enumerate() {
        let level = if level.is_finite() {
            level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bar_h = min_bar.max(level * height);
        let left = (index as f32 * slot + gap * 0.5).round();
        let right = (((index + 1) as f32 * slot - gap * 0.5).round()).max(left + 1.0);
        let span = (right - left).max(1.0);
        bars.push(Rect {
            x: left,
            y: height - bar_h,
            w: span,
            h: bar_h,
        });
    }
    bars
}

/// Paints the dock visualiser strip into a transparent scene. `fade` is the
/// idle fade (0 = invisible, 1 = full); bar alpha scales by it so a silent
/// strip dissolves instead of popping.
pub fn dock_visualiser_scene(
    width: f32,
    height: f32,
    levels: &[f32],
    fade: f32,
    look: &LookConfig,
    theme: &ThemePalette,
) -> Scene {
    let mut scene = Scene::new(hex(0x000000, 0.0));
    let fade = fade.clamp(0.0, 1.0);
    if fade <= 0.001 || !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return scene;
    }
    let density = bwliss_shell::widgets::Density::parse(&look.dock.visualiser.density)
        .unwrap_or(bwliss_shell::widgets::Density::Fine);
    let bars = dock_visualiser_bars(width, height, levels, density, look.dp(2.0));
    let count = bars.len();
    if count == 0 {
        return scene;
    }
    let from_rgb = |color: [u8; 3]| -> Rgba {
        [
            color[0] as f32 / 255.0,
            color[1] as f32 / 255.0,
            color[2] as f32 / 255.0,
            1.0,
        ]
    };
    let accent = from_rgb(theme.primary);
    let tertiary = from_rgb(theme.tertiary);
    let tint_at = |index: usize| -> Rgba {
        let base = match look.dock.visualiser.tint.as_str() {
            "mono" => with_alpha(hex(0xffffff, 1.0), 0.92),
            "gradient" => {
                let t = index as f32 / (count.saturating_sub(1).max(1)) as f32;
                with_alpha(mix_rgb(accent, tertiary, t), accent[3])
            }
            _ => accent,
        };
        with_alpha(base, base[3] * fade)
    };
    let rounded = look.dock.visualiser.rounded;
    for (index, bar) in bars.iter().enumerate() {
        let radius = if rounded { bar.w.min(bar.h) * 0.5 } else { 0.0 };
        scene.round_rect(bar.x, bar.y, bar.w, bar.h, radius, tint_at(index));
    }
    scene
}

#[cfg(test)]
mod visualiser_tests {
    use super::*;
    use bwliss_shell::widgets::Density;

    #[test]
    fn bars_use_density_counts_and_integer_edges() {
        let wide = dock_visualiser_bars(1920.0, 140.0, &[1.0, 0.0], Density::Wide, 2.0);
        assert_eq!(wide.len(), 107);
        let fine = dock_visualiser_bars(1920.0, 140.0, &[1.0, 0.0], Density::Fine, 2.0);
        assert_eq!(fine.len(), 320);
        for bar in wide.iter().chain(fine.iter()) {
            assert!(bar.x.fract() == 0.0 && bar.w >= 1.0);
            assert!(bar.bottom() <= 140.0 + 1e-4);
        }
        // Silent bands still draw the minimum dot bar at the baseline.
        let silent = dock_visualiser_bars(180.0, 100.0, &[], Density::Wide, 2.0);
        assert!(!silent.is_empty());
        assert!(silent
            .iter()
            .all(|bar| bar.h >= 1.0 && (bar.bottom() - 100.0).abs() < 1e-4));
        // Degenerate geometry draws nothing.
        assert!(dock_visualiser_bars(0.0, 100.0, &[1.0], Density::Fine, 2.0).is_empty());
        assert!(dock_visualiser_bars(100.0, -1.0, &[1.0], Density::Fine, 2.0).is_empty());
    }

    #[test]
    fn fade_attacks_fast_and_releases_slow() {
        assert!(dock_visualiser_fade_step(0.0, true, 0.05) > 0.3);
        assert_eq!(dock_visualiser_fade_step(0.9, true, 1.0), 1.0);
        let released = dock_visualiser_fade_step(1.0, false, 0.05);
        assert!(released < 1.0 && released > 0.8, "slow release: {released}");
        assert_eq!(dock_visualiser_fade_step(0.1, false, 1.0), 0.0);
        assert_eq!(dock_visualiser_fade_step(0.5, true, f32::NAN), 0.5);
    }

    #[test]
    fn scene_honours_fade_and_tint() {
        let mut look = LookConfig::default();
        let theme = ThemePalette::default();
        let levels = [1.0f32, 0.5, 0.0];
        // Fully faded: transparent scene, no bars leak through.
        let faded = dock_visualiser_scene(180.0, 100.0, &levels, 0.0, &look, &theme);
        assert!(faded.rects.is_empty() && faded.shapes.is_empty());
        let shown = dock_visualiser_scene(180.0, 100.0, &levels, 1.0, &look, &theme);
        assert!(!shown.rects.is_empty() || !shown.shapes.is_empty());
        // Mono tint is white at Lucid's 0.92 alpha, scaled by fade.
        look.dock.visualiser.tint = "mono".to_owned();
        let mono = dock_visualiser_scene(180.0, 100.0, &levels, 0.5, &look, &theme);
        assert!(!mono.rects.is_empty() || !mono.shapes.is_empty());
    }
}

#[cfg(test)]
mod genie_pulse_tests {
    use super::*;

    #[test]
    fn pulse_scale_follows_lucid_squash_and_settle() {
        assert_eq!(genie_pulse_scale_at(0.0), 1.0);
        assert_eq!(genie_pulse_scale_at(-5.0), 1.0);
        assert_eq!(genie_pulse_scale_at(f32::NAN), 1.0);
        // OutQuad halfway into the squash, then the 0.82 floor at 80 ms.
        let mid = genie_pulse_scale_at(40.0);
        assert!((mid - 0.865).abs() < 1e-4, "mid squash {mid}");
        assert!(
            (genie_pulse_scale_at(80.0) - GENIE_PULSE_SQUASH_SCALE).abs() < 1e-6,
            "squash floor {}",
            genie_pulse_scale_at(80.0)
        );
        // Settle overshoots slightly past 1.0, then rests exactly at 1.0.
        let mut peak = 0.0_f32;
        let mut elapsed = 80.0;
        while elapsed <= 420.0 {
            peak = peak.max(genie_pulse_scale_at(elapsed));
            elapsed += 10.0;
        }
        assert!(peak > 1.0 && peak < 1.05, "settle peak {peak}");
        assert_eq!(genie_pulse_scale_at(420.0), 1.0);
        assert_eq!(genie_pulse_scale_at(10_000.0), 1.0);
    }

    #[test]
    fn motion_pulse_animates_only_the_target_item() {
        let mut model = DockModel {
            width: 800.0,
            height: 112.0,
            entries: vec![
                DockEntry {
                    key: "app-0".into(),
                    name: "App".into(),
                    pinned: true,
                    running: true,
                    focused: false,
                    window_count: 1,
                    icon: None,
                },
                DockEntry {
                    key: "app-1".into(),
                    name: "Other".into(),
                    pinned: true,
                    running: true,
                    focused: false,
                    window_count: 1,
                    icon: None,
                },
            ],
            hover: None,
            pressed: None,
            tip: None,
            pointer_x: None,
        };
        let mut motion = DockMotion::new();
        motion.sync_with_look(&model, &LookConfig::default());
        assert!(!motion.pulse("missing"));
        assert!(motion.pulse("app-1"));
        assert!(motion.is_animating());
        motion.advance(0.08);
        let snap = motion.snapshot();
        assert!(
            (snap.items[1].genie_pulse - GENIE_PULSE_SQUASH_SCALE).abs() < 1e-4,
            "pulsed item should be squashed, got {}",
            snap.items[1].genie_pulse
        );
        assert_eq!(snap.items[0].genie_pulse, 1.0);
        model.entries.clear();
        motion.advance(1.0);
        assert_eq!(motion.snapshot().items[1].genie_pulse, 1.0);
        assert!(!motion.is_animating());
    }
}
