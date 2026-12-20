// SPDX-License-Identifier: LicenseRef-Unknown
//! Lucid `AuthCard` policykit dialog rendered into a Bwliss scene.

use bwliss_shell::look::LookConfig;
use bwliss_shell::shapes::MaterialShape;
use bwliss_shell::theme::ThemePalette;

use crate::polkit::{glyph_symbol, PolkitIdentity, PolkitSnapshot};
use crate::render::{
    line_height, text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor,
};

/// `AuthCard.qml`'s authored width in logical pixels.
pub const CARD_WIDTH_DP: f32 = 452.0;

/// Rectangle used for pointer hit testing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolkitHitBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PolkitHitBox {
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }
}

/// Alias for callers that use the notification UI's `HitBox` name.
pub type HitBox = PolkitHitBox;

/// Pointer or keyboard action returned by [`PolkitUi::hit`] and hit-box
/// inspection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolkitUiHit {
    /// Submit the typed response (`Authenticate`).
    Submit,
    /// Cancel/dismiss the request (`Cancel`, Escape, or a click outside).
    Cancel,
    /// Toggle password visibility.
    ToggleSecret,
    /// Select an identity by index (multi-user chips).
    PickIdentity(usize),
    /// Expand/collapse the Details rows.
    ToggleDetails,
    /// Keyboard text input (the shell owns the text buffer).
    KeyChar(char),
    /// Keyboard backspace.
    Backspace,
    /// Card surface swallows clicks without cancelling.
    Noop,
}

/// Built dialog scene and hit regions.
pub struct PolkitUi {
    pub scene: Scene,
    hits: Vec<(PolkitHitBox, PolkitUiHit)>,
    card_bounds: PolkitHitBox,
}

impl PolkitUi {
    /// Topmost hit at `(x, y)`; controls pushed later win over the card and
    /// the dimmed outside area.
    pub fn hit(&self, x: f32, y: f32) -> Option<PolkitUiHit> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| hit.clone())
    }

    pub fn hit_boxes(&self) -> impl Iterator<Item = (PolkitHitBox, &PolkitUiHit)> {
        self.hits.iter().map(|(rect, hit)| (*rect, hit))
    }

    pub fn card_bounds(&self) -> PolkitHitBox {
        self.card_bounds
    }
}

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn mix_color(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn dim(color: Rgba, opacity: f32) -> Rgba {
    with_alpha(color, color[3] * opacity.clamp(0.0, 1.0))
}

fn fs(look: &LookConfig, px: f32) -> f32 {
    look.fs(px).max(1.0)
}

fn theme_is_light(theme: &ThemePalette) -> bool {
    let luma = 0.2126 * f32::from(theme.surface[0])
        + 0.7152 * f32::from(theme.surface[1])
        + 0.0722 * f32::from(theme.surface[2]);
    luma > 127.5
}

fn success_color(theme: &ThemePalette) -> Rgba {
    let t = theme.tertiary;
    let greenish =
        t[1] > t[0].saturating_add(8) && t[1] > t[2].saturating_add(8);
    if greenish {
        rgba(t, 1.0)
    } else if theme_is_light(theme) {
        rgba([0x2e, 0x7d, 0x32], 1.0)
    } else {
        rgba([0x8b, 0xd8, 0x9a], 1.0)
    }
}

fn subtext_dim(theme: &ThemePalette) -> Rgba {
    mix_color(
        rgba(theme.on_surface_variant, 1.0),
        rgba(theme.surface_container, 1.0),
        0.28,
    )
}

fn outline_color(theme: &ThemePalette) -> Rgba {
    mix_color(
        rgba(theme.outline_variant, 1.0),
        rgba(theme.outline, 1.0),
        0.35,
    )
}

fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * 0.56
}

fn wrap_text(text: &str, max_width: f32, size: f32, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    let char_w = (size * 0.56).max(1.0);
    let max_chars = ((max_width / char_w).floor() as usize).max(1);
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.lines() {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            if word.chars().count() > max_chars {
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                }
                let chars: Vec<char> = word.chars().collect();
                for chunk in chars.chunks(max_chars) {
                    lines.push(chunk.iter().collect());
                }
                continue;
            }
            let extra = if current.is_empty() { 0 } else { 1 };
            if current.chars().count() + extra + word.chars().count() <= max_chars {
                if extra == 1 {
                    current.push(' ');
                }
                current.push_str(word);
            } else {
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                }
                current.push_str(word);
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    let hidden = lines.len() > max_lines;
    lines.truncate(max_lines);
    if hidden {
        if let Some(last) = lines.last_mut() {
            let mut chars: Vec<char> = last.chars().collect();
            if chars.len() >= max_chars && max_chars > 0 {
                chars.truncate(max_chars.saturating_sub(1));
            }
            chars.push('…');
            *last = chars.into_iter().collect();
        }
    }
    lines
}

