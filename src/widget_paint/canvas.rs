// SPDX-License-Identifier: LicenseRef-Unknown
//! Canvas primitives, style resolution, and text measurement for widget painting.

use super::*;

// ---------------------------------------------------------------------------
// Palette / ink resolution
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub card_fill: Rgba,
    pub ink: Rgba,
    pub dim: Rgba,
    pub faint: Rgba,
    pub accent: Rgba,
    pub fg_accent: Rgba,
    /// Lucid `Theme.secondary` (the accent hue walked -20 degrees), for the
    /// metric tiles and anything else drawn in the secondary family.
    pub secondary: Rgba,
    /// Lucid `Theme.tertiary` (+14 degrees), ditto.
    pub tertiary: Rgba,
    pub tonal: bool,
}

// ---------------------------------------------------------------------------
// Lucid `Theme.qml` colour derivations
//
// The widget cards are not the raw matugen roles: tonal containers are
// rebuilt from the primary-container seed (`containerFill`/`containerInk`),
// the surface ramp is tinted toward the accent hue (`surface()`/`tint()`),
// and the secondary/tertiary families are hue-walked off the primary. The
// helpers below port those derivations (the same atTone core as
// `render::paint::theme_fg_on_fill`, generalised) so a widget's fill and ink
// land on the colours Lucid actually paints: e.g. with the capture palette
// the stack clock's hour is containerInk = #c9e6ff, not on_primary_container
// (#ffffff), and its card is the deep rebuilt container, not the raw
// primary_container role.
// ---------------------------------------------------------------------------

pub use glint::desktop_widgets::{
    hsl_of, lucid_at_tone, lucid_container_fill, lucid_secondary, lucid_surface_rung,
    lucid_tertiary, lucid_tint, lucid_tone_of, lucid_warning, lucid_with_hue, rgb_of_hsl,
};

