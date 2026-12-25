// SPDX-License-Identifier: LicenseRef-Unknown
//! Lucid `AuthCard` policykit dialog rendered into a Bwliss scene.

use bwliss_shell::look::LookConfig;
use bwliss_shell::shapes::MaterialShape;
use bwliss_shell::theme::ThemePalette;

use crate::lockscreen::{draw_auth_field, AuthFieldColors, AuthFieldSpec, LockField};
use crate::polkit::{glyph_symbol, PolkitIdentity, PolkitSnapshot};
use crate::render::{
    icon_vcenter, line_height, text_vcenter, with_alpha, FontFamily, Rect, Rgba, Scene, TextAnchor,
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
    backdrop: Scene,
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
    let greenish = t[1] > t[0].saturating_add(8) && t[1] > t[2].saturating_add(8);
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

/// Real advance measurement via cosmic-text shaping in the
/// configured family (cached per text/size/family). The previous
/// flat `0.56 × size` per-char estimate over-measured lowercase text
/// in faces like Allo Variable by ~20%, so the dialog wrapped its
/// description into ragged short lines ("...even though there's
/// space"). Falls back to the shared heuristic table when shaping
/// yields nothing (unknown family / empty text).
fn measured_width(text: &str, size: f32, family: &str) -> f32 {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    if text.is_empty() || !size.is_finite() || size <= 0.0 {
        return 0.0;
    }
    static FONT_SYSTEM: OnceLock<Mutex<cosmic_text::FontSystem>> = OnceLock::new();
    static CACHE: OnceLock<Mutex<HashMap<(String, String, u32), f32>>> = OnceLock::new();
    let key = (family.to_owned(), text.to_owned(), size.to_bits());
    if let Some(cached) = CACHE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .ok()
        .and_then(|cache| cache.get(&key).copied())
    {
        return cached;
    }
    let measured = {
        let mut font_system = FONT_SYSTEM
            .get_or_init(|| Mutex::new(cosmic_text::FontSystem::new()))
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut buffer = cosmic_text::Buffer::new(&mut font_system, cosmic_text::Metrics::new(size, size));
        buffer.set_size(&mut font_system, Some(f32::INFINITY), Some(size));
        buffer.set_text(
            &mut font_system,
            text,
            &cosmic_text::Attrs::new().family(cosmic_text::Family::Name(family)),
            cosmic_text::Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut font_system, false);
        buffer
            .line_layout(&mut font_system, 0)
            .and_then(|lines| lines.first())
            .map(|line| {
                line.glyphs
                    .iter()
                    .map(|glyph| glyph.x + glyph.w)
                    .fold(0.0f32, f32::max)
            })
            .unwrap_or(0.0)
    };
    let width = if measured > 0.0 {
        measured
    } else {
        crate::render::paint::full_text_width(text, size, 0.0)
    };
    if let Ok(mut cache) = CACHE.get_or_init(|| Mutex::new(HashMap::new())).lock() {
        cache.insert(key, width);
    }
    width
}

fn text_width(text: &str, size: f32, family: &str) -> f32 {
    measured_width(text, size, family)
}

/// Splits `word` into chunks that each fit `max_width` when measured.
fn chunk_word(word: &str, max_width: f32, size: f32, family: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    for ch in word.chars() {
        let candidate: String = current.chars().chain(std::iter::once(ch)).collect();
        if !current.is_empty() && measured_width(&candidate, size, family) > max_width {
            chunks.push(std::mem::take(&mut current));
        }
        current.push(ch);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn wrap_text(text: &str, max_width: f32, size: f32, family: &str, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    let space_w = measured_width(" ", size, family);
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.lines() {
        let mut current = String::new();
        let mut current_w = 0.0f32;
        for word in paragraph.split_whitespace() {
            let word_w = measured_width(word, size, family);
            if word_w > max_width {
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                    current_w = 0.0;
                }
                let chunks = chunk_word(word, max_width, size, family);
                let last = chunks.len().saturating_sub(1);
                for (i, chunk) in chunks.iter().enumerate() {
                    if i == last {
                        current = chunk.clone();
                        current_w = measured_width(chunk, size, family);
                    } else {
                        lines.push(chunk.clone());
                    }
                }
                continue;
            }
            let extra_w = if current.is_empty() { 0.0 } else { space_w };
            if current_w + extra_w + word_w <= max_width {
                if extra_w > 0.0 {
                    current.push(' ');
                }
                current.push_str(word);
                current_w += extra_w + word_w;
            } else {
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                }
                current.push_str(word);
                current_w = word_w;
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
            let ellipsis_w = measured_width("…", size, family);
            while !last.is_empty() && measured_width(last, size, family) + ellipsis_w > max_width {
                last.pop();
            }
            last.push('…');
        }
    }
    lines
}

fn elide_right(text: &str, max_width: f32, size: f32, family: &str) -> String {
    if measured_width(text, size, family) <= max_width {
        return text.to_owned();
    }
    let ellipsis_w = measured_width("…", size, family);
    let mut out = String::new();
    let mut width = 0.0f32;
    for ch in text.chars() {
        let w = measured_width(&ch.to_string(), size, family);
        if width + w + ellipsis_w > max_width {
            break;
        }
        out.push(ch);
        width += w;
    }
    out.push('…');
    out
}

fn elide_middle(text: &str, max_width: f32, size: f32, family: &str) -> String {
    if measured_width(text, size, family) <= max_width {
        return text.to_owned();
    }
    let ellipsis_w = measured_width("…", size, family);
    let budget = (max_width - ellipsis_w).max(0.0);
    let chars: Vec<char> = text.chars().collect();
    let mut head = String::new();
    let mut head_w = 0.0f32;
    let mut tail = String::new();
    let mut tail_w = 0.0f32;
    // Grow head and tail alternately until the budget is spent.
    let (mut hi, mut ti) = (0usize, chars.len());
    while hi < ti {
        if hi < ti {
            let w = measured_width(&chars[hi].to_string(), size, family);
            if head_w + tail_w + w > budget {
                break;
            }
            head.push(chars[hi]);
            head_w += w;
            hi += 1;
        }
        if hi < ti {
            let w = measured_width(&chars[ti - 1].to_string(), size, family);
            if head_w + tail_w + w > budget {
                break;
            }
            tail.insert(0, chars[ti - 1]);
            tail_w += w;
            ti -= 1;
        }
    }
    format!("{head}…{tail}")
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
/// `AuthCard.qml`'s `shakeOffset` keyframes), `details_progress` is the
/// eased fold openness of the Details rows (`0` collapsed … `1` fully open,
/// from `FoldTween::eased`), and `secret_visible` is the reveal button
/// state for secret prompts. When `snapshot.open` is false the returned
/// scene is empty.
#[allow(clippy::too_many_arguments)]
pub fn build_polkit_ui(
    snapshot: &PolkitSnapshot,
    typed: &str,
    focus: bool,
    error_shake: f32,
    details_progress: f32,
    secret_visible: bool,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
) -> PolkitUi {
    build_polkit_ui_with_edit(
        snapshot,
        typed,
        typed.len(),
        typed.len(),
        focus,
        error_shake,
        details_progress,
        secret_visible,
        theme,
        look,
        width,
        height,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_polkit_ui_with_edit(
    snapshot: &PolkitSnapshot,
    typed: &str,
    cursor: usize,
    anchor: usize,
    focus: bool,
    error_shake: f32,
    details_progress: f32,
    secret_visible: bool,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
) -> PolkitUi {
    let mut field = LockField::default();
    field.text = typed.to_owned();
    let byte_to_char = |byte: usize| {
        let mut byte = byte.min(typed.len());
        while byte > 0 && !typed.is_char_boundary(byte) {
            byte -= 1;
        }
        typed[..byte].chars().count()
    };
    let cursor_char = byte_to_char(cursor);
    let anchor_char = byte_to_char(anchor);
    field.cursor = cursor_char;
    field.selection_anchor = (anchor_char != cursor_char).then_some(anchor_char);
    field.secret = snapshot.secret;
    field.reveal = secret_visible;
    field.sync_beads(0);
    build_polkit_ui_inner(
        snapshot,
        &field,
        10_000,
        focus,
        error_shake,
        details_progress,
        theme,
        look,
        width,
        height,
    )
}

/// Builds the polkit dialog using a persistent [`LockField`] so password-echo
/// beads animate across frames, matching the lockscreen input box.
#[allow(clippy::too_many_arguments)]
pub fn build_polkit_ui_with_field(
    snapshot: &PolkitSnapshot,
    field: &LockField,
    now_ms: u64,
    focus: bool,
    error_shake: f32,
    details_progress: f32,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
) -> PolkitUi {
    build_polkit_ui_inner(
        snapshot,
        field,
        now_ms,
        focus,
        error_shake,
        details_progress,
        theme,
        look,
        width,
        height,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_polkit_ui_inner(
    snapshot: &PolkitSnapshot,
    field: &LockField,
    now_ms: u64,
    focus: bool,
    error_shake: f32,
    details_progress: f32,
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
            backdrop: Scene::new([0.0; 4]),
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
    let details_progress = if details_progress.is_finite() {
        details_progress.clamp(0.0, 1.0)
    } else {
        0.0
    };

    // --- Typography and fixed metrics -------------------------------------
    let pad = look.dp(28.0);
    let gap = look.dp(14.0);
    let inner_gap_small = look.dp(8.0);
    let label_md = fs(look, 12.0);
    let title_lg = fs(look, 19.0);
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
    let headline_lines = wrap_text(&headline, col_w, title_lg, &look.font_family, 2);
    let headline_label = "Authentication required";
    let label_h = line_height(label_md);
    let title_h = headline_lines.len() as f32 * line_height(title_lg);
    let header_col_h = label_h + look.dp(3.0) + title_h;
    let header_h = badge_size.max(header_col_h);

    let body_line_h = body_md * 1.35;
    let has_message = !snapshot.message.is_empty();
    let message_lines = if has_message {
        wrap_text(&snapshot.message, inner_w, body_md, &look.font_family, usize::MAX)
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
            let label_w = text_width(label, body_md, &look.font_family).max(1.0);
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
    let identity_content_h = if multi_user { flow_h } else { look.dp(28.0) };
    let identity_h = if has_identity {
        identity_label_h + inner_gap_small + identity_content_h
    } else {
        0.0
    };

    let pill_h = look.dp(56.0);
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
    detail_rows.push((format!("Action  {}", snapshot.action_id), true));
    if !snapshot.vendor.is_empty() {
        detail_rows.push((format!("Vendor  {}", snapshot.vendor), false));
    }
    let full_details_h = if detail_rows.is_empty() {
        0.0
    } else {
        detail_rows.len() as f32 * detail_line_h
            + (detail_rows.len().saturating_sub(1)) as f32 * detail_spacing
    };
    let details_h = full_details_h * details_progress;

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

    // --- Scrim and card (shared glint modal popup shell) ------------------
    let modal_style = glint::modal::ModalDialogStyle {
        radius: look.rad(28.0),
        glass_alpha: look.glass_alpha.clamp(0.0, 1.0),
        scrim_alpha: 0.55,
        elevation: glint::widgets::Elevation::Medium,
        width: card_w,
        pad,
    };
    let mut backdrop = Scene::new([0.0; 4]);
    glint::modal::paint_modal_backdrop(
        &mut backdrop,
        Rect::new(0.0, 0.0, width, height),
        theme,
        &modal_style,
        1.0,
    );
    hits.push((
        PolkitHitBox {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        },
        PolkitUiHit::Cancel,
    ));
    glint::modal::paint_modal_card(
        &mut scene,
        Rect::new(card_x, card_y, card_w, card_h),
        theme,
        &modal_style,
        1.0,
        1.0,
    );
    hits.push((card_bounds, PolkitUiHit::Noop));

    // --- Granted check state ---------------------------------------------
    // Keep the card intact on grant and simply outline the password pill in
    // green instead of replacing the dialog with a full "Authorised" popup.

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
        icon_vcenter(glyph_y, glyph_size),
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
                scene.circle(avatar_cx, avatar_cy, avatar * 0.5, colors.accent_container);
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
                let label = elide_right(identity.label(), name_max_w, body_md, &look.font_family);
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
            scene.circle(avatar_cx, avatar_cy, avatar * 0.5, colors.accent_container);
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
                &look.font_family,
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
    // Shared with the lockscreen: same pill, leading glyph, PasswordEcho
    // beads, eye button and caret behaviour.
    let pill_scale = if focus { 1.015 } else { 1.0 };
    let pill_w = inner_w * pill_scale;
    let pill_h_scaled = pill_h * pill_scale;
    let pill_y_abs = body_top + pill_y;
    let pill_x = body_x + (inner_w - pill_w) * 0.5 + error_shake;
    let pill_top = pill_y_abs + (pill_h - pill_h_scaled) * 0.5;
    let pill_rect = Rect {
        x: pill_x,
        y: pill_top,
        w: pill_w,
        h: pill_h_scaled,
    };
    let has_error = !snapshot.error_text.is_empty();
    let placeholder = prompt_label(&snapshot.prompt);
    let field_colors = AuthFieldColors {
        accent: colors.accent,
        on_accent: colors.on_accent,
        success: colors.success,
        on_success: rgba(theme.on_tertiary, 1.0),
        error: colors.error,
        text: colors.text,
        subtext: colors.subtext,
        surface_highest: colors.bg_high,
        outline: colors.outline,
    };
    let field_spec = AuthFieldSpec {
        field,
        now_ms,
        placeholder: &placeholder,
        leading_glyph: "key",
        focused: focus,
        good: snapshot.granted,
        bad: has_error,
        busy: snapshot.busy,
        show_placeholder: true,
        eye: snapshot.secret.then_some(field.reveal),
        submit: None,
        metrics: crate::lockscreen::auth_field_metrics(look),
        measure: &|text: &str, size: f32| crate::render::paint::full_text_width(text, size, 0.0),
        good_since_ms: snapshot.granted_at_ms,
        success_text: "Authenticated",
    };
    let field_layout = draw_auth_field(&mut scene, pill_rect, &field_spec, &field_colors, theme);
    if let Some(eye) = field_layout.eye {
        hits.push((
            PolkitHitBox {
                x: eye.x,
                y: eye.y,
                w: eye.w,
                h: eye.h,
            },
            PolkitUiHit::ToggleSecret,
        ));
    }

    // --- Status line ------------------------------------------------------
    if !status_text.is_empty() {
        let status_abs = body_top + status_y;
        let line = elide_right(&status_text, inner_w, body_sm, &look.font_family);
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
    let details_text_w = text_width(details_label, body_sm, &look.font_family);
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
    let chevron_y = icon_vcenter(row_cy, chevron_size);
    // Cross-fade the two glyphs through the fold progress (glint text has
    // no rotation axis, so this is the authored chevron transition).
    if details_progress < 0.999 {
        scene.text_anchored(
            chevron_x + chevron_size * 0.5,
            chevron_y,
            "chevron_right",
            chevron_size,
            400,
            with_alpha(colors.subtext_dim, 1.0 - details_progress),
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
    if details_progress > 0.001 {
        scene.text_anchored(
            chevron_x + chevron_size * 0.5,
            chevron_y,
            "expand_more",
            chevron_size,
            400,
            with_alpha(colors.subtext_dim, details_progress),
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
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
    let cancel_w = text_width(cancel_label, label_lg, &look.font_family) + look.dp(26.0);
    let auth_w = text_width(auth_label, label_lg, &look.font_family) + look.dp(46.0);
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
    let can_submit = !snapshot.busy && !field.is_empty();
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
    // Only paint rows once the card has fully grown; the scene clip is not
    // per-card, so partially revealed rows would spill outside the card.
    if details_progress >= 1.0 && !detail_rows.is_empty() {
        let mut row_y = body_top + details_y;
        for (text, middle) in &detail_rows {
            let label = if *middle {
                elide_middle(text, inner_w, detail_size, &look.font_family)
            } else {
                elide_right(text, inner_w, detail_size, &look.font_family)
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
        backdrop,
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

/// Composes the stationary scrim and moving card, updating the card's hit regions.
pub fn polkit_modal_scene(ui: &mut PolkitUi, frame: glint::modal::ModalFrame) -> Scene {
    let card = Rect::new(
        ui.card_bounds.x,
        ui.card_bounds.y,
        ui.card_bounds.w,
        ui.card_bounds.h,
    );
    let mut scene = Scene::new([0.0; 4]);
    scene.append_transformed(&ui.backdrop, (0.0, 0.0), frame.scrim);
    frame.paint(&mut scene, &ui.scene, card);
    for (hit, _) in ui.hits.iter_mut().skip(1) {
        let rect = frame.rect(Rect::new(hit.x, hit.y, hit.w, hit.h), card);
        *hit = PolkitHitBox {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
        };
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
            granted_at_ms: None,
            busy: false,
            prompting: true,
            prompt: "Password:".to_owned(),
            secret: true,
            message: "Authentication is needed to run “/usr/bin/foo” as the super user".to_owned(),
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
    fn measured_width_beats_flat_estimate_and_wraps_full() {
        // Regression: the flat 0.56em/char estimate wrapped the
        // pkexec description into ragged short lines with empty
        // space at the right edge. Real shaping measures narrower
        // for lowercase prose, so lines fill the card.
        let family = LookConfig::default().font_family.clone();
        let sentence = "Authentication is needed to run";
        let measured = measured_width(sentence, 14.0, &family);
        let flat = sentence.chars().count() as f32 * 14.0 * 0.56;
        assert!(measured > 0.0, "shaping produced no width");
        assert!(
            measured < flat,
            "measured {measured} should beat flat estimate {flat}"
        );
        let long = "Authentication is needed to run \u{201c}/usr/bin/echo \
                    aadadafmsdjsdgjslgkdsjsqlfsdfjfkjsflksjfkdfjdlkfjdlksjsdlkf\u{201d} \
                    as the super user";
        let lines = wrap_text(long, 404.0, 14.0, &family, usize::MAX);
        for line in &lines {
            assert!(
                measured_width(line, 14.0, &family) <= 404.0 + 0.5,
                "line overflows: {line:?} = {}",
                measured_width(line, 14.0, &family)
            );
        }
        assert!(
            lines.len() <= 3,
            "pkexec message should take at most 3 lines at card width: {lines:?}"
        );
    }

    #[test]
    fn write_polkit_long_message_proof_when_requested() {
        let Some(dir) = std::env::var_os("BWLISS_PROOF_DIR") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut renderer = match crate::render::Renderer::new_embedded() {
            Ok(renderer) => renderer,
            Err(err) => {
                eprintln!("skip polkit proof: renderer unavailable: {err}");
                return;
            }
        };
        renderer.set_font_family(&LookConfig::default().font_family);
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut snap = snapshot();
        snap.message = "Authentication is needed to run \u{201c}/usr/bin/echo \
                        aadadafmsdjsdgjslgkdsjsqlfsdfjfkjsflksjfkdfjdlkfjdlksjsdlkf\u{201d} \
                        as the super user"
            .to_owned();
        let ui = build_polkit_ui(&snap, "", true, 0.0, 1.0, false, &theme, &look, 900.0, 700.0);
        let image = renderer
            .render_to_image(&ui.scene, 900, 700)
            .expect("polkit dialog offscreen render");
        let _ = image.save_png(dir.join("polkit-long-message.png"));
    }

    #[test]
    fn hits_cover_outside_card_controls_and_details() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let snap = snapshot();
        let ui = build_polkit_ui(
            &snap, "hunter2", true, 0.0, 1.0, false, &theme, &look, 900.0, 700.0,
        );
        assert_eq!(ui.hit(1.0, 1.0), Some(PolkitUiHit::Cancel));
        let card = ui.card_bounds();
        assert_eq!(ui.hit(card.x + 4.0, card.y + 4.0), Some(PolkitUiHit::Noop));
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
        assert!(ui.scene.texts.iter().any(|text| text
            .text
            .starts_with("Action  org.freedesktop.policykit.exec")));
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
            &snap, "", true, 0.0, 0.0, false, &theme, &look, 900.0, 700.0,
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
            &snap, "pw", true, 0.0, 0.0, false, &theme, &look, 900.0, 700.0,
        );
        assert!(typed
            .hit_boxes()
            .any(|(_, hit)| matches!(hit, PolkitUiHit::Submit)));
    }

    #[test]
    fn granted_state_outlines_pill_green_with_check_icon() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut snap = snapshot();
        snap.granted = true;
        snap.prompting = true;
        snap.busy = false;
        let ui = build_polkit_ui(
            &snap, "secret", false, 0.0, 0.0, false, &theme, &look, 900.0, 700.0,
        );
        assert!(!ui.scene.texts.iter().any(|text| text.text == "Authorised"));
        // Settled success state: leading lock morphs to the check and
        // "Authenticated" slides into the pill.
        assert!(ui.scene.texts.iter().any(|text| text.text == "check"));
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "Authenticated"));
    }

    #[test]
    fn granted_morph_mid_animation_shows_both_glyphs() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut snap = snapshot();
        snap.granted = true;
        snap.busy = false;
        snap.granted_at_ms = Some(1_000);
        let field = LockField::default();
        // 100ms into the 420ms morph: both glyphs on screen, success
        // text still mostly transparent.
        let ui = build_polkit_ui_with_field(
            &snap, &field, 1_100, true, 0.0, 0.0, &theme, &look, 900.0, 700.0,
        );
        assert!(ui.scene.texts.iter().any(|text| text.text == "key"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "check"));
        let auth = ui
            .scene
            .texts
            .iter()
            .find(|text| text.text == "Authenticated")
            .expect("success text present mid-morph");
        assert!(auth.color[3] < 0.9, "still fading in: {}", auth.color[3]);
    }

    #[test]
    fn secret_dots_and_reveal_render_typed_text() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let snap = snapshot();
        let hidden = build_polkit_ui(
            &snap, "abc", true, 0.0, 0.0, false, &theme, &look, 900.0, 700.0,
        );
        assert!(!hidden.scene.texts.iter().any(|text| text.text == "abc"));
        // Three dots are drawn on top of the pill rectangles.
        assert!(hidden.scene.rects.len() > 2);

        let revealed = build_polkit_ui(
            &snap, "abc", true, 0.0, 0.0, true, &theme, &look, 900.0, 700.0,
        );
        assert!(["a", "b", "c"].iter().all(|ch| revealed
            .scene
            .texts
            .iter()
            .any(|text| text.text == *ch)));
        assert!(revealed
            .scene
            .texts
            .iter()
            .any(|text| text.text == "visibility_off"));
    }

    #[test]
    fn status_errors_and_shake_helpers_work() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut snap = snapshot();
        snap.error_text = "That password was not accepted.".to_owned();
        let ui = build_polkit_ui(
            &snap, "bad", false, -6.0, 0.0, false, &theme, &look, 900.0, 700.0,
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
    fn modal_scene_keeps_scrim_fixed_and_moves_card_hits() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let snap = snapshot();
        let mut ui = build_polkit_ui(
            &snap, "pw", true, 0.0, 0.0, false, &theme, &look, 900.0, 700.0,
        );
        let before = ui.hits[1].0;
        let mid = polkit_modal_scene(&mut ui, glint::modal::ModalFrame::new(0.4));
        assert!(!mid.texts.is_empty());
        assert_eq!(mid.rects[0].w, 900.0);
        assert_eq!(mid.rects[0].h, 700.0);
        assert!(ui.hits[1].0.w < before.w);
        let closed = polkit_modal_scene(&mut ui, glint::modal::ModalFrame::new(0.0));
        assert!(closed.texts.is_empty() && closed.rects.is_empty());
    }

    #[test]
    fn details_progress_grows_centered_card_crossfades_and_reveals_rows() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let snap = snapshot();
        let build = |details_progress: f32| {
            build_polkit_ui(
                &snap,
                "pw",
                true,
                0.0,
                details_progress,
                false,
                &theme,
                &look,
                900.0,
                700.0,
            )
        };
        let closed = build(0.0);
        let mid = build(0.5);
        let open = build(1.0);
        assert!(open.card_bounds().h > mid.card_bounds().h);
        assert!(mid.card_bounds().h > closed.card_bounds().h);
        // The card grows/shrinks around its centre.
        for ui in [&closed, &mid, &open] {
            let card = ui.card_bounds();
            assert!(
                ((card.y + card.h * 0.5) - 350.0).abs() <= 0.51,
                "card not centred: {card:?}"
            );
        }
        // Rows appear only once fully inside the grown card.
        let has_rows = |ui: &PolkitUi| {
            ui.scene
                .texts
                .iter()
                .any(|t| t.text.starts_with("Action  "))
        };
        assert!(!has_rows(&closed));
        assert!(!has_rows(&mid));
        assert!(has_rows(&open));
        // Chevron glyphs cross-fade through the progress.
        let alpha = |ui: &PolkitUi, glyph: &str| {
            ui.scene
                .texts
                .iter()
                .find(|t| t.text == glyph)
                .map(|t| t.color[3])
                .unwrap_or(0.0)
        };
        assert_eq!(alpha(&closed, "chevron_right"), 1.0);
        assert_eq!(alpha(&closed, "expand_more"), 0.0);
        assert!((alpha(&mid, "chevron_right") - 0.5).abs() < 1e-5);
        assert!((alpha(&mid, "expand_more") - 0.5).abs() < 1e-5);
        assert_eq!(alpha(&open, "chevron_right"), 0.0);
        assert_eq!(alpha(&open, "expand_more"), 1.0);
        // Non-finite progress collapses safely.
        let nan = build(f32::NAN);
        assert_eq!(nan.card_bounds().h, closed.card_bounds().h);
    }

    #[test]
    fn fold_tween_details_reversal_preserves_card_height_and_snaps_when_reduced() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let snap = snapshot();
        let build = |progress: f32| {
            build_polkit_ui(
                &snap, "pw", true, 0.0, progress, false, &theme, &look, 900.0, 700.0,
            )
        };
        let closed_h = build(0.0).card_bounds().h;
        let open_h = build(1.0).card_bounds().h;
        let mut tween = glint::widgets::FoldTween::new(false);
        tween.set_open(true);
        tween.advance(0.14);
        let mid_h = build(tween.eased()).card_bounds().h;
        assert!(
            mid_h > closed_h && mid_h < open_h,
            "{closed_h} {mid_h} {open_h}"
        );
        // Reversing mid-flight leaves the painted card height unchanged on
        // the toggle frame, then shrinks monotonically.
        tween.toggle();
        assert_eq!(build(tween.eased()).card_bounds().h, mid_h);
        tween.advance(0.05);
        assert!(build(tween.eased()).card_bounds().h < mid_h);

        let mut reduced = glint::widgets::FoldTween::new(false);
        reduced.reduced_motion = true;
        reduced.toggle();
        assert_eq!(build(reduced.eased()).card_bounds().h, open_h);
        assert!(!reduced.is_animating());
    }

    #[test]
    fn shared_lock_field_animates_polkit_password_echo() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let snap = snapshot();
        let mut field = LockField::default();
        field.text = "a".to_owned();
        field.cursor = 1;
        field.secret = true;
        field.sync_beads(1_000);
        let early = build_polkit_ui_with_field(
            &snap, &field, 1_050, true, 0.0, 0.0, &theme, &look, 900.0, 700.0,
        );
        let late = build_polkit_ui_with_field(
            &snap, &field, 5_000, true, 0.0, 0.0, &theme, &look, 900.0, 700.0,
        );
        assert!(
            !early.scene.shapes.is_empty(),
            "bead paints as a morph shape"
        );
        assert!(
            early.scene.shapes.len() >= late.scene.shapes.len(),
            "shared field uses PasswordEcho shapes"
        );
    }

    #[test]
    fn closed_snapshot_is_empty() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut snap = snapshot();
        snap.open = false;
        let ui = build_polkit_ui(
            &snap, "", false, 0.0, 0.0, false, &theme, &look, 900.0, 700.0,
        );
        assert!(ui.scene.texts.is_empty());
        assert!(ui.scene.rects.is_empty());
        assert_eq!(ui.hit(10.0, 10.0), None);
    }
    #[test]
    fn password_caret_follows_edit_cursor_and_blinks() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let snap = snapshot();
        let mut field = LockField::default();
        field.text = "abc".to_owned();
        field.cursor = 1;
        field.selection_anchor = Some(3);
        field.secret = true;
        field.reveal = true;
        field.sync_beads(0);
        // Blink epoch at now: caret solid. Epoch 600ms ago: hidden phase.
        field.reset_caret_blink(10_000);
        let with_caret = build_polkit_ui_with_field(
            &snap, &field, 10_000, true, 0.0, 0.0, &theme, &look, 900.0, 700.0,
        );
        field.caret_blink.reset(9_400);
        let without_caret = build_polkit_ui_with_field(
            &snap, &field, 10_000, true, 0.0, 0.0, &theme, &look, 900.0, 700.0,
        );
        assert!(["a", "b", "c"].iter().all(|ch| with_caret
            .scene
            .texts
            .iter()
            .any(|t| t.text == *ch)));
        // Selection adds a highlight rounded rect; the caret adds a small
        // rounded rect only when visible.
        assert!(with_caret.scene.rects.len() > without_caret.scene.rects.len());
        assert!(!without_caret.scene.texts.iter().any(|t| t.text == "ABC"));
        // Empty secret field still shows the caret when focused.
        let mut empty = LockField::default();
        empty.secret = true;
        empty.reset_caret_blink(10_000);
        let empty_hidden = build_polkit_ui_with_field(
            &snap, &empty, 10_000, true, 0.0, 0.0, &theme, &look, 900.0, 700.0,
        );
        let empty_no_focus = build_polkit_ui_with_field(
            &snap, &empty, 10_000, false, 0.0, 0.0, &theme, &look, 900.0, 700.0,
        );
        assert!(empty_hidden.scene.rects.len() > empty_no_focus.scene.rects.len());
    }
}