fn elide_right(text: &str, max_width: f32, size: f32) -> String {
    let char_w = (size * 0.56).max(1.0);
    let cap = (((max_width + 0.5) / char_w).floor() as usize).max(1);
    let count = text.chars().count();
    if count <= cap {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(cap.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn elide_middle(text: &str, max_width: f32, size: f32) -> String {
    let char_w = (size * 0.56).max(1.0);
    let cap = (((max_width + 0.5) / char_w).floor() as usize).max(1);
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= cap {
        return text.to_owned();
    }
    if cap <= 1 {
        return "…".to_owned();
    }
    let keep = cap - 1;
    let head_len = keep / 2;
    let tail_len = keep - head_len;
    let mut out: String = chars.iter().take(head_len).collect();
    out.push('…');
    out.extend(chars.iter().skip(chars.len() - tail_len));
    out
}

fn initials(identity: &PolkitIdentity) -> String {
    let src = if !identity.display_name.is_empty() {
        identity.display_name.as_str()
    } else {
        identity.name.as_str()
    };
    let parts: Vec<&str> = src
        .trim()
        .split(|ch: char| ch.is_whitespace() || matches!(ch, '.' | '_' | '-'))
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return "?".to_owned();
    }
    if parts.len() == 1 {
        let letters: String = parts[0].chars().take(2).collect();
        return letters.to_uppercase();
    }
    let first = parts[0].chars().next().unwrap_or('?');
    let last = parts[parts.len() - 1].chars().next().unwrap_or('?');
    let mut out = String::new();
    out.extend(first.to_uppercase());
    out.extend(last.to_uppercase());
    out
}

fn prompt_label(prompt: &str) -> String {
    let trimmed = prompt.trim_end();
    let trimmed = trimmed.strip_suffix(':').unwrap_or(trimmed).trim_end();
    if trimmed.is_empty() {
        "Password".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn back_out(t: f32, overshoot: f32) -> f32 {
    let c1 = overshoot;
    let c3 = c1 + 1.0;
    let u = t - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        let u = -2.0 * t + 2.0;
        1.0 - u * u * u / 2.0
    }
}

/// Build the auth modal scene and its hit regions.
///
/// `error_shake` is the horizontal pill offset in logical pixels (matching
/// `AuthCard.qml`'s `shakeOffset` keyframes), and `secret_visible` is the
/// reveal button state for secret prompts.  When `snapshot.open` is false the
/// returned scene is empty.
#[allow(clippy::too_many_arguments)]
pub fn build_polkit_ui(
    snapshot: &PolkitSnapshot,
    typed: &str,
    focus: bool,
    error_shake: f32,
    details_open: bool,
    secret_visible: bool,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
) -> PolkitUi {
    let mut scene = Scene::new([0.0; 4]);
    let mut hits: Vec<(PolkitHitBox, PolkitUiHit)> = Vec::new();
    let empty_card = PolkitHitBox {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };
    if !snapshot.open {
        return PolkitUi {
            scene,
            hits,
            card_bounds: empty_card,
        };
    }
    let width = width.max(1.0);
    let height = height.max(1.0);
    let error_shake = if error_shake.is_finite() {
        error_shake
    } else {
        0.0
    };

    // --- Typography and fixed metrics -------------------------------------
    let pad = look.dp(28.0);
    let gap = look.dp(14.0);
    let inner_gap_small = look.dp(8.0);
    let label_md = fs(look, 12.0);
    let title_lg = fs(look, 19.0);
    let title_md = fs(look, 16.0);
    let body_lg = fs(look, 15.0);
    let body_md = fs(look, 13.0);
    let body_sm = fs(look, 12.0);
    let label_lg = fs(look, 13.0);
    let label_sm = fs(look, 11.0);

    let card_w = look
        .dp(CARD_WIDTH_DP)
        .min((width - look.dp(24.0)).max(1.0))
        .max(1.0);
    let card_x = ((width - card_w) * 0.5).round();
    let inner_w = (card_w - pad * 2.0).max(1.0);

    let colors = Colors {
        card: with_alpha(
            rgba(theme.surface_container, 1.0),
            if look.glass_alpha.is_finite() {
                look.glass_alpha.clamp(0.0, 1.0)
            } else {
                1.0
            },
        ),
        text: rgba(theme.on_surface, 1.0),
        subtext: rgba(theme.on_surface_variant, 1.0),
        subtext_dim: subtext_dim(theme),
        accent: rgba(theme.primary, 1.0),
        on_accent: rgba(theme.on_primary, 1.0),
        accent_container: rgba(theme.primary_container, 1.0),
        on_accent_container: rgba(theme.on_primary_container, 1.0),
        bg_low: rgba(theme.surface_container_low, 1.0),
        bg_tile: rgba(theme.surface_container_high, 1.0),
        bg_high: rgba(theme.surface_container_highest, 1.0),
        outline: outline_color(theme),
        error: rgba(theme.error, 1.0),
        success: success_color(theme),
    };

    // --- Text wrapping and pre-measurement --------------------------------
    let headline = if snapshot.title.is_empty() {
        "Authentication required".to_owned()
    } else {
        snapshot.title.clone()
    };
    let badge_size = look.dp(52.0);
    let header_gap = look.dp(16.0);
    let col_x = pad + badge_size + header_gap;
    let col_w = (inner_w - (badge_size + header_gap)).max(40.0);
    let headline_lines = wrap_text(&headline, col_w, title_lg, 2);
    let headline_label = "Authentication required";
    let label_h = line_height(label_md);
    let title_h = headline_lines.len() as f32 * line_height(title_lg);
    let header_col_h = label_h + look.dp(3.0) + title_h;
    let header_h = badge_size.max(header_col_h);

    let body_line_h = body_md * 1.35;
    let has_message = !snapshot.message.is_empty();
    let message_lines = if has_message {
        wrap_text(&snapshot.message, inner_w, body_md, usize::MAX)
    } else {
        Vec::new()
    };
    let message_h = message_lines.len() as f32 * body_line_h;

    let selected_identity = snapshot.identities.get(snapshot.identity_index);
    let has_identity = selected_identity.is_some();
    let multi_user = snapshot.identities.len() > 1;
    let identity_label = if multi_user {
        "Continue as"
    } else {
        "Signing in as"
    };
    let identity_label_h = line_height(label_sm);
    let chip_h = look.dp(40.0);
    let chip_gap = look.dp(8.0);
    let mut chip_layout: Vec<(usize, (f32, f32, f32, f32))> = Vec::new();
    let mut flow_h = 0.0;
    if has_identity && multi_user {
        let mut cursor_x = 0.0;
        let mut cursor_y = 0.0;
        let avatar = look.dp(26.0);
        for (index, identity) in snapshot.identities.iter().enumerate() {
            let label = identity.label();
            let label_w = text_width(label, body_md).max(1.0);
            let chip_w = avatar + look.dp(9.0) + label_w + look.dp(26.0);
            if cursor_x > 0.0 && cursor_x + chip_w > inner_w + 0.5 {
                cursor_x = 0.0;
                cursor_y += chip_h + chip_gap;
            }
            chip_layout.push((index, (cursor_x, cursor_y, chip_w, chip_h)));
            cursor_x += chip_w + chip_gap;
        }
        flow_h = if chip_layout.is_empty() {
            0.0
        } else {
            cursor_y + chip_h
        };
    }
    let identity_content_h = if multi_user {
        flow_h
    } else {
        look.dp(28.0)
    };
    let identity_h = if has_identity {
        identity_label_h + inner_gap_small + identity_content_h
    } else {
        0.0
    };

    let pill_h = look.dp(50.0);
    let btn_h = look.dp(40.0);
    let status_text = if !snapshot.error_text.is_empty() {
        snapshot.error_text.clone()
    } else if !snapshot.info_text.is_empty() {
        snapshot.info_text.clone()
    } else if snapshot.busy {
        "Checking with the authentication service…".to_owned()
    } else {
        String::new()
    };
    let status_h = if status_text.is_empty() {
        0.0
    } else {
        look.dp(18.0)
    };

    let detail_size = body_sm;
    let detail_line_h = line_height(detail_size);
    let detail_spacing = look.dp(4.0);
    let mut detail_rows: Vec<(String, bool)> = Vec::new(); // (text, middle_elide)
    if details_open {
        detail_rows.push((format!("Action  {}", snapshot.action_id), true));
        if !snapshot.vendor.is_empty() {
            detail_rows.push((format!("Vendor  {}", snapshot.vendor), false));
        }
    }
    let details_h = if details_open && !detail_rows.is_empty() {
        detail_rows.len() as f32 * detail_line_h
            + (detail_rows.len().saturating_sub(1)) as f32 * detail_spacing
    } else {
        0.0
    };

    // Vertical layout — mirrors the QML Column's spacing, including the
    // zero-height status and details items when empty/collapsed.
    let mut cursor_y = 0.0_f32;
    let header_y = cursor_y;
    cursor_y += header_h;
    let mut message_y = None;
    if has_message {
        cursor_y += gap;
        message_y = Some(cursor_y);
        cursor_y += message_h;
    }
    let mut identity_y = None;
    if has_identity {
        cursor_y += gap;
        identity_y = Some(cursor_y);
        cursor_y += identity_h;
    }
    cursor_y += gap;
    let pill_y = cursor_y;
    cursor_y += pill_h;
    cursor_y += gap;
    let status_y = cursor_y;
    cursor_y += status_h;
    cursor_y += gap;
    let actions_y = cursor_y;
    cursor_y += btn_h;
    cursor_y += gap;
    let details_y = cursor_y;
    cursor_y += details_h;
    let body_h = cursor_y;
    let card_h = body_h + pad * 2.0;
    let card_y = ((height - card_h) * 0.5).round();
    let card_bounds = PolkitHitBox {
        x: card_x,
        y: card_y,
        w: card_w,
        h: card_h,
    };
    let body_x = card_x + pad;
    let body_top = card_y + pad;

    // --- Scrim and card ---------------------------------------------------
    scene.rect(0.0, 0.0, width, height, rgba(theme.shadow, 0.55));
    hits.push((
        PolkitHitBox {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        },
        PolkitUiHit::Cancel,
    ));
    scene.round_rect(
        card_x,
        card_y,
        card_w,
        card_h,
        look.rad(28.0),
        colors.card,
    );
    hits.push((card_bounds, PolkitUiHit::Noop));

    // --- Granted check state ---------------------------------------------
    if snapshot.granted {
        let circle = look.dp(60.0);
        let title_size = title_md;
        let col_h = circle + gap + line_height(title_size);
        let top = card_y + (card_h - col_h) * 0.5;
        let cx = card_x + card_w * 0.5;
        let cy = top + circle * 0.5;
        scene.circle(cx, cy, circle * 0.5, with_alpha(colors.success, 0.18));
        let symbol_size = (look.dp(30.0) * 1.1).round().max(1.0);
        scene.text_anchored(
            cx,
            text_vcenter(cy, symbol_size),
            "check",
            symbol_size,
            400,
            colors.success,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        if let Some(last) = scene.texts.last_mut() {
            last.symbol_filled = true;
        }
        scene.text_anchored(
            cx,
            top + circle + gap,
            "Authorised",
            title_size,
            520,
            colors.text,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        return PolkitUi {
            scene,
            hits,
            card_bounds,
        };
    }

    // --- Header -----------------------------------------------------------
    let badge_x = body_x;
    let badge_y = body_top + header_y;
    let badge_rotation = if snapshot.busy { 40.0 } else { 0.0 };
    scene.material_shape_rotated(
        badge_x,
        badge_y,
        badge_size,
        badge_size,
        MaterialShape::Cookie9Sided,
        badge_rotation,
        colors.accent_container,
    );
    let glyph_size = (look.dp(26.0) * 1.1).round().max(1.0);
    let glyph_x = badge_x + badge_size * 0.5;
    let glyph_y = badge_y + badge_size * 0.5;
    scene.text_anchored(
        glyph_x,
        text_vcenter(glyph_y, glyph_size),
        glyph_symbol(snapshot.glyph),
        glyph_size,
        400,
        colors.on_accent_container,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.symbol_filled = true;
    }

    let header_text_x = body_x + col_x;
    let col_top = body_top + header_y + (header_h - header_col_h) * 0.5;
    scene.text(
        header_text_x,
        col_top,
        headline_label,
        label_md,
        520,
        colors.accent,
        FontFamily::Sans,
    );
    let mut title_y = col_top + label_h + look.dp(3.0);
    for line in &headline_lines {
        scene.text(
            header_text_x,
            title_y,
            line.clone(),
            title_lg,
            520,
            colors.text,
            FontFamily::Sans,
        );
        title_y += line_height(title_lg);
    }

    // --- Message ----------------------------------------------------------
    if let Some(message_y) = message_y {
        let mut line_y = body_top + message_y;
        for line in &message_lines {
            scene.text(
                body_x,
                line_y,
                line.clone(),
                body_md,
                420,
                colors.subtext,
                FontFamily::Sans,
            );
            line_y += body_line_h;
        }
    }

    // --- Identity ---------------------------------------------------------
    if let Some(identity_y) = identity_y {
        let id_y = body_top + identity_y;
        scene.text(
            body_x,
            id_y,
            identity_label,
            label_sm,
            420,
            colors.subtext_dim,
            FontFamily::Sans,
        );
        let content_y = id_y + identity_label_h + inner_gap_small;
        if multi_user {
            let avatar = look.dp(26.0);
            let avatar_text = (avatar * 0.38).round().max(1.0);
            for &(index, (rel_x, rel_y, chip_w, chip_h)) in &chip_layout {
                let Some(identity) = snapshot.identities.get(index) else {
                    continue;
                };
                let x = body_x + rel_x;
                let y = content_y + rel_y;
                let active = index == snapshot.identity_index;
                let radius = chip_h * 0.5;
                if active {
                    scene.round_rect(x, y, chip_w, chip_h, radius, colors.accent_container);
                } else {
                    scene.outlined_round_rect(
                        x,
                        y,
                        chip_w,
                        chip_h,
                        radius,
                        1.0,
                        colors.bg_tile,
                        colors.outline,
                    );
                }
                let avatar_x = x + look.dp(13.0);
                let avatar_cy = y + chip_h * 0.5;
                let avatar_cx = avatar_x + avatar * 0.5;
                scene.circle(
                    avatar_cx,
                    avatar_cy,
                    avatar * 0.5,
                    colors.accent_container,
                );
                scene.text_anchored(
                    avatar_cx,
                    text_vcenter(avatar_cy, avatar_text),
                    initials(identity),
                    avatar_text,
                    600,
                    colors.on_accent_container,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
                let name_x = avatar_x + avatar + look.dp(9.0);
                let name_max_w = (x + chip_w - look.dp(13.0) - name_x).max(1.0);
                let label = elide_right(identity.label(), name_max_w, body_md);
                scene.text(
                    name_x,
                    text_vcenter(avatar_cy, body_md),
                    label,
                    body_md,
                    if active { 520 } else { 420 },
                    if active {
                        colors.on_accent_container
                    } else {
                        colors.text
                    },
                    FontFamily::Sans,
                );
                hits.push((
                    PolkitHitBox {
                        x,
                        y,
                        w: chip_w,
                        h: chip_h,
                    },
                    PolkitUiHit::PickIdentity(index),
                ));
            }
        } else if let Some(identity) = selected_identity {
            let avatar = look.dp(28.0);
            let avatar_text = (avatar * 0.38).round().max(1.0);
            let avatar_cx = body_x + avatar * 0.5;
            let avatar_cy = content_y + avatar * 0.5;
            scene.circle(
                avatar_cx,
                avatar_cy,
                avatar * 0.5,
                colors.accent_container,
            );
            scene.text_anchored(
                avatar_cx,
                text_vcenter(avatar_cy, avatar_text),
                initials(identity),
                avatar_text,
                600,
                colors.on_accent_container,
                FontFamily::Sans,
                TextAnchor::Center,
            );
            let name_x = body_x + avatar + look.dp(9.0);
            let name = elide_right(
                identity.label(),
                (body_x + inner_w - name_x).max(1.0),
                body_md,
            );
            scene.text(
                name_x,
                text_vcenter(avatar_cy, body_md),
                name,
                body_md,
                420,
                colors.text,
                FontFamily::Sans,
            );
        }
    }

    // --- Password pill ----------------------------------------------------
    let pill_scale = if focus { 1.015 } else { 1.0 };
    let pill_opacity = if snapshot.busy && typed.is_empty() {
        0.6
    } else {
        1.0
    };
    let pill_w = inner_w * pill_scale;
    let pill_h_scaled = pill_h * pill_scale;
    let pill_y_abs = body_top + pill_y;
    let pill_x = body_x + (inner_w - pill_w) * 0.5 + error_shake;
    let pill_top = pill_y_abs + (pill_h - pill_h_scaled) * 0.5;
    let pill_radius = look.dp(25.0);
    let pill_cy = pill_top + pill_h_scaled * 0.5;
    let has_error = !snapshot.error_text.is_empty();
    let pill_fill = if has_error {
        rgba(theme.error, 0.14)
    } else if focus {
        colors.bg_high
    } else {
        colors.bg_low
    };
    scene.round_rect(
        pill_x,
        pill_top,
        pill_w,
        pill_h_scaled,
        pill_radius,
        dim(pill_fill, pill_opacity),
    );
    let ring_opacity = if has_error {
        0.55
    } else if focus {
        0.55
    } else {
        0.0
    };
    if ring_opacity > 0.0 {
        let ring_color = if has_error {
            colors.error
        } else {
            colors.accent
        };
        let expand = look.dp(3.0);
        scene.outlined_round_rect(
            pill_x - expand,
            pill_top - expand,
            pill_w + expand * 2.0,
            pill_h_scaled + expand * 2.0,
            pill_radius + expand,
            1.5,
            [0.0; 4],
            dim(ring_color, ring_opacity * pill_opacity),
        );
    }

    let key_margin = look.dp(18.0) * pill_scale;
    let key_size = look.dp(19.0) * pill_scale;
    let key_symbol = (key_size * 1.1).round().max(1.0);
    let key_cx = pill_x + key_margin + key_size * 0.5;
    let key_color = if has_error {
        colors.error
    } else {
        colors.subtext_dim
    };
    scene.text_anchored(
        key_cx,
        text_vcenter(pill_cy, key_symbol),
        "key",
        key_symbol,
        400,
        dim(key_color, pill_opacity),
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.symbol_filled = true;
    }
    let key_right = pill_x + key_margin + key_size;
    let text_x = key_right + look.dp(12.0) * pill_scale;
    let right_margin = (if snapshot.secret {
        look.dp(48.0)
    } else {
        look.dp(18.0)
    }) * pill_scale;
    let input_right = pill_x + pill_w - right_margin;
    let input_w = (input_right - text_x).max(1.0);

    if typed.is_empty() {
        let label = prompt_label(&snapshot.prompt);
        let label = elide_right(&label, input_w, body_lg);
        let color = if focus {
            colors.subtext
        } else {
            colors.subtext_dim
        };
        scene.text(
            text_x,
            text_vcenter(pill_cy, body_lg),
            label,
            body_lg,
            420,
            dim(color, pill_opacity),
            FontFamily::Sans,
        );
    } else {
        let secret_mode = snapshot.secret && !secret_visible;
        let text_color = if has_error {
            colors.error
        } else {
            colors.text
        };
        if secret_mode {
            let count = typed.chars().count();
            let pitch = look.dp(16.0) * pill_scale;
            let dot_r = (look.dp(6.0) * pill_scale).max(1.5);
            let echo_right = pill_x + pill_w - look.dp(46.0) * pill_scale;
            let available = (echo_right - text_x).max(0.0);
            if count > 0 && available >= pitch {
                let max_dots = ((available / pitch).floor() as usize).max(1);
                let shown = count.min(max_dots);
                let start_x = if count > max_dots {
                    echo_right - shown as f32 * pitch
                } else {
                    text_x
                };
                let color = dim(text_color, pill_opacity);
                for i in 0..shown {
                    let cx = start_x + pitch * (i as f32) + pitch * 0.5;
                    scene.circle(cx, pill_cy, dot_r, color);
                }
            }
        } else {
            let char_w = (body_lg * 0.56).max(1.0);
            let count = typed.chars().count();
            let max_chars = ((input_w / char_w).floor() as usize).max(1);
            let shown: String = if count > max_chars {
                typed.chars().skip(count - max_chars).collect()
            } else {
                typed.to_owned()
            };
            let shown_count = shown.chars().count();
            scene.text(
                text_x,
                text_vcenter(pill_cy, body_lg),
                shown,
                body_lg,
                420,
                dim(text_color, pill_opacity),
                FontFamily::Sans,
            );
            if focus && !snapshot.secret && !snapshot.busy {
                let cursor_x =
                    text_x + (shown_count as f32 * char_w).min(input_w) + look.dp(1.0);
                let cursor_h = body_lg * 1.25;
                let cursor_w = look.dp(2.0).max(1.5);
                scene.round_rect(
                    cursor_x,
                    pill_cy - cursor_h * 0.5,
                    cursor_w,
                    cursor_h,
                    1.0,
                    dim(colors.accent, pill_opacity),
                );
            }
        }
    }

    if snapshot.secret {
        let btn_size = look.dp(36.0) * pill_scale;
        let btn_x = pill_x + pill_w - look.dp(7.0) * pill_scale - btn_size;
        let btn_y = pill_top + (pill_h_scaled - btn_size) * 0.5;
        let icon_name = if secret_visible {
            "visibility"
        } else {
            "visibility_off"
        };
        let icon_size = (look.dp(19.0) * 1.08 * pill_scale).round().max(1.0);
        scene.text_anchored(
            btn_x + btn_size * 0.5,
            text_vcenter(pill_cy, icon_size),
            icon_name,
            icon_size,
            400,
            dim(colors.subtext, pill_opacity),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        hits.push((
            PolkitHitBox {
                x: btn_x,
                y: btn_y,
                w: btn_size,
                h: btn_size,
            },
            PolkitUiHit::ToggleSecret,
        ));
    }

    // --- Status line ------------------------------------------------------
    if !status_text.is_empty() {
        let status_abs = body_top + status_y;
        let line = elide_right(&status_text, inner_w, body_sm);
        let color = if has_error {
            colors.error
        } else {
            colors.subtext_dim
        };
        scene.text(
            body_x,
            status_abs + (status_h - line_height(body_sm)) * 0.5,
            line,
            body_sm,
            420,
            color,
            FontFamily::Sans,
        );
    }

    // --- Details head and actions ----------------------------------------
    let row_cy = body_top + actions_y + btn_h * 0.5;
    let details_label = "Details";
    let details_text_w = text_width(details_label, body_sm);
    let chevron_size = look.dp(16.0);
    scene.text(
        body_x,
        text_vcenter(row_cy, body_sm),
        details_label,
        body_sm,
        420,
        colors.subtext_dim,
        FontFamily::Sans,
    );
    let chevron_x = body_x + details_text_w + look.dp(4.0);
    scene.text_anchored(
        chevron_x + chevron_size * 0.5,
        text_vcenter(row_cy, chevron_size),
        if details_open {
            "expand_more"
        } else {
            "chevron_right"
        },
        chevron_size,
        400,
        colors.subtext_dim,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let details_hit_w = details_text_w + look.dp(4.0) + chevron_size + look.dp(14.0);
    hits.push((
        PolkitHitBox {
            x: body_x,
            y: body_top + actions_y,
            w: details_hit_w,
            h: btn_h,
        },
        PolkitUiHit::ToggleDetails,
    ));

    let cancel_label = "Cancel";
    let auth_label = "Authenticate";
    let cancel_w = text_width(cancel_label, label_lg) + look.dp(26.0);
    let auth_w = text_width(auth_label, label_lg) + look.dp(46.0);
    let action_spacing = look.dp(8.0);
    let actions_w = cancel_w + action_spacing + auth_w;
    let actions_x = body_x + inner_w - actions_w;
    let btn_radius = look.pill(btn_h);

    // Cancel: text button.
    scene.text_anchored(
        actions_x + cancel_w * 0.5,
        text_vcenter(row_cy, label_lg),
        cancel_label,
        label_lg,
        520,
        colors.text,
        FontFamily::Sans,
        TextAnchor::Center,
    );
    hits.push((
        PolkitHitBox {
            x: actions_x,
            y: body_top + actions_y,
            w: cancel_w,
            h: btn_h,
        },
        PolkitUiHit::Cancel,
    ));

    // Authenticate: filled button.
    let can_submit = !snapshot.busy && !typed.is_empty();
    let auth_opacity = if can_submit { 1.0 } else { 0.38 };
    let auth_x = actions_x + cancel_w + action_spacing;
    scene.round_rect(
        auth_x,
        body_top + actions_y,
        auth_w,
        btn_h,
        btn_radius,
        dim(colors.accent, auth_opacity),
    );
    scene.text_anchored(
        auth_x + auth_w * 0.5,
        text_vcenter(row_cy, label_lg),
        auth_label,
        label_lg,
        520,
        dim(colors.on_accent, auth_opacity),
        FontFamily::Sans,
        TextAnchor::Center,
    );
    if can_submit {
        hits.push((
            PolkitHitBox {
                x: auth_x,
                y: body_top + actions_y,
                w: auth_w,
                h: btn_h,
            },
            PolkitUiHit::Submit,
        ));
    }

    // --- Details rows -----------------------------------------------------
    if details_open && !detail_rows.is_empty() {
        let mut row_y = body_top + details_y;
        for (text, middle) in &detail_rows {
            let label = if *middle {
                elide_middle(text, inner_w, detail_size)
            } else {
                elide_right(text, inner_w, detail_size)
            };
            scene.text(
                body_x,
                row_y,
                label,
                detail_size,
                420,
                colors.subtext_dim,
                FontFamily::Sans,
            );
            row_y += detail_line_h + detail_spacing;
        }
    }

    PolkitUi {
        scene,
        hits,
        card_bounds,
    }
}

struct Colors {
    card: Rgba,
    text: Rgba,
    subtext: Rgba,
    subtext_dim: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    accent_container: Rgba,
    on_accent_container: Rgba,
    bg_low: Rgba,
    bg_tile: Rgba,
    bg_high: Rgba,
    outline: Rgba,
    error: Rgba,
    success: Rgba,
}

/// Scale/blur/fade entrance for an already built dialog.  `progress` runs
/// from 0 (just appearing) to 1 (settled); the settled scene is returned
/// unchanged for progress >= 1.
pub fn polkit_entrance_scene(ui: &PolkitUi, progress: f32, look: &LookConfig) -> Scene {
    let progress = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if progress >= 1.0 {
        return ui.scene.clone();
    }
    let card = ui.card_bounds;
    let origin = (card.cx(), card.cy());
    let scale = 0.9 + 0.1 * back_out(progress, 0.7);
    let mut scene = Scene::new([0.0; 4]);
    scene.append_scaled_transformed(&ui.scene, origin, scale, (0.0, 0.0), progress);
    let blur = (1.0 - progress) * look.dp(16.0);
    if blur > 0.25 {
        scene = scene.blurred(blur);
    }
    scene
}

/// Total duration of `AuthCard.qml`'s refusal shake animation.
pub fn polkit_shake_duration_ms(look: &LookConfig) -> f32 {
    look.ms(45.0) + look.ms(90.0) + look.ms(90.0) + look.ms(90.0) + look.ms(60.0)
}

/// Horizontal pill offset for the refusal shake at `elapsed_ms`, in logical
/// pixels.  Mirrors the five `NumberAnimation` steps in `AuthCard.qml`
/// (`-6`, `6`, `-4`, `4`, `0`).
pub fn polkit_shake_offset(elapsed_ms: f32, look: &LookConfig) -> f32 {
    if !elapsed_ms.is_finite() || elapsed_ms <= 0.0 {
        return 0.0;
    }
    let segments = [
        (look.ms(45.0), -6.0, 0u8),
        (look.ms(90.0), 6.0, 1u8),
        (look.ms(90.0), -4.0, 1u8),
        (look.ms(90.0), 4.0, 1u8),
        (look.ms(60.0), 0.0, 0u8),
    ];
    let mut t = elapsed_ms;
    let mut from = 0.0_f32;
    for (duration, to, easing) in segments {
        if duration <= 0.0 {
            from = to;
            continue;
        }
        if t < duration {
            let f = (t / duration).clamp(0.0, 1.0);
            let eased = if easing == 0 {
                ease_out_cubic(f)
            } else {
                ease_in_out_cubic(f)
            };
            return from + (to - from) * eased;
        }
        t -= duration;
        from = to;
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::polkit::PolkitSnapshot;

    fn identity(uid: u32, name: &str, display: &str) -> PolkitIdentity {
        PolkitIdentity {
            name: name.to_owned(),
            display_name: display.to_owned(),
            uid: Some(uid),
            is_group: false,
            string: format!("unix-user:{uid}"),
        }
    }

    fn snapshot() -> PolkitSnapshot {
        PolkitSnapshot {
            registered: true,
            open: true,
            granted: false,
            busy: false,
            prompting: true,
            prompt: "Password:".to_owned(),
            secret: true,
            message: "Authentication is needed to run “/usr/bin/foo” as the super user"
                .to_owned(),
            action_id: "org.freedesktop.policykit.exec".to_owned(),
            title: "Run a program as another user".to_owned(),
            vendor: "The polkit project".to_owned(),
            icon_hint: String::new(),
            glyph: "terminal",
            identities: vec![identity(1000, "miles", "Miles Example")],
            identity_index: 0,
            error_text: String::new(),
            info_text: String::new(),
        }
    }

    fn hit_center(rect: PolkitHitBox) -> (f32, f32) {
        (rect.cx(), rect.cy())
    }

    #[test]
    fn hits_cover_outside_card_controls_and_details() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let snap = snapshot();
        let ui = build_polkit_ui(
            &snap, "hunter2", true, 0.0, true, false, &theme, &look, 900.0, 700.0,
        );
        assert_eq!(ui.hit(1.0, 1.0), Some(PolkitUiHit::Cancel));
        let card = ui.card_bounds();
        assert_eq!(
            ui.hit(card.x + 4.0, card.y + 4.0),
            Some(PolkitUiHit::Noop)
        );
        assert!(ui.card_bounds().h > look.dp(200.0));

        let mut saw_submit = false;
        let mut saw_cancel = false;
        let mut saw_secret = false;
        let mut saw_details = false;
        for (rect, hit) in ui.hit_boxes() {
            let (x, y) = hit_center(rect);
            match hit {
                PolkitUiHit::Submit => {
                    saw_submit = true;
                    assert_eq!(ui.hit(x, y), Some(PolkitUiHit::Submit));
                }
                PolkitUiHit::Cancel if rect.w < 400.0 => {
                    saw_cancel = true;
                    assert_eq!(ui.hit(x, y), Some(PolkitUiHit::Cancel));
                }
                PolkitUiHit::ToggleSecret => {
                    saw_secret = true;
                    assert_eq!(ui.hit(x, y), Some(PolkitUiHit::ToggleSecret));
                }
                PolkitUiHit::ToggleDetails => {
                    saw_details = true;
                    assert_eq!(ui.hit(x, y), Some(PolkitUiHit::ToggleDetails));
                }
                _ => {}
            }
        }
        assert!(saw_submit && saw_cancel && saw_secret && saw_details);
        assert!(ui.scene.texts.iter().any(|text| text.text == "Details"));
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text.starts_with("Action  org.freedesktop.policykit.exec")));
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text.starts_with("Vendor  The polkit project")));
    }

    #[test]
    fn empty_typed_disables_submit_and_multiclips_pick_identity() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut snap = snapshot();
        snap.identities = vec![
            identity(1000, "miles", "Miles Example"),
            identity(0, "root", "Root User"),
        ];
        let ui = build_polkit_ui(
            &snap, "", true, 0.0, false, false, &theme, &look, 900.0, 700.0,
        );
        assert!(!ui
            .hit_boxes()
            .any(|(_, hit)| matches!(hit, PolkitUiHit::Submit)));
        let mut picked_second = false;
        for (rect, hit) in ui.hit_boxes() {
            if let PolkitUiHit::PickIdentity(index) = hit {
                let (x, y) = hit_center(rect);
                if *index == 1 {
                    picked_second = true;
                    assert_eq!(ui.hit(x, y), Some(PolkitUiHit::PickIdentity(1)));
                }
            }
        }
        assert!(picked_second);
        assert!(ui.scene.texts.iter().any(|text| text.text == "Continue as"));
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "Miles Example"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "Root User"));

        // Typing enables the submit hit.
        let typed = build_polkit_ui(
            &snap, "pw", true, 0.0, false, false, &theme, &look, 900.0, 700.0,
        );
        assert!(typed
            .hit_boxes()
            .any(|(_, hit)| matches!(hit, PolkitUiHit::Submit)));
    }

    #[test]
    fn granted_state_shows_check_and_hides_body_controls() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut snap = snapshot();
        snap.granted = true;
        snap.prompting = false;
        snap.busy = false;
        let ui = build_polkit_ui(
            &snap, "", false, 0.0, false, false, &theme, &look, 900.0, 700.0,
        );
        assert!(ui.scene.texts.iter().any(|text| text.text == "Authorised"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "check"));
        assert!(!ui
            .hit_boxes()
            .any(|(_, hit)| matches!(hit, PolkitUiHit::Submit)));
        assert!(!ui
            .hit_boxes()
            .any(|(_, hit)| matches!(hit, PolkitUiHit::ToggleSecret)));
    }

    #[test]
    fn secret_dots_and_reveal_render_typed_text() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let snap = snapshot();
        let hidden = build_polkit_ui(
            &snap, "abc", true, 0.0, false, false, &theme, &look, 900.0, 700.0,
        );
        assert!(!hidden.scene.texts.iter().any(|text| text.text == "abc"));
        // Three dots are drawn on top of the pill rectangles.
        assert!(hidden.scene.rects.len() > 2);

        let revealed = build_polkit_ui(
            &snap, "abc", true, 0.0, false, true, &theme, &look, 900.0, 700.0,
        );
        assert!(revealed.scene.texts.iter().any(|text| text.text == "abc"));
        assert!(revealed
            .scene
            .texts
            .iter()
            .any(|text| text.text == "visibility"));
    }

    #[test]
    fn status_errors_and_shake_helpers_work() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut snap = snapshot();
        snap.error_text = "That password was not accepted.".to_owned();
        let ui = build_polkit_ui(
            &snap, "bad", false, -6.0, false, false, &theme, &look, 900.0, 700.0,
        );
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "That password was not accepted."));

        let total = polkit_shake_duration_ms(&look);
        assert_eq!(polkit_shake_offset(0.0, &look), 0.0);
        assert_eq!(polkit_shake_offset(total + 10.0, &look), 0.0);
        assert!((polkit_shake_offset(look.ms(45.0), &look) + 6.0).abs() < 0.01);
        assert!((polkit_shake_offset(look.ms(45.0) + look.ms(90.0), &look) - 6.0).abs() < 0.01);
    }

    #[test]
    fn entrance_scene_scales_and_settles() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let snap = snapshot();
        let ui = build_polkit_ui(
            &snap, "pw", true, 0.0, false, false, &theme, &look, 900.0, 700.0,
        );
        let settled = polkit_entrance_scene(&ui, 1.0, &look);
        assert_eq!(settled.rects.len(), ui.scene.rects.len());
        // Just before settling (blur radius under the threshold) the scaled
        // scene still contains the card content.
        let nearly = polkit_entrance_scene(&ui, 0.995, &look);
        assert!(!nearly.texts.is_empty());
        // At 0.5 the scene is wrapped in the blur layer, so direct items are
        // intentionally empty; it still produces a valid scene.
        let _mid = polkit_entrance_scene(&ui, 0.5, &look);
        let start = polkit_entrance_scene(&ui, 0.0, &look);
        assert!(start.texts.is_empty());
    }

    #[test]
    fn closed_snapshot_is_empty() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut snap = snapshot();
        snap.open = false;
        let ui = build_polkit_ui(
            &snap, "", false, 0.0, false, false, &theme, &look, 900.0, 700.0,
        );
        assert!(ui.scene.texts.is_empty());
        assert!(ui.scene.rects.is_empty());
        assert_eq!(ui.hit(10.0, 10.0), None);
    }
}
