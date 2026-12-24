// SPDX-License-Identifier: LicenseRef-Unknown
//! Desktop icon painting on the widget (Bottom) surface, plus the
//! permanent-delete confirmation dialog on the popup surface.
//! Follows Lucid's `DesktopIcon.qml`: a tonal well that lights under
//! the pointer or fills when selected, a subject glyph in a rounded
//! card, and a two-line label whose ink/halo flip with the wallpaper
//! lightness under it (`desktop_icons::label_style`). The selected
//! label sits on an accent pill instead of the halo.

#![allow(dead_code)]

use super::{IconLeaving, WidgetAdapter};
use bwliss_shell::desktop_icons::{label_style, luma_at, tile_metrics};
use bwliss_shell::look::LookConfig;
use bwliss_shell::render::{icon_vcenter, text_vcenter, FontFamily, Scene, TextAnchor};
use bwliss_shell::theme::ThemePalette;
use bwliss_shell::widget_paint::text_width;
use bwliss_shell::widgets::WidgetBoard;

fn rgba(rgb: [u8; 3], alpha: f32) -> [f32; 4] {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha,
    ]
}

fn dp(scale: f32, px: f32) -> f32 {
    (px * scale).round()
}

/// Greedy word wrap to at most two lines of `max_w`; a remainder that
/// still overflows is elided in the middle (both ends kept — Lucid's
/// `ElideMiddle` for names).
fn wrap_label(label: &str, size: f32, weight: u16, max_w: f32) -> Vec<String> {
    if text_width(label, size, weight) <= max_w {
        return vec![label.to_owned()];
    }
    let split = label
        .char_indices()
        .filter(|(_, ch)| ch.is_whitespace())
        .map(|(index, _)| index)
        .take_while(|index| text_width(&label[..*index], size, weight) <= max_w)
        .last();
    match split {
        Some(index) if index > 0 => vec![
            label[..index].to_owned(),
            elide_middle(label[index..].trim(), size, weight, max_w),
        ],
        _ => vec![elide_middle(label, size, weight, max_w)],
    }
}

fn elide_middle(text: &str, size: f32, weight: u16, max_w: f32) -> String {
    if text_width(text, size, weight) <= max_w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut head, mut tail) = (0, 0);
    let build = |head: usize, tail: usize| -> String {
        chars[..head]
            .iter()
            .copied()
            .chain(std::iter::once('…'))
            .chain(chars[chars.len() - tail..].iter().copied())
            .collect()
    };
    while head + tail < chars.len() {
        let next = if tail <= head {
            (head, tail + 1)
        } else {
            (head + 1, tail)
        };
        if text_width(&build(next.0, next.1), size, weight) > max_w {
            break;
        }
        (head, tail) = next;
    }
    let out = build(head, tail);
    out
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Per-tile animation inputs for `paint_icon_tile`.
#[derive(Clone, Copy, Debug)]
struct IconTileMotion {
    select: f32,
    hover: f32,
    pressed: bool,
    pop: f32,
    alpha: f32,
    /// Pointer is dragging over this tile as a drop target.
    drop_target: bool,
}

/// Ease-out-back (Lucid's wake overshoot): 0 at 0, 1 at 1, past 1 mid-way.
fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let s = 1.8f32;
    let u = t - 1.0;
    1.0 + (s + 1.0) * u * u * u + s * u * u
}

impl WidgetAdapter {
    pub fn set_desktop_icon_theme(&mut self, theme: Option<&str>) {
        let theme = theme.filter(|name| {
            !name.is_empty() && !name.contains(['/', '\\', '\0']) && *name != "." && *name != ".."
        });
        if self.desktop_icon_theme.as_deref() == theme {
            return;
        }
        self.desktop_icon_theme = theme.map(str::to_owned);
        let mut preferred = Vec::new();
        preferred.extend(theme.map(str::to_owned));
        preferred.extend(glint::icons::DEFAULT_PREFERRED_THEMES.map(str::to_owned));
        preferred.dedup();
        self.desktop_theme_icons = glint::icons::IconCache::new(preferred);
    }