impl Style {
    /// `surface_tint` / `pill_darkness` are the raw preferences (-1 when
    /// unset, resolved the way `Theme.qml` does); `accent_punch` defaults
    /// to 1 in Lucid's schema.
    pub fn resolve(
        instance: &WidgetInstance,
        theme: &ThemePalette,
        surface_alpha: f32,
        surface_tint_pref: f32,
        pill_darkness_pref: f32,
        accent_punch: f32,
    ) -> Self {
        let kind = instance.kind;
        let variant = instance.variant.as_str();
        let alpha = clamp01(surface_alpha);

        let is_light = lucid_tone_of(theme.surface) > 50.0;
        let dir = if is_light { -1.0 } else { 1.0 };
        let surf_tint = if surface_tint_pref >= 0.0 {
            surface_tint_pref
        } else if is_light {
            0.7
        } else {
            0.0
        };
        let tone_shift = if pill_darkness_pref >= 0.0 {
            pill_darkness_pref
        } else {
            0.0
        } * 3.0;
        let accent_rgb = if (accent_punch - 1.0).abs() < 1e-6 {
            theme.primary
        } else {
            lucid_at_tone(
                theme.primary,
                lucid_tone_of(theme.primary) + dir * (accent_punch - 1.0) * 9.0,
            )
        };
        let secondary = rgba(lucid_secondary(theme), 1.0);
        let tertiary = rgba(lucid_tertiary(theme, is_light), 1.0);
        // The container family: one rebuilt fill for every tonal card, a
        // pale ink of the same hue over it, and the deep on-fill ink.
        let seed = if theme.primary_container == [0, 0, 0] {
            theme.surface
        } else {
            theme.primary_container
        };
        let m_high = lucid_surface_rung(
            theme,
            theme.surface_container_high,
            tone_shift,
            surf_tint,
            is_light,
        );
        let container_tone = if is_light {
            30.0
        } else {
            (lucid_tone_of(m_high) + 2.0).max(30.0)
        };
        let card_sat_floor = if is_light {
            0.22
        } else {
            (hsl_of(m_high).1 * 1.15).clamp(0.22, 1.0)
        };
        let tonal_fill = lucid_container_fill(seed, container_tone, card_sat_floor);
        let tonal_ink = rgba(
            lucid_container_fill(seed, (container_tone + 45.0).clamp(90.0, 98.0), 0.22),
            1.0,
        );
        // Lucid `Theme.fgOnFill`: pale ink over a light scheme's deep
        // accent, deep ink over a dark scheme's pale accent. Hardcoding
        // the dark ink left light-scheme text dark-on-dark on every
        // accent fill (badges, chips, the oval clock band).
        let fg_on_fill = rgba(
            lucid_container_fill(seed, if is_light { 98.0 } else { 20.0 }, 0.22),
            1.0,
        );
        let accent = rgba(accent_rgb, 1.0);
        let m_container = lucid_surface_rung(
            theme,
            theme.surface_container,
            tone_shift,
            surf_tint,
            is_light,
        );
        // `Theme.subtextDim`: the variant ink pulled toward the accent hue.
        let subtext_dim = rgba(
            lucid_tint(
                theme,
                lucid_at_tone(theme.on_surface_variant, if is_light { 50.0 } else { 65.0 }),
                1.5,
            ),
            1.0,
        );

        if kind == WidgetKind::Glance && variant == "line" {
            return Self {
                card_fill: CLEAR,
                ink: WHITE,
                dim: with_alpha(WHITE, 0.82),
                faint: with_alpha(WHITE, 0.62),
                accent: WHITE,
                fg_accent: WHITE,
                secondary,
                tertiary,
                tonal: false,
            };
        }
        if kind == WidgetKind::Media && instance.kind.bare_variant(variant) {
            // The shape lands straight on the wallpaper: the cover fallback
            // is the (opaque, tinted) surface container, and everything else
            // reads in the surface tone's inks.
            return Self {
                card_fill: rgba(m_container, 1.0),
                ink: rgba(theme.on_surface, 1.0),
                dim: rgba(theme.on_surface_variant, 1.0),
                faint: subtext_dim,
                accent,
                fg_accent: fg_on_fill,
                secondary,
                tertiary,
                tonal: false,
            };
        }
        if kind == WidgetKind::Visualiser {
            return Self {
                card_fill: CLEAR,
                ink: WHITE,
                dim: with_alpha(WHITE, 0.82),
                faint: with_alpha(WHITE, 0.56),
                accent,
                fg_accent: fg_on_fill,
                secondary,
                tertiary,
                tonal: false,
            };
        }
        // Only minimal/poster draw white type straight on the wallpaper.
        // Oval and dial are also `bare` (no container card behind them)
        // but Lucid draws its own face from the tone fill (`w.fill`) and
        // inks in the tone inks, so they fall through to tone resolution
        // below and paint from `card_fill`/`ink`/`accent`.
        if kind == WidgetKind::Clock && matches!(variant, "minimal" | "poster") {
            return Self {
                card_fill: CLEAR,
                ink: WHITE,
                dim: with_alpha(WHITE, 0.82),
                faint: with_alpha(WHITE, 0.58),
                accent,
                fg_accent: fg_on_fill,
                secondary,
                tertiary,
                tonal: false,
            };
        }
        // Lyrics with the card off reads in white straight off the wallpaper.
        if kind == WidgetKind::Lyrics && !instance.opts.lyrics_card {
            return Self {
                card_fill: CLEAR,
                ink: WHITE,
                dim: with_alpha(WHITE, 0.82),
                faint: with_alpha(WHITE, 0.5),
                accent,
                fg_accent: fg_on_fill,
                secondary,
                tertiary,
                tonal: false,
            };
        }
        // Other bare faces (toggles/shortcuts shapes, photo shape) sit on
        // the wallpaper but paint their own opaque fills from the surface
        // container, like Lucid's bg fill. Clock oval/dial are excluded:
        // they draw their own face from the tone fill below.
        if kind != WidgetKind::Clock && kind.bare_variant(variant) {
            return Self {
                card_fill: rgba(m_container, 1.0),
                ink: rgba(theme.on_surface, 1.0),
                dim: rgba(theme.on_surface_variant, 1.0),
                faint: subtext_dim,
                accent,
                fg_accent: fg_on_fill,
                secondary,
                tertiary,
                tonal: false,
            };
        }

        let tone = instance
            .opts
            .tone
            .resolve(kind.default_tone_for(variant, &instance.opts));
        match tone {
            Tone::Primary | Tone::Secondary | Tone::Tertiary => {
                let tone_accent = match tone {
                    Tone::Secondary => secondary,
                    Tone::Tertiary => tertiary,
                    _ => accent,
                };
                Self {
                    card_fill: rgba(tonal_fill, alpha),
                    ink: tonal_ink,
                    dim: mul_alpha(tonal_ink, 0.78),
                    faint: mul_alpha(tonal_ink, 0.56),
                    accent: tone_accent,
                    fg_accent: fg_on_fill,
                    secondary,
                    tertiary,
                    tonal: true,
                }
            }
            Tone::Surface | Tone::Auto => Self {
                card_fill: rgba(m_container, alpha),
                ink: rgba(theme.on_surface, 1.0),
                dim: rgba(theme.on_surface_variant, 1.0),
                faint: subtext_dim,
                accent,
                fg_accent: fg_on_fill,
                secondary,
                tertiary,
                tonal: false,
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Canvas and text helpers
// ---------------------------------------------------------------------------

pub struct Canvas {
    pub targets: Vec<MediaTarget>,
    pub calendar_targets: Vec<CalendarTarget>,
    pub widget_targets: Vec<WidgetTarget>,
    pub w: f32,
    pub h: f32,
    /// Card corner radius in body coordinates (Lucid `w.corner`):
    /// the layout radius un-zoomed. 0 when unknown.
    pub radius: f32,
    pub scale: f32,
    /// Lucid Flex brand active for the configured family (see
    /// `PaintContext::shadow_text_flex`).
    pub shadow_flex: bool,
    pub items: Vec<DrawItem>,
    /// Continuous paint clock (seconds) for marquees/rotations.
    pub frame_seconds: f32,
    /// Reduced motion: marquees rest at their first frame.
    pub reduced_motion: bool,
}

pub use glint::desktop_widgets::{
    fit_text, fit_text_clip, glyph_width, tabular_text_width, text_width,
};

impl Canvas {
    pub fn target(&mut self, action: MediaControl, x: f32, y: f32, w: f32, h: f32) {
        self.targets.push(MediaTarget {
            action,
            bounds: WidgetBounds { x, y, w, h },
        });
    }

    pub fn widget_target(&mut self, action: WidgetAction, x: f32, y: f32, w: f32, h: f32) {
        if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
            self.widget_targets.push(WidgetTarget {
                action,
                bounds: WidgetBounds { x, y, w, h },
            });
        }
    }

    pub fn seek_target(&mut self, media: Option<&MediaInfo>, x: f32, cy: f32, w: f32) {
        if media.is_some_and(|m| m.duration_secs.is_finite() && m.duration_secs > 0.0) {
            let h = self.u(20.0);
            self.target(MediaControl::Seek, x, cy - h * 0.5, w, h);
        }
    }

    /// Scaled, rounded dp value (Lucid's `Theme.dp`).
    pub fn u(&self, value: f32) -> f32 {
        (value * self.scale).round()
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, fill: Rgba) {
        self.rect_radii(x, y, w, h, [radius; 4], fill);
    }

    pub fn rect_radii(&mut self, x: f32, y: f32, w: f32, h: f32, radii: [f32; 4], fill: Rgba) {
        if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite())
            || w <= 0.0
            || h <= 0.0
        {
            return;
        }
        if fill[3] <= 0.0 {
            return;
        }
        let limit = w.min(h) * 0.5;
        self.items.push(DrawItem::Rect {
            x,
            y,
            w,
            h,
            radii: radii.map(|r| r.clamp(0.0, limit)),
            fill,
            border: None,
        });
    }

    pub fn circle(&mut self, cx: f32, cy: f32, radius: f32, fill: Rgba) {
        if radius <= 0.0 {
            return;
        }
        self.rect(
            cx - radius,
            cy - radius,
            radius * 2.0,
            radius * 2.0,
            radius,
            fill,
        );
    }

    pub fn text_at(
        &mut self,
        x: f32,
        center_y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        anchor: TextAnchor,
        max_width: Option<f32>,
    ) {
        self.styled_text_at(
            x, center_y, text, size, weight, color, anchor, max_width, false, None,
        );
    }

    /// Like [`Self::text_at`] with Lucid `LText.tabular` (`tnum`) on.
    #[allow(clippy::too_many_arguments)]
    pub fn tabular_text_at(
        &mut self,
        x: f32,
        center_y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        anchor: TextAnchor,
        max_width: Option<f32>,
    ) {
        self.styled_text_at(
            x, center_y, text, size, weight, color, anchor, max_width, true, None,
        );
    }

    /// Tabular text with an explicit Lucid letter spacing (em). The stack
    /// clock sets `-round(unit * 0.03)` px, i.e. about `-0.03` em at any
    /// scale, plus matching right padding in LText (handled by callers
    /// when they centre by measured width).
    #[allow(clippy::too_many_arguments)]
    pub fn tracked_tabular_text_at(
        &mut self,
        x: f32,
        center_y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        anchor: TextAnchor,
        max_width: Option<f32>,
        tracking_em: f32,
    ) {
        self.styled_text_at(
            x,
            center_y,
            text,
            size,
            weight,
            color,
            anchor,
            max_width,
            true,
            Some(tracking_em),
        );
    }

    /// Text clipped to `max_width` without an ellipsis (the resting
    /// frame of Lucid's scrolling Marquee). The string is pre-clipped
    /// here so the generic fit in `styled_text_top` does not elide it.
    #[allow(clippy::too_many_arguments)]
    pub fn clipped_text_at(
        &mut self,
        x: f32,
        center_y: f32,
        text: &str,
        size: f32,
        weight: u16,
        color: Rgba,
        anchor: TextAnchor,
        max_width: f32,
    ) {
        let clipped = fit_text_clip(text, size, weight, max_width);
        self.styled_text_at(
            x, center_y, clipped, size, weight, color, anchor, None, false, None,
        );
    }

    /// Lucid `Marquee`: pause 2.2s, then scroll at 34dp/s looping with
    /// a second copy trailing. Reduced motion rests at the first frame.
    pub fn marquee_text_at(
        &mut self,
        x: f32,
        center_y: f32,
        text: &str,
        size: f32,
        weight: u16,
        color: Rgba,
        anchor: TextAnchor,
        max_width: f32,
    ) {
        let text_w = text_width(text, size, weight);
        if text_w <= max_width || self.reduced_motion {
            self.clipped_text_at(x, center_y, text, size, weight, color, anchor, max_width);
            return;
        }
        let gap = self.u(48.0);
        let step_len = text_w + gap;
        let cycle = 2.2 + step_len / 34.0;
        let t = self.frame_seconds.rem_euclid(cycle.max(0.001));
        let offset = if t < 2.2 { 0.0 } else { (t - 2.2) * 34.0 };
        // First copy, scrolled/clipped into [x, x+max_width].
        let suffix = marquee_suffix(text, size, weight, offset);
        let first = fit_text_clip(&suffix, size, weight, max_width);
        self.styled_text_at(
            x, center_y, first, size, weight, color, anchor, None, false, None,
        );
        // Trailing copy while scrolling.
        if offset > 0.0 {
            let second_x = x + step_len - offset;
            let room = (x + max_width - second_x).max(0.0);
            if room > 1.0 {
                let head = fit_text_clip(text, size, weight, room);
                self.styled_text_at(
                    second_x, center_y, head, size, weight, color, anchor, None, false, None,
                );
            }
        }
    }

    /// Lucid `CircularProgress`: a plain track ring with a wavy active
    /// arc parted from it by a small gap (no gap at the ends). Drawn as
    /// stroked polylines; `wavy` follows Lucid's size threshold.
    #[allow(clippy::too_many_arguments)]
    pub fn circular_progress(
        &mut self,
        cx: f32,
        cy: f32,
        d: f32,
        thickness: f32,
        value: f32,
        color: Rgba,
        track_color: Rgba,
        wavy: bool,
    ) {
        if d <= 0.0 || thickness <= 0.0 {
            return;
        }
        let v = clamp01(value);
        let r = ((d - thickness) * 0.5).max(0.5);
        let circ = 2.0 * std::f32::consts::PI * r;
        let point = |angle_deg: f32, radius: f32| {
            let a = angle_deg.to_radians();
            (cx + radius * a.sin(), cy - radius * a.cos())
        };
        let gap_deg = ((thickness + self.u(3.0)) / r).to_degrees();
        let filled = v * 360.0;
        let wavelength = thickness * 3.75;
        let waves = (circ / wavelength.max(1.0)).round().clamp(6.0, 14.0);
        let amplitude = if wavy && d >= self.u(72.0) {
            thickness * 0.4 * ((v * waves - 0.75) / 0.75).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Draw each arc as one filled ribbon. Separate translucent quads
        // and caps would blend twice at every join.
        let mut arc = |start: f32, sweep: f32, amp: f32, ink: Rgba| {
            if sweep <= 0.0 || ink[3] <= 0.0 {
                return;
            }
            let full = sweep >= 359.99;
            let sweep = sweep.min(359.99);
            let steps = (sweep * r / 100.0).ceil().clamp(4.0, 360.0) as usize;
            let pts: Vec<_> = (0..=steps)
                .map(|i| {
                    let angle = start + sweep * i as f32 / steps as f32;
                    point(angle, r + amp * (waves * angle.to_radians()).sin())
                })
                .collect();
            self.polygon(
                super::media::stroke_ribbon(&pts, thickness * 0.5, !full, None),
                ink,
                None,
            );
        };
        if v <= 0.001 {
            arc(0.0, 360.0, 0.0, track_color);
        } else {
            arc(
                filled + gap_deg,
                360.0 - filled - 2.0 * gap_deg,
                0.0,
                track_color,
            );
            arc(
                0.0,
                if v >= 0.999 { 360.0 } else { filled },
                amplitude,
                color,
            );
        }
    }

    /// Lucid `Gauge.qml`: a plain track arc over `sweep_deg` from
    /// `start_top_deg` (clockwise from twelve) with a filled arc of
    /// `value * sweep_deg`. Used by the thermal rings (start so the
    /// 110-degree gap sits at the bottom) and similar dial gauges.
    #[allow(clippy::too_many_arguments)]
    pub fn gauge_arc(
        &mut self,
        cx: f32,
        cy: f32,
        d: f32,
        thickness: f32,
        value: f32,
        color: Rgba,
        track_color: Rgba,
        start_top_deg: f32,
        sweep_deg: f32,
    ) {
        if d <= 0.0 || thickness <= 0.0 || sweep_deg <= 0.0 {
            return;
        }
        let r = ((d - thickness) * 0.5).max(0.5);
        let point = |angle_deg: f32| {
            let a = angle_deg.to_radians();
            (cx + r * a.sin(), cy - r * a.cos())
        };
        let arc = |from: f32, sweep: f32| -> Vec<(f32, f32)> {
            let steps = ((sweep.abs() / 4.0).ceil() as usize).clamp(8, 96);
            (0..=steps)
                .map(|i| point(from + sweep * i as f32 / steps as f32))
                .collect()
        };
        if track_color[3] > 0.0 {
            self.items.push(DrawItem::Polyline {
                points: arc(start_top_deg, sweep_deg),
                width: thickness,
                color: track_color,
                closed: false,
                fill: None,
                fallback: None,
            });
        }
        let filled = sweep_deg * clamp01(value);
        if filled > 0.01 && color[3] > 0.0 {
            self.items.push(DrawItem::Polyline {
                points: arc(start_top_deg, filled),
                width: thickness,
                color,
                closed: false,
                fill: None,
                fallback: None,
            });
        }
    }

    /// A vertical wavy line (Lucid `LinearProgress` rotated 90 degrees:
    /// thickness 2, amplitude 3, wavelength 18 at full value).
    pub fn wavy_vertical(
        &mut self,
        x: f32,
        y0: f32,
        y1: f32,
        thickness: f32,
        amplitude: f32,
        wavelength: f32,
        color: Rgba,
    ) {
        if !(x.is_finite() && y0.is_finite() && y1.is_finite()) || y1 <= y0 || color[3] <= 0.0 {
            return;
        }
        let len = y1 - y0;
        let steps = ((len / 3.0).ceil() as usize).clamp(2, 128);
        let wl = wavelength.max(1.0);
        let pts: Vec<(f32, f32)> = (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                let y = y0 + len * t;
                (
                    x + amplitude * (2.0 * std::f32::consts::PI * (y - y0) / wl).sin(),
                    y,
                )
            })
            .collect();
        self.items.push(DrawItem::Polyline {
            points: pts,
            width: thickness,
            color,
            closed: false,
            fill: None,
            fallback: None,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn styled_text_at(
        &mut self,
        x: f32,
        center_y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        anchor: TextAnchor,
        max_width: Option<f32>,
        tabular: bool,
        tracking_em: Option<f32>,
    ) {
        let top = center_y - line_height(size) * 0.5;
        self.styled_text_top(
            x,
            top,
            text,
            size,
            weight,
            color,
            anchor,
            max_width,
            false,
            tabular,
            tracking_em,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_top(
        &mut self,
        x: f32,
        y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        anchor: TextAnchor,
        max_width: Option<f32>,
        shadow_text: bool,
    ) {
        self.styled_text_top(
            x,
            y,
            text,
            size,
            weight,
            color,
            anchor,
            max_width,
            shadow_text,
            false,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn styled_text_top(
        &mut self,
        x: f32,
        y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        anchor: TextAnchor,
        max_width: Option<f32>,
        shadow_text: bool,
        tabular: bool,
        tracking_em: Option<f32>,
    ) {
        if !(x.is_finite() && y.is_finite() && size.is_finite()) || size <= 0.0 || color[3] <= 0.0 {
            return;
        }
        let raw = text.into();
        if raw.is_empty() {
            return;
        }
        let text = match max_width {
            Some(limit) => fit_text(&raw, size, weight, limit),
            None => raw,
        };
        if text.is_empty() {
            return;
        }
        self.items.push(DrawItem::Text {
            x,
            y,
            text,
            size,
            weight,
            color,
            anchor,
            max_width,
            shadow_text,
            tabular,
            tracking_em,
            glow: None,
        });
    }

    pub fn text_glow(&mut self, glow: glint::render::TextGlow) -> &mut Self {
        if let Some(DrawItem::Text { glow: slot, .. }) = self.items.last_mut() {
            *slot = Some(glow);
        }
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub fn shadow_text(
        &mut self,
        x: f32,
        center_y: f32,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        anchor: TextAnchor,
        max_width: Option<f32>,
        shadow: bool,
    ) {
        // Lucid `ShadowText.qml` never sets `font.weight`: the authored
        // weight reaches the glyphs only as the Flex variable `wght`
        // axis (`Theme.axes`, snapped to 25), and every current caller
        // leaves `bold` false. A non-Flex family (live: Allo Variable)
        // therefore renders at Qt Normal 400, where LText quantization
        // of the authored 560/480 gave 600/500 — 3px stems at 24px
        // against Lucid's measured 2px. Layout estimates in the callers
        // keep the authored weights: Allo advances differ by ~1.5%
        // between 400 and 600, and the authored estimate lands the
        // glance divider where Lucid's implicitWidth puts it.
        let weight = if self.shadow_flex {
            crate::typography::flex_weight(weight)
        } else {
            400
        };
        let raw = text.into();
        if raw.is_empty() {
            return;
        }
        let top = center_y - line_height(size) * 0.5;
        if shadow {
            let fitted = match max_width {
                Some(limit) => fit_text(&raw, size, weight, limit),
                None => raw.clone(),
            };
            // Lucid margins are raw logical px (0.5 left, 1.5 top), not
            // dp-scaled; canvas units are already screen px at zoom 1
            // (sizes go through `u()`), so no `self.scale` here.
            self.text_top(
                x + 0.5,
                top + 1.5,
                fitted,
                size,
                weight,
                [0.0, 0.0, 0.0, 0.45],
                anchor,
                max_width,
                true,
            );
        }
        self.text_top(x, top, raw, size, weight, color, anchor, max_width, true);
    }

    pub fn icon(&mut self, name: &'static str, x: f32, y: f32, size: f32, color: Rgba, alpha: f32) {
        if size <= 0.0 || alpha <= 0.0 {
            return;
        }
        self.items.push(DrawItem::Icon {
            name,
            x,
            y,
            size,
            color,
            alpha: alpha.clamp(0.0, 1.0),
        });
    }

    pub fn icon_centered(
        &mut self,
        name: &'static str,
        cx: f32,
        cy: f32,
        size: f32,
        color: Rgba,
        alpha: f32,
    ) {
        self.icon(name, cx - size * 0.5, cy - size * 0.5, size, color, alpha);
    }

    pub fn loading_indicator(
        &mut self,
        cx: f32,
        cy: f32,
        size: f32,
        t: f32,
        color: Rgba,
        container: Option<Rgba>,
    ) {
        if size > 0.0 && color[3] > 0.0 {
            self.items.push(DrawItem::LoadingIndicator {
                cx,
                cy,
                size,
                t,
                color,
                container,
            });
        }
    }

    pub fn polygon(&mut self, points: Vec<(f32, f32)>, fill: Rgba, fallback: Option<DrawItem>) {
        if points.len() < 3 || fill[3] <= 0.0 {
            return;
        }
        self.items.push(DrawItem::Polygon {
            points,
            fill,
            fallback: fallback.map(Box::new),
        });
    }
}

/// Text remaining after scrolling `offset` px into it (whole chars).
fn marquee_suffix(text: &str, size: f32, weight: u16, offset: f32) -> String {
    if offset <= 0.0 {
        return text.to_string();
    }
    let mut acc = 0.0f32;
    let mut out = String::new();
    let mut skipping = true;
    for ch in text.chars() {
        let cw = text_width(&ch.to_string(), size, weight);
        if skipping && acc + cw <= offset {
            acc += cw;
            continue;
        }
        skipping = false;
        out.push(ch);
    }
    out
}
