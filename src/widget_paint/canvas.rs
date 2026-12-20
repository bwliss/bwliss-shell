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

fn lin_channel(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn gam_channel(c: f32) -> f32 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn y_at_tone(t: f32) -> f32 {
    let t = t.clamp(0.0, 100.0);
    if t <= 8.0 {
        t / 903.2963
    } else {
        ((t + 16.0) / 116.0).powi(3)
    }
}

/// Lucid `Theme.toneOf`: HCT-style lightness of an sRGB colour.
pub fn lucid_tone_of(rgb: [u8; 3]) -> f32 {
    let y = {
        let [r, g, b] = rgb.map(|c| lin_channel(c as f32 / 255.0));
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    if y <= 0.008856 {
        y * 903.2963
    } else {
        116.0 * y.powf(1.0 / 3.0) - 16.0
    }
}

/// Lucid `Theme.atTone`: the colour rescaled to the given tone, hue kept.
pub fn lucid_at_tone(rgb: [u8; 3], tone: f32) -> [u8; 3] {
    let [r, g, b] = rgb.map(|c| lin_channel(c as f32 / 255.0));
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let target = y_at_tone(tone);
    let to_u8 = |c: f32| (gam_channel(c).clamp(0.0, 1.0) * 255.0).round() as u8;
    if y <= 1e-9 {
        let grey = to_u8(target);
        return [grey, grey, grey];
    }
    let k = target / y;
    let (mut lr, mut lg, mut lb) = (r * k, g * k, b * k);
    let peak = lr.max(lg).max(lb);
    if peak > 1.0 {
        lr /= peak;
        lg /= peak;
        lb /= peak;
        let yb = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
        let w = if yb >= 1.0 {
            0.0
        } else {
            ((target - yb) / (1.0 - yb)).clamp(0.0, 1.0)
        };
        lr += (1.0 - lr) * w;
        lg += (1.0 - lg) * w;
        lb += (1.0 - lb) * w;
    }
    [to_u8(lr), to_u8(lg), to_u8(lb)]
}

/// HSL of an sRGB colour as (hue in turns, saturation, lightness); hue is
/// `None` for an achromatic colour (Qt reports hslHue -1 there).
fn hsl_of(rgb: [u8; 3]) -> (Option<f32>, f32, f32) {
    let [r, g, b] = rgb.map(|c| c as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lightness = (max + min) * 0.5;
    let d = max - min;
    if d <= 1e-6 {
        return (None, 0.0, lightness);
    }
    let sat = d / (1.0 - (2.0 * lightness - 1.0).abs()).max(1e-6);
    let hue = if (max - r).abs() < 1e-6 {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if (max - g).abs() < 1e-6 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (Some(hue), sat, lightness)
}

fn rgb_of_hsl(hue: f32, sat: f32, lightness: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * lightness - 1.0).abs()) * sat;
    let hp = hue.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = lightness - c * 0.5;
    let to_u8 = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    [to_u8(r1), to_u8(g1), to_u8(b1)]
}

/// Lucid `Theme.containerFill(c, tone, floor)`: hue rebuilt at the floored
/// saturation and dropped to `tone`.
pub fn lucid_container_fill(seed: [u8; 3], tone: f32, sat_floor: f32) -> [u8; 3] {
    match hsl_of(seed) {
        (Some(hue), sat, _) => {
            let rebuilt = rgb_of_hsl(hue, sat.max(sat_floor), 0.5);
            lucid_at_tone(rebuilt, tone)
        }
        (None, _, _) => lucid_at_tone(seed, tone),
    }
}

/// Lucid `Theme.withHue(c, deg)`: hue spun, tone and chroma held.
fn lucid_with_hue(rgb: [u8; 3], deg: f32) -> [u8; 3] {
    match hsl_of(rgb) {
        (Some(hue), sat, lightness) if deg != 0.0 => {
            lucid_at_tone(rgb_of_hsl(hue + deg / 360.0, sat, lightness), lucid_tone_of(rgb))
        }
        _ => rgb,
    }
}

/// Lucid `Theme.tint(c, k)`: pull a colour toward the accent hue until it
/// carries `k` of the target chroma, tone held.
fn lucid_tint(theme: &ThemePalette, rgb: [u8; 3], k: f32) -> [u8; 3] {
    if k <= 0.0 {
        return rgb;
    }
    let Some(hue) = hsl_of(theme.primary).0 else {
        return rgb;
    };
    let tone = lucid_tone_of(rgb);
    let pure = lucid_at_tone(
        rgb_of_hsl(hue, hsl_of(theme.primary).1.clamp(0.55, 1.0), 0.55),
        tone,
    );
    let head = (pure.iter().max().unwrap() - pure.iter().min().unwrap()) as f32 / 255.0;
    if head <= 0.001 {
        return rgb;
    }
    let f = (k * 0.13 / head).min(1.0);
    let mixed = std::array::from_fn(|i| {
        ((rgb[i] as f32 / 255.0) * (1.0 - f) + (pure[i] as f32 / 255.0) * f) * 255.0
    });
    lucid_at_tone(mixed.map(|c| c.round() as u8), tone)
}

/// Lucid `Theme.surface(c, tones)`: one rung of the (tinted) surface ramp.
/// `surf_tint` is the resolved preference (see `Style::resolve`).
fn lucid_surface_rung(
    theme: &ThemePalette,
    raw: [u8; 3],
    tone_shift: f32,
    surf_tint: f32,
    is_light: bool,
) -> [u8; 3] {
    let ramp_shift = if surf_tint <= 0.0 {
        0.0
    } else if is_light {
        (lucid_tone_of(theme.surface_container_lowest) - (100.0 - surf_tint * 10.0)).max(0.0)
    } else {
        -(surf_tint * 10.0)
    };
    let shaded = lucid_at_tone(raw, lucid_tone_of(raw) - (tone_shift + ramp_shift));
    lucid_tint(theme, shaded, surf_tint)
}

/// Lucid `Theme.secondary`: the primary hue walked -20 degrees, at the
/// secondary role's own tone.
pub fn lucid_secondary(theme: &ThemePalette) -> [u8; 3] {
    lucid_container_fill(
        lucid_with_hue(theme.primary, -20.0),
        lucid_tone_of(theme.secondary),
        0.22,
    )
}

/// Lucid `Theme.tertiary`: +14 degrees at tone 80 (42 in light schemes).
pub fn lucid_tertiary(theme: &ThemePalette, is_light: bool) -> [u8; 3] {
    lucid_container_fill(
        lucid_with_hue(theme.primary, 14.0),
        if is_light { 42.0 } else { 80.0 },
        0.22,
    )
}

/// Lucid `Theme.warning` (`statusHue(45)`): amber at the accent's saturation,
/// clamped to the status band.
pub fn lucid_warning(theme: &ThemePalette, is_light: bool) -> [u8; 3] {
    let sat = hsl_of(theme.primary).1.clamp(0.35, 0.75);
    lucid_at_tone(
        rgb_of_hsl(45.0 / 360.0, sat, 0.55),
        if is_light { 40.0 } else { 80.0 },
    )
}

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
        let fg_on_fill = rgba(lucid_container_fill(seed, 20.0, 0.22), 1.0);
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
    pub scale: f32,
    /// Lucid Flex brand active for the configured family (see
    /// `PaintContext::shadow_text_flex`).
    pub shadow_flex: bool,
    pub items: Vec<DrawItem>,
}

pub fn glyph_width(ch: char) -> f32 {
    match ch {
        ' ' => 0.23,
        '.' | ',' | ':' | ';' | '\'' | '`' => 0.29,
        '!' | '|' => 0.33,
        'i' | 'l' | 'I' | 'j' => 0.28,
        'f' | 't' | 'r' => 0.42,
        'm' => 0.98,
        'w' => 0.84,
        'M' | 'W' => 0.98,
        '1' => 0.42,
        '0' => 0.68,
        '0'..='9' => 0.60,
        'A'..='Z' => 0.70,
        'a'..='z' => 0.61,
        '-' => 0.36,
        '?' => 0.53,
        '·' => 0.30,
        '/' => 0.38,
        '°' => 0.36,
        '…' => 0.79,
        _ => 0.60,
    }
}

/// Approximate advance width of Google Sans Flex text. The optical-size and
/// weight adjustments keep adjacent elements (divider, year, tags) in place.
pub fn text_width(text: &str, size: f32, weight: u16) -> f32 {
    let optical = (1.0 + (14.0 - size) * 0.0035).clamp(0.9, 1.06);
    let weight_factor = (1.0 + (f32::from(weight) - 500.0) * 0.00025).clamp(0.92, 1.06);
    let base: f32 = text.chars().map(glyph_width).sum();
    0.975 * base * size * optical * weight_factor
}

/// Width estimate for tabular (`tnum`) text: every digit takes the wide
/// digit advance (the proportional table's `'1'` is narrower), plus any
/// explicit letter spacing. Used where painters lay out beside figures
/// (the digital clock's seconds/AM-PM column).
pub fn tabular_text_width(text: &str, size: f32, weight: u16, tracking_em: f32) -> f32 {
    let base: f32 = text
        .chars()
        .map(|ch| if ch == '1' { 0.60 } else { glyph_width(ch) })
        .sum();
    let optical = (1.0 + (14.0 - size) * 0.0035).clamp(0.9, 1.06);
    let weight_factor = (1.0 + (f32::from(weight) - 500.0) * 0.00025).clamp(0.92, 1.06);
    0.975 * base * size * optical * weight_factor
        + tracking_em * size * text.chars().count() as f32
}

/// Truncate `text` to `max_width` by clipping (no ellipsis): Lucid's
/// scrolling `Marquee` clips the resting start of an overflowing title
/// instead of eliding it.
pub fn fit_text_clip(text: &str, size: f32, weight: u16, max_width: f32) -> String {
    if max_width <= 0.0 || size <= 0.0 {
        return String::new();
    }
    if text_width(text, size, weight) <= max_width {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut trial = out.clone();
        trial.push(ch);
        if text_width(&trial, size, weight) > max_width {
            break;
        }
        out = trial;
    }
    out
}

pub fn fit_text(text: &str, size: f32, weight: u16, max_width: f32) -> String {
    if max_width <= 0.0 || size <= 0.0 {
        return String::new();
    }
    if text_width(text, size, weight) <= max_width {
        return text.to_string();
    }
    let ellipsis = '…';
    let mut out = String::new();
    for ch in text.chars() {
        let mut trial = out.clone();
        trial.push(ch);
        let projected =
            text_width(&trial, size, weight) + text_width(&ellipsis.to_string(), size, weight);
        if projected > max_width {
            break;
        }
        out = trial;
    }
    out.push(ellipsis);
    out
}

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
        self.styled_text_at(x, center_y, text, size, weight, color, anchor, max_width, false, None);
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
        self.styled_text_at(x, center_y, text, size, weight, color, anchor, max_width, true, None);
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
        self.styled_text_at(x, center_y, clipped, size, weight, color, anchor, None, false, None);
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
        if v < 0.999 && track_color[3] > 0.0 {
            let steps = 64usize;
            let pts: Vec<(f32, f32)> = (0..=steps)
                .map(|i| point(360.0 * i as f32 / steps as f32, r))
                .collect();
            self.items.push(DrawItem::Polyline {
                points: pts,
                width: thickness,
                color: track_color,
                closed: false,
                fill: None,
                fallback: None,
            });
        }
        if v <= 0.001 {
            return;
        }
        let gap_deg = if v >= 0.999 {
            0.0
        } else {
            ((thickness * 2.0 + 4.0) / circ * 360.0).min(18.0)
        };
        let sweep = (v * 360.0 - gap_deg).max(0.0);
        let wavelength = thickness * 3.75;
        let wave_count = (circ / wavelength.max(1.0)).round().clamp(6.0, 14.0);
        let wave_on = wavy && d >= self.u(72.0);
        let amp = if wave_on { thickness * 0.4 } else { 0.0 };
        let steps = (wave_count.max(1.0) * 14.0).max(16.0) as usize;
        let mut pts = Vec::new();
        let mut i = 0usize;
        loop {
            let frac = i as f32 / steps as f32;
            let angle = frac * sweep;
            if angle > sweep {
                break;
            }
            let wobble = if amp > 0.0 {
                amp * (wave_count * angle.to_radians()).sin()
            } else {
                0.0
            };
            pts.push(point(angle, r + wobble));
            if frac >= 1.0 {
                break;
            }
            i += 1;
            if i > steps + 1 {
                break;
            }
        }
        if pts.len() >= 2 && color[3] > 0.0 {
            self.items.push(DrawItem::Polyline {
                points: pts,
                width: thickness,
                color,
                closed: false,
                fill: None,
                fallback: None,
            });
        }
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
            x, y, text, size, weight, color, anchor, max_width, shadow_text, false, None,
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
        });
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