    /// Desktop icons as their own scene, spliced under the widget
    /// board by `build_layers`. Hidden while immersive widget
    /// editing is up (the grid would fight the cards for the press).
    #[allow(clippy::too_many_arguments)]
    pub fn paint_desktop_icons_scene(
        &mut self,
        board: &WidgetBoard,
        theme: &ThemePalette,
        look: &LookConfig,
        screen_w: f32,
        screen_h: f32,
        screen_name: &str,
        primary_screen: bool,
        buffer_scale: f32,
    ) -> Scene {
        let mut scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
        if self.input.edit_active() || self.input.icons_hidden {
            return scene;
        }
        self.input.refresh_icons(screen_w, screen_h);
        let placements =
            self.input
                .icon_placements(board, screen_w, screen_h, screen_name, primary_screen);
        // Icons on their way out paint last, over everything.
        let leaving: Vec<IconLeaving> = self.input.icon_leaving.clone();
        let drop_preview = self.input.icon_drop_preview.clone();
        if placements.is_empty() && leaving.is_empty() && drop_preview.is_none() {
            return scene;
        }
        let scale = look.ui_scale;
        let appear_dur = (look.ms(340.0) / 1000.0).max(0.01);
        let gulp_scale = |t: f32| -> f32 {
            // The trash gulp: a quick dip and overshoot back (Lucid).
            let t = t.clamp(0.0, 1.0);
            1.0 - 0.20 * (std::f32::consts::PI * t).sin()
        };
        let gulp_dur_s = (look.ms(500.0) / 1000.0).max(0.01);
        let drag_target: Option<String> = self
            .input
            .icon_drag
            .as_ref()
            .filter(|drag| drag.started)
            .and_then(|drag| drag.target.clone());
        let dragged_keys: Vec<String> = self
            .input
            .icon_drag
            .as_ref()
            .filter(|drag| drag.started)
            .map(|drag| drag.keys.clone())
            .unwrap_or_default();
        for placed in &placements {
            let Some(item) = self.input.icon_item(&placed.key).cloned() else {
                continue;
            };
            let anim = self
                .input
                .icon_anims
                .get(&placed.key)
                .copied()
                .unwrap_or_default();
            let (pop, alpha) = if self.input.icon_animate() {
                let t = (anim.appear_elapsed / appear_dur).clamp(0.0, 1.0);
                if anim.appear_elapsed < 0.0 {
                    continue; // wave delay has not reached this tile yet
                }
                (0.6 + 0.4 * ease_out_back(t), (t * 2.5).clamp(0.0, 1.0))
            } else {
                (1.0, 1.0)
            };
            let pop = pop
                * self
                    .input
                    .icon_gulps
                    .get(&placed.key)
                    .map_or(1.0, |elapsed| gulp_scale(elapsed / gulp_dur_s));
            let dragged = dragged_keys.contains(&placed.key);
            let drop_target = drag_target.as_deref() == Some(placed.key.as_str());
            let pressed =
                self.input.icon_pressed.as_deref() == Some(placed.key.as_str()) && !dragged;
            // A tile being carried ghosts where it was (Lucid
            // `lifted`); the live copies paint after the loop.
            let (ghost_alpha, ghost_pop) = if dragged {
                (alpha * 0.35, pop)
            } else {
                (alpha, pop)
            };
            let pop = if drop_target {
                ghost_pop * 1.08
            } else if pressed {
                ghost_pop * 0.95
            } else {
                ghost_pop
            };
            self.paint_icon_tile(
                &mut scene,
                &item,
                placed.x,
                placed.y,
                placed.w,
                theme,
                look,
                buffer_scale,
                screen_w,
                screen_h,
                IconTileMotion {
                    select: if dragged { 0.0 } else { anim.select },
                    hover: if dragged { 0.0 } else { anim.hover },
                    pressed,
                    pop,
                    alpha: ghost_alpha,
                    drop_target,
                },
            );
        }
        // Live drag copies: carried tiles ride the pointer, lifted
        // with a soft shadow (eased in over ~180ms from the grab).
        if let Some(drag) = self.input.icon_drag.clone() {
            if drag.started {
                let lift_t = drag.started_at.map_or(1.0, |at| {
                    (at.elapsed().as_secs_f32() / 0.18).clamp(0.0, 1.0)
                });
                let lift_pop = 1.0 + 0.06 * ease_out_back(lift_t);
                let m = tile_metrics(scale);
                for (key, ox, oy) in &drag.origins {
                    let Some(tile) = placements.iter().find(|t| &t.key == key).cloned() else {
                        continue;
                    };
                    let Some(item) = self.input.icon_item(key).cloned() else {
                        continue;
                    };
                    let lx = ox + drag.delta.0;
                    let ly = oy + drag.delta.1;
                    // Cast shadow under the carried tile.
                    let shadow_pad = dp(scale, 6.0);
                    scene.soft_shadow_round_rect(
                        lx + (tile.w - m.well_size) / 2.0 - shadow_pad,
                        ly + m.well_top + dp(scale, 10.0) - shadow_pad,
                        m.well_size + 2.0 * shadow_pad,
                        m.well_size + 2.0 * shadow_pad,
                        m.well_size * 0.32,
                        dp(scale, 10.0),
                        [0.0, 0.0, 0.0, 0.38 * lift_t],
                    );
                    let anim = self.input.icon_anims.get(key).copied().unwrap_or_default();
                    self.paint_icon_tile(
                        &mut scene,
                        &item,
                        lx,
                        ly,
                        tile.w,
                        theme,
                        look,
                        buffer_scale,
                        screen_w,
                        screen_h,
                        IconTileMotion {
                            select: anim.select,
                            hover: 0.0,
                            pressed: false,
                            pop: lift_pop,
                            alpha: 1.0,
                            drop_target: false,
                        },
                    );
                }
                // Drop hint chip beside the pointer.
                if let Some((glyph, text)) = self.input.drop_hint() {
                    self.paint_drop_hint(
                        &mut scene,
                        theme,
                        glyph,
                        &text,
                        drag.pointer,
                        screen_w,
                        screen_h,
                    );
                }
            }
        }
        // Cross-app drop preview: a real tile for the dragged file once
        // its URI list arrives, otherwise a soft landing target.
        if let Some(preview) = drop_preview {
            let m = tile_metrics(scale);
            let t = preview.appear.clamp(0.0, 1.0);
            let alpha = t;
            let pop = 0.86 + 0.14 * ease_out_back(t);
            let (cx, cy) = (preview.x, preview.y);
            if let Some(item) = preview.items.first() {
                let tile_x = cx - m.tile_w * 0.5;
                let tile_y = cy - (m.well_top + m.well_size * 0.5);
                let stack = preview.items.len().min(3).saturating_sub(1);
                for back in (1..=stack).rev() {
                    let off = dp(scale, 4.0) * back as f32;
                    scene.round_rect(
                        tile_x + (m.tile_w - m.well_size) * 0.5 + off,
                        tile_y + m.well_top + off,
                        m.well_size,
                        m.well_size,
                        m.well_size * 0.28,
                        rgba(theme.surface_container_high, 0.72 * alpha),
                    );
                }
                let well = m.well_size * pop;
                let well_x = tile_x + (m.tile_w - well) * 0.5;
                let well_y = tile_y + m.well_top + (m.well_size - well) * 0.5;
                let pad = dp(scale, 9.0);
                scene.soft_shadow_round_rect(
                    well_x - pad,
                    well_y + dp(scale, 4.0) - pad,
                    well + 2.0 * pad,
                    well + 2.0 * pad,
                    well * 0.3,
                    pad,
                    [0.0, 0.0, 0.0, 0.26 * alpha],
                );
                self.paint_icon_tile(
                    &mut scene,
                    item,
                    tile_x,
                    tile_y,
                    m.tile_w,
                    theme,
                    look,
                    buffer_scale,
                    screen_w,
                    screen_h,
                    IconTileMotion {
                        select: 0.0,
                        hover: 0.0,
                        pressed: false,
                        pop,
                        alpha,
                        drop_target: true,
                    },
                );
                if preview.items.len() > 1 {
                    let badge = format!("+{}", preview.items.len() - 1);
                    let size = dp(scale, 11.0);
                    let bw = dp(scale, 28.0);
                    let bh = dp(scale, 20.0);
                    let bx = tile_x + (m.tile_w + m.well_size) * 0.5 - bw * 0.68;
                    let by = tile_y + m.well_top - bh * 0.32;
                    scene.round_rect(bx, by, bw, bh, bh * 0.5, rgba(theme.primary, 0.95 * alpha));
                    scene.text_anchored(
                        bx + bw * 0.5,
                        text_vcenter(by + bh * 0.5, size),
                        &badge,
                        size,
                        600,
                        rgba(theme.on_primary, alpha),
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                }
            } else {
                let well = m.well_size * pop;
                let x = cx - well * 0.5;
                let y = cy - well * 0.5;
                let pad = dp(scale, 8.0);
                scene.soft_shadow_round_rect(
                    x - pad,
                    y + dp(scale, 4.0) - pad,
                    well + 2.0 * pad,
                    well + 2.0 * pad,
                    well * 0.3,
                    pad,
                    [0.0, 0.0, 0.0, 0.22 * alpha],
                );
                scene.outlined_round_rect(
                    x,
                    y,
                    well,
                    well,
                    well * 0.26,
                    dp(scale, 1.5),
                    rgba(theme.primary_container, 0.32 * alpha),
                    rgba(theme.primary, 0.85 * alpha),
                );
                let glyph = dp(scale, 24.0);
                scene.text_anchored(
                    cx,
                    icon_vcenter(cy, glyph),
                    "download",
                    glyph,
                    400,
                    rgba(theme.primary, alpha),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                scene.icon_fill(1.0);
            }
        }
        // Exits: fly to the target shrinking/fading, or fade in place.
        for leaving in &leaving {
            let t = leaving.progress.clamp(0.0, 1.0);
            let m = tile_metrics(scale);
            let (x, y) = match &leaving.target {
                Some((tx, ty)) => {
                    // Accelerating flight (Lucid emphasized accel).
                    let p = t * t * (3.0 - 2.0 * t) * 0.5 + t * t * 0.5;
                    let cx = leaving.x + leaving.w / 2.0;
                    let cy = leaving.y + m.well_top + m.well_size / 2.0;
                    (leaving.x + (tx - cx) * p, leaving.y + (ty - cy) * p)
                }
                None => (leaving.x, leaving.y),
            };
            let shrink_to = if leaving.target.is_some() { 0.25 } else { 0.7 };
            let pop = 1.0 + (shrink_to - 1.0) * (t * t);
            let alpha = 1.0 - t * t;
            self.paint_icon_tile(
                &mut scene,
                &leaving.item,
                x,
                y,
                leaving.w,
                theme,
                look,
                buffer_scale,
                screen_w,
                screen_h,
                IconTileMotion {
                    select: 0.0,
                    hover: 0.0,
                    pressed: false,
                    pop,
                    alpha,
                    drop_target: false,
                },
            );
        }
        scene
    }

    /// One desktop tile at rest geometry `(x, y, w)`, animated by
    /// `motion` (selection/hover easing 0..1, `pop` scale about the
    /// well centre, overall `alpha`). The picture rect is snapped to
    /// the physical pixel grid and theme icons are rasterised at 2x,
    /// so edges stay clean instead of shimmering at fractional spots.
    #[allow(clippy::too_many_arguments)]
    fn paint_icon_tile(
        &mut self,
        scene: &mut Scene,
        item: &bwliss_shell::desktop_icons::DesktopIconItem,
        x: f32,
        y: f32,
        w: f32,
        theme: &ThemePalette,
        look: &LookConfig,
        buffer_scale: f32,
        screen_w: f32,
        screen_h: f32,
        motion: IconTileMotion,
    ) {
        let scale = look.ui_scale;
        let m = tile_metrics(scale);
        let label_size = (dp(scale, 12.0).min(m.name_line_h - 1.0)) * motion.pop;
        let label_weight = 500u16;
        let lines = wrap_label(&item.label, label_size, label_weight, w - dp(scale, 18.0));
        let label_top = y + m.label_top;
        let label_h = lines.len() as f32 * m.name_line_h;
        let luma = luma_at(
            self.input.icon_luma.as_ref(),
            x,
            label_top,
            w,
            label_h.max(dp(scale, 16.0)),
            screen_w,
            screen_h,
        );
        let style = label_style(luma);
        let neutral: [f32; 3] = if style.on_light {
            [0.0, 0.0, 0.0]
        } else {
            [1.0, 1.0, 1.0]
        };
        let sel = motion.select.clamp(0.0, 1.0);
        let hov = motion.hover.clamp(0.0, 1.0);
        let alpha = motion.alpha.clamp(0.0, 1.0);
        let anchor_x = x + w / 2.0;
        let anchor_y = y + m.well_top + m.well_size / 2.0;
        let stretch = |px: f32, py: f32| -> (f32, f32) {
            (
                anchor_x + (px - anchor_x) * motion.pop,
                anchor_y + (py - anchor_y) * motion.pop,
            )
        };
        let snap = |v: f32| -> f32 {
            if buffer_scale > 0.0 {
                (v * buffer_scale).round() / buffer_scale
            } else {
                v.round()
            }
        };

        // Well: neutral state layer easing into the accent container.
        let well_size = m.well_size * motion.pop;
        let (well_x, well_y) = stretch(x + (w - m.well_size) / 2.0, y + m.well_top);
        let well_radius = well_size * (0.26 + 0.06 * hov.max(sel));
        let well_base = (0.13 * hov).max(if motion.pressed { 0.20 } else { 0.0 });
        let well_alpha = mix(well_base, 0.55, sel) * alpha;
        if motion.drop_target {
            // Taking the drop: accent fill with a 2px accent ring
            // (Lucid `dropTarget` well).
            let mut fill = rgba(theme.primary, 0.42 * alpha);
            fill[3] *= alpha;
            let border = rgba(theme.primary, alpha);
            scene.outlined_round_rect(
                snap(well_x),
                snap(well_y),
                well_size,
                well_size,
                well_radius,
                dp(scale, 2.0),
                fill,
                border,
            );
        } else if well_alpha > 0.004 {
            let rgb = [
                mix(neutral[0], theme.primary_container[0] as f32 / 255.0, sel),
                mix(neutral[1], theme.primary_container[1] as f32 / 255.0, sel),
                mix(neutral[2], theme.primary_container[2] as f32 / 255.0, sel),
            ];
            scene.round_rect(
                snap(well_x),
                snap(well_y),
                well_size,
                well_size,
                well_radius,
                [rgb[0], rgb[1], rgb[2], well_alpha.clamp(0.0, 1.0)],
            );
        }

        // Subject card + glyph.
        let icon_box = m.icon_px * motion.pop;
        let box_x = snap(x + (w - icon_box) / 2.0);
        // Picture top follows the pop stretch about the well centre,
        // like the well itself (rest top stretched, snapped).
        let (_, box_y) = stretch(x, y + m.well_top + m.well_pad);
        let box_y = snap(box_y);
        let cx = x + w / 2.0;
        let cy = box_y + icon_box / 2.0;
        let preview = if item.folder {
            None
        } else {
            self.thumbnails.request(&item.path)
        };
        // 2x raster: the GPU minifies linearly, which is far smoother
        // than sampling a 1x raster at (or above) display size.
        let raster = ((icon_box * buffer_scale * 2.0).ceil() as u32).clamp(1, 512);
        use bwliss_shell::desktop_icons::IconKind;
        let themed = if preview.is_some() {
            None
        } else {
            match item.kind {
                IconKind::Home => self
                    .desktop_theme_icons
                    .load_place(&["user-home", "folder-home", "folder"], raster),
                IconKind::Trash if item.trash_count > 0 => self
                    .desktop_theme_icons
                    .load_place(&["user-trash-full", "trash-full", "user-trash"], raster),
                IconKind::Trash => self
                    .desktop_theme_icons
                    .load_place(&["user-trash", "trash-empty"], raster),
                IconKind::File if item.folder && motion.drop_target => self
                    .desktop_theme_icons
                    .load_place(&["folder-open", "folder"], raster),
                IconKind::File => self
                    .desktop_theme_icons
                    .load(&bwliss_shell::desktop_icons::theme_icon(item), raster),
            }
        };
        if let Some(asset) = preview {
            glint::thumbnails::paint_preview(&mut *scene, asset, cx, cy, icon_box, alpha);
        } else if let Some(asset) = themed {
            scene.image(box_x, box_y, icon_box, icon_box, asset, alpha);
        } else {
            let glyph_size = icon_box * 0.72;
            let mut ink = rgba(theme.on_surface, alpha);
            ink[3] *= alpha;
            scene.text_anchored(
                cx,
                icon_vcenter(cy, glyph_size),
                item.glyph,
                glyph_size,
                400,
                ink,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            scene.icon_fill(1.0);
        }

        // Label: accent pill while selected, halo otherwise; the ink
        // cross-fades with the selection easing.
        if sel > 0.01 {
            let widest = lines
                .iter()
                .map(|line| text_width(line, label_size, label_weight))
                .fold(0.0f32, f32::max);
            let pill_w = (widest + dp(scale, 14.0)).min(w - dp(scale, 4.0));
            let pill_h = label_h + dp(scale, 4.0);
            let pill_radius = if lines.len() > 1 {
                dp(scale, 8.0)
            } else {
                pill_h / 2.0
            };
            let (pill_x, pill_y) = stretch(cx - pill_w / 2.0, label_top - dp(scale, 2.0));
            let mut c = rgba(theme.primary, 0.92 * sel);
            c[3] *= alpha;
            scene.round_rect(pill_x, pill_y, pill_w, pill_h, pill_radius, c);
        }
        let ink_rgb = [
            mix(style.ink[0], theme.on_primary[0] as f32 / 255.0, sel),
            mix(style.ink[1], theme.on_primary[1] as f32 / 255.0, sel),
            mix(style.ink[2], theme.on_primary[2] as f32 / 255.0, sel),
        ];
        for (i, line) in lines.iter().enumerate() {
            let line_cy = label_top + i as f32 * m.name_line_h + m.name_line_h / 2.0;
            let (lx, ly) = stretch(cx, line_cy);
            scene.text_anchored(
                lx,
                text_vcenter(ly, label_size),
                line,
                label_size,
                label_weight,
                [ink_rgb[0], ink_rgb[1], ink_rgb[2], alpha],
                FontFamily::Sans,
                TextAnchor::Center,
            );
            if sel < 0.99 {
                if let Some(last) = scene.texts.last_mut() {
                    last.glow = Some(glint::render::TextGlow {
                        color: style.glow,
                        radius: label_size * 0.4,
                        intensity: style.glow_intensity * alpha * (1.0 - sel),
                    });
                }
            }
        }
    }

    /// The chip beside the pointer while dragging: what letting go
    /// would do ("Move to Trash", "Open with …", a count).
    #[allow(clippy::too_many_arguments)]
    fn paint_drop_hint(
        &self,
        scene: &mut Scene,
        theme: &ThemePalette,
        glyph: &str,
        text: &str,
        pointer: (f32, f32),
        screen_w: f32,
        screen_h: f32,
    ) {
        let pad_x = 12.0;
        let glyph_size = 15.0;
        let text_size = 12.5;
        let text_w = text_width(text, text_size, 600);
        let chip_w = pad_x + glyph_size + 7.0 + text_w + pad_x;
        let chip_h = 30.0;
        let mut x = pointer.0 + 18.0;
        let mut y = pointer.1 + 20.0;
        if x + chip_w > screen_w - 8.0 {
            x = (pointer.0 - chip_w - 18.0).max(8.0);
        }
        if y + chip_h > screen_h - 8.0 {
            y = (pointer.1 - chip_h - 16.0).max(8.0);
        }
        scene.round_rect(
            x,
            y,
            chip_w,
            chip_h,
            chip_h / 2.0,
            rgba(theme.primary, 0.96),
        );
        let cy = y + chip_h / 2.0;
        scene.text_anchored(
            x + pad_x + glyph_size / 2.0,
            icon_vcenter(cy, glyph_size),
            glyph,
            glyph_size,
            400,
            rgba(theme.on_primary, 1.0),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.icon_fill(1.0);
        scene.text_anchored(
            x + pad_x + glyph_size + 7.0,
            text_vcenter(cy, text_size),
            text,
            text_size,
            600,
            rgba(theme.on_primary, 1.0),
            FontFamily::Sans,
            TextAnchor::Start,
        );
    }

    /// The desktop-icon confirmation dialog on the popup surface.
    /// Stores the painted layout back for press routing.
    pub fn paint_icon_confirm_scene(
        &mut self,
        scene: &mut Scene,
        theme: &ThemePalette,
        w: f32,
        h: f32,
    ) {
        let Some(confirm) = self.input.icon_confirm.clone() else {
            return;
        };
        if confirm.progress <= 0.0005 {
            return;
        }
        let frame = glint::modal::ModalFrame::new(confirm.progress);
        let style = glint::modal::ConfirmDialogStyle {
            icon: Some("delete_sweep"),
            destructive: true,
            ..Default::default()
        };
        let viewport = glint::render::Rect::new(0.0, 0.0, w, h);
        scene.round_rect(
            0.0,
            0.0,
            w,
            h,
            0.0,
            [0.0, 0.0, 0.0, style.modal.scrim_alpha * frame.scrim],
        );
        let layout = glint::modal::paint_confirm_dialog(
            scene,
            viewport,
            &confirm.title,
            &confirm.body,
            "Cancel",
            &confirm.confirm_label,
            &confirm.state,
            &style,
            theme,
            frame,
        );
        if let Some(current) = self.input.icon_confirm.as_mut() {
            current.layout = layout;
        }
    }
}
