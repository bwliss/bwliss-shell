// SPDX-License-Identifier: LicenseRef-Unknown
//! Notification popup cards and shade panel painted into a Bwliss scene.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bwliss_shell::design::{STATE_HOVER, STATE_PRESSED};
use bwliss_shell::icons::IconAsset;
use bwliss_shell::look::LookConfig;
use bwliss_shell::notify::{
    relative_age_label, Notification, NotificationPrefs, NotificationStoreSnapshot, Urgency,
};
use bwliss_shell::theme::ThemePalette;
use bwliss_shell::widgets::{local_utc_offset_minutes, DateTime};

use crate::media_dialog::IconButtonAnim;
use crate::render::{icon_vcenter, text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor};

mod motion;
pub use motion::ShadeMotion;

/// Hard upper bound for simultaneously visible popups (`toastMaxVisible` 1..=6).
pub const MAX_VISIBLE_POPUPS: usize = 6;
const DEFAULT_ACTION_KEY: &str = "default";

/// Shared body text size used by both card painting and inline-reply caret hit-testing.
pub fn reply_body_size(look: &LookConfig) -> f32 {
    look.fs(11.0).max(9.5)
}

/// Shared horizontal text inset inside the inline-reply pill.
pub fn reply_input_pad_x(look: &LookConfig) -> f32 {
    look.dp(12.0)
}

/// Vertical spacing between stacked popup cards.
fn card_gap(look: &LookConfig) -> f32 {
    look.dp(8.0)
}

/// Vertical spacing between shade rows/cards.
fn group_gap(look: &LookConfig) -> f32 {
    look.dp(6.0)
}

fn measure_text(text: &str, size: f32, weight: u16) -> f32 {
    glint::desktop_widgets::text_width(text, size, weight)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl HitBox {
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    pub fn intersects_x(&self, other: HitBox) -> bool {
        self.x < other.x + other.w
            && self.x + self.w > other.x
            && self.y < other.y + other.h
            && self.y + self.h > other.y
    }

    pub fn intersect(&self, other: HitBox) -> Option<HitBox> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = (self.x + self.w).min(other.x + other.w);
        let bottom = (self.y + self.h).min(other.y + other.h);
        (right > x && bottom > y).then_some(HitBox {
            x,
            y,
            w: right - x,
            h: bottom - y,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NotifyHit {
    Close(u32),
    Invoke(u32, String),
    Default(u32),
    OpenCenter,
    OpenSettings,
    ClosePanel,
    ClearAll,
    ToggleDnd,
    ToggleGroup(String),
    ClearGroup(String),
    ExpandAll,
    ReplyOpen(u32),
    ReplySend(u32),
    ReplyInput(u32),
    ReplyCancel,
    Noop,
}

/// One popup card that is leaving the stack and still animating out.
#[derive(Clone, Debug)]
pub struct LeavingPopup {
    pub notification: Notification,
    pub progress: f32,
    pub y: f32,
    pub start_dy: f32,
}

/// One notification card leaving the shade history while animating out.
#[derive(Clone, Debug)]
pub struct LeavingShadeCard {
    pub notification: Notification,
    pub progress: f32,
    pub y: f32,
    pub height: f32,
    pub start_dx: f32,
    pub show_app_name: bool,
    pub show_avatar: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NotifyRow {
    Section(usize),
    Group(String),
    Card(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct ControlMotion {
    pub hover: f32,
    pub press: f32,
    pub radius_t: f32,
    pub icon_scale: f32,
    pub jelly_stretch: f32,
    pub tint_t: f32,
    pub fill: f32,
}

impl Default for ControlMotion {
    fn default() -> Self {
        Self {
            hover: 0.0,
            press: 0.0,
            radius_t: 0.0,
            icon_scale: 1.0,
            jelly_stretch: 0.0,
            tint_t: 0.0,
            fill: 0.0,
        }
    }
}

impl ControlMotion {
    pub fn from_anim(anim: &IconButtonAnim) -> Self {
        Self {
            hover: anim.hover_t.clamp(0.0, 1.0),
            press: anim.press_t.clamp(0.0, 1.0),
            radius_t: anim.radius_t,
            icon_scale: anim.icon_scale.max(0.5),
            jelly_stretch: anim.jelly_stretch,
            tint_t: anim.tint_t.clamp(0.0, 1.0),
            fill: anim.fill.clamp(0.0, 1.0),
        }
    }

    pub fn layer(self) -> f32 {
        (STATE_HOVER * self.hover)
            .max(STATE_PRESSED * self.press)
            .clamp(0.0, STATE_PRESSED)
    }

    pub fn scale(self) -> f32 {
        self.icon_scale.max(0.5)
    }

    pub fn jelly_rect(self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let spread = if w > 0.0 {
            (2.0 * h / w).clamp(0.2, 0.8)
        } else {
            0.7
        };
        let bw = (w * (1.0 - self.jelly_stretch * spread)).max(1.0);
        let bh = (h * (1.0 + self.jelly_stretch)).max(1.0);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        (cx - bw * 0.5, cy - bh * 0.5, bw, bh)
    }
}

impl NotifyHit {
    pub fn supports_ripple(&self) -> bool {
        matches!(
            self,
            Self::Close(_)
                | Self::Invoke(_, _)
                | Self::OpenSettings
                | Self::ClearAll
                | Self::ToggleDnd
                | Self::ToggleGroup(_)
                | Self::ClearGroup(_)
                | Self::ExpandAll
                | Self::ReplyOpen(_)
                | Self::ReplySend(_)
        )
    }
}

/// Mutable interaction/animation state owned by the Wayland shell.
#[derive(Clone, Debug)]
pub struct NotifyUiState {
    pub hover: Option<NotifyHit>,
    pub controls: HashMap<NotifyHit, ControlMotion>,
    pub control_anims: HashMap<NotifyHit, IconButtonAnim>,
    pub card_hover: HashMap<u32, f32>,
    pub row_offsets: HashMap<NotifyRow, f32>,
    pub pressed: Option<NotifyHit>,
    pub dnd_t: f32,
    pub dnd_animating: bool,
    pub dnd_pulse: f32,
    pub ripple: Option<(NotifyHit, (f32, f32), glint::widgets::RippleTween)>,
    /// Smooth pixel scroll offset for the shade history.
    pub scroll_px: f32,
    pub scrollbar_alpha: f32,
    pub scrollbar_hover_t: f32,
    pub scrollbar_drag_t: f32,
    pub drag_card: Option<(u32, f32, f32)>,
    pub expanded_groups: HashSet<String>,
    /// Live unfold progress `0.0..=1.0` for groups currently animating.
    /// Missing entries default to settled (`1.0` if expanded, `0.0` if collapsed).
    pub group_progress: HashMap<String, f32>,
    /// Shade card arrival progress `0.0..=1.0`; missing entries are settled.
    pub shade_enter: HashMap<u32, f32>,
    /// Shade cards currently exiting the history list.
    pub shade_leaving: Vec<LeavingShadeCard>,
    pub reply_open: Option<u32>,
    pub reply_text: String,
    /// Shared edit caret/anchor byte indices into `reply_text`.
    pub reply_cursor: usize,
    pub reply_anchor: usize,
    pub reply_history: glint::text_input::TextEditHistory,
    /// Popup arrival progress 0..=1; missing entries are settled.
    pub popup_enter: HashMap<u32, f32>,
    /// Cards that just left the popup stack.
    pub leaving: Vec<LeavingPopup>,
}

impl Default for NotifyUiState {
    fn default() -> Self {
        Self {
            hover: None,
            controls: HashMap::new(),
            control_anims: HashMap::new(),
            card_hover: HashMap::new(),
            row_offsets: HashMap::new(),
            pressed: None,
            dnd_t: 0.0,
            dnd_animating: false,
            dnd_pulse: 0.0,
            ripple: None,
            scroll_px: 0.0,
            scrollbar_alpha: 0.0,
            scrollbar_hover_t: 0.0,
            scrollbar_drag_t: 0.0,
            drag_card: None,
            expanded_groups: HashSet::new(),
            group_progress: HashMap::new(),
            shade_enter: HashMap::new(),
            shade_leaving: Vec::new(),
            reply_open: None,
            reply_text: String::new(),
            reply_cursor: 0,
            reply_anchor: 0,
            reply_history: glint::text_input::TextEditHistory::default(),
            popup_enter: HashMap::new(),
            leaving: Vec::new(),
        }
    }
}

impl NotifyUiState {
    pub fn group_progress_for(&self, key: &str, expanded: bool) -> f32 {
        self.group_progress
            .get(key)
            .copied()
            .unwrap_or(if expanded { 1.0 } else { 0.0 })
            .clamp(0.0, 1.0)
    }

    pub fn dnd_effective_t(&self, dnd: bool) -> f32 {
        if self.dnd_animating {
            self.dnd_t.clamp(0.0, 1.0)
        } else {
            f32::from(dnd)
        }
    }

    pub fn control(&self, hit: &NotifyHit) -> ControlMotion {
        control_motion(
            Some(&self.controls),
            self.hover.as_ref(),
            self.pressed.as_ref(),
            hit,
        )
    }

    pub fn card_hover_t(&self, id: u32) -> f32 {
        card_hover_value(Some(&self.card_hover), self.hover.as_ref(), id)
    }

    pub fn start_ripple(&mut self, hit: NotifyHit, local: (f32, f32), reduced: bool, scale: f32) {
        if reduced {
            self.ripple = None;
            return;
        }
        let mut tween = glint::widgets::RippleTween::new();
        tween.duration_scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        tween.start();
        self.ripple = Some((hit, local, tween));
    }

    pub fn ripple_active(&self) -> bool {
        self.ripple
            .as_ref()
            .is_some_and(|(_, _, tween)| tween.is_active())
    }

    pub fn advance_ripple(&mut self, dt: f32, reduced: bool) -> bool {
        let mut finished = false;
        let mut active = false;
        if let Some((_, _, tween)) = &mut self.ripple {
            if reduced {
                tween.snap();
            } else {
                active = tween.advance(dt);
            }
            finished = !tween.is_active();
        }
        if finished {
            self.ripple = None;
        }
        active
    }

    pub fn advance_control_anims(
        &mut self,
        dt: f32,
        dnd: bool,
        look: &LookConfig,
        reduced: bool,
    ) -> bool {
        let time_scale = (look.motion_scale * bwliss_shell::look::MOTION_BASELINE).max(0.0);
        for hit in [self.hover.as_ref(), self.pressed.as_ref()]
            .into_iter()
            .flatten()
        {
            self.control_anims
                .entry(hit.clone())
                .or_insert_with(|| IconButtonAnim::new(0.0, false));
        }
        if dnd || self.dnd_t > 0.001 {
            self.control_anims
                .entry(NotifyHit::ToggleDnd)
                .or_insert_with(|| IconButtonAnim::new(f32::from(dnd), dnd));
        }
        let mut changed = false;
        let hover_hit = self.hover.clone();
        let pressed_hit = self.pressed.clone();
        self.control_anims.retain(|hit, anim| {
            let hovered = hover_hit.as_ref() == Some(hit);
            let pressed = pressed_hit.as_ref() == Some(hit) && hovered;
            let active = matches!(hit, NotifyHit::ToggleDnd) && dnd;
            let target_fill = if active { 1.0 } else { 0.0 };
            anim.sync(active, target_fill, hovered, pressed, look, reduced);
            changed |= anim.advance(dt, time_scale);
            let motion = ControlMotion::from_anim(anim);
            let keep = anim.is_animating()
                || hovered
                || pressed
                || active
                || motion.hover > 0.001
                || motion.press > 0.001
                || motion.tint_t > 0.001;
            if keep {
                self.controls.insert(hit.clone(), motion);
            } else {
                self.controls.remove(hit);
            }
            keep
        });
        let target_dnd = f32::from(dnd);
        let dnd_diff = target_dnd - self.dnd_t;
        if dnd_diff.abs() > 0.001 {
            self.dnd_t = if reduced {
                target_dnd
            } else {
                let secs = (look.ms(220.0) / 1000.0).max(0.05);
                self.dnd_t + dnd_diff * (1.0 - (-dt.max(0.0) * 4.8 / secs).exp())
            };
            changed = true;
        } else {
            self.dnd_t = target_dnd;
        }
        if self.dnd_pulse > 0.002 {
            self.dnd_pulse = if reduced {
                0.0
            } else {
                self.dnd_pulse * (1.0 - (1.0 - (-dt.max(0.0) * 10.0).exp()))
            };
            changed = true;
        } else {
            self.dnd_pulse = 0.0;
        }
        self.dnd_animating = !reduced && ((self.dnd_t - target_dnd).abs() > 0.002 || self.dnd_pulse > 0.002);

        let hovered_card = self.hover.as_ref().and_then(|hit| match hit {
            NotifyHit::Close(id)
            | NotifyHit::Default(id)
            | NotifyHit::ReplyOpen(id)
            | NotifyHit::Invoke(id, _)
            | NotifyHit::ReplySend(id)
            | NotifyHit::ReplyInput(id) => Some(*id),
            _ => None,
        });
        if let Some(id) = hovered_card {
            self.card_hover.entry(id).or_insert(0.0);
        }
        let card_step = if reduced {
            1.0
        } else {
            let secs = (look.ms(150.0) / 1000.0).max(0.001);
            1.0 - (-dt.max(0.0) * 5.0 / secs).exp()
        };
        self.card_hover.retain(|id, val| {
            let target = f32::from(hovered_card == Some(*id));
            let diff = target - *val;
            if diff.abs() > 0.004 {
                *val = if reduced { target } else { *val + diff * card_step };
                changed = true;
            } else {
                *val = target;
            }
            *val > 0.004 || target > 0.0
        });
        changed
    }

    pub fn advance_controls(&mut self, step: f32) -> bool {
        for hit in [self.hover.as_ref(), self.pressed.as_ref()]
            .into_iter()
            .flatten()
        {
            self.controls.entry(hit.clone()).or_default();
        }
        let mut changed = false;
        self.controls.retain(|hit, motion| {
            let hover = f32::from(self.hover.as_ref() == Some(hit));
            let press = f32::from(self.pressed.as_ref() == Some(hit) && hover > 0.0);
            for (value, target) in [(&mut motion.hover, hover), (&mut motion.press, press)] {
                let diff = target - *value;
                changed |= diff != 0.0;
                *value = if diff.abs() < 0.005 {
                    target
                } else {
                    *value + diff * step
                };
            }
            motion.radius_t = motion.press;
            motion.icon_scale = 1.0 - 0.08 * motion.press;
            motion.hover > 0.0 || motion.press > 0.0 || hover > 0.0 || press > 0.0
        });
        changed
    }

    pub fn row_y(
        &self,
        rows: &mut HashMap<NotifyRow, f32>,
        key: NotifyRow,
        y: f32,
        scroll: f32,
    ) -> f32 {
        let offset = self.row_offsets.get(&key).copied().unwrap_or_default();
        rows.insert(key, y + scroll);
        y + offset
    }

    pub fn reply_edit(&self) -> glint::text_input::TextEdit {
        glint::text_input::TextEdit::from_parts_with_history(
            self.reply_text.clone(),
            self.reply_cursor,
            self.reply_anchor,
            self.reply_history.clone(),
        )
    }

    pub fn store_reply_edit(&mut self, edit: glint::text_input::TextEdit) -> bool {
        let history = edit.history();
        let (text, cursor, anchor) = edit.into_parts();
        let changed = text != self.reply_text;
        self.reply_text = text;
        self.reply_cursor = cursor;
        self.reply_anchor = anchor;
        self.reply_history = history;
        changed
    }

    pub fn reset_reply_blink(&mut self, now_ms: u64) {
        self.reply_history.reset_blink(now_ms);
    }

    pub fn clear_reply(&mut self) {
        self.reply_open = None;
        self.reply_text.clear();
        self.reply_cursor = 0;
        self.reply_anchor = 0;
        self.reply_history = glint::text_input::TextEditHistory::default();
    }
}

pub struct NotificationsUi {
    /// Flattened scene used for entry/exit frames and tests.
    pub scene: Scene,
    /// Shade compositing layers: surface panel, scrollable list (clipped by
    /// the caller), and chrome. `None` for popup stacks.
    pub background: Option<Scene>,
    pub content: Option<Scene>,
    pub chrome: Option<Scene>,
    pub content_clip: Option<HitBox>,
    hits: Vec<(HitBox, NotifyHit)>,
    pub history_area: Option<HitBox>,
    pub scrollbar_track: Option<HitBox>,
    pub history_has_more: bool,
    pub max_scroll: f32,
    #[allow(dead_code)]
    pub popup_overflow: usize,
    /// Settled popup card rectangles keyed by notification id.
    pub popup_rects: Vec<(u32, HitBox)>,
    /// Last painted shade card rectangles keyed by notification id.
    pub shade_rects: Vec<(u32, HitBox)>,
    pub row_targets: HashMap<NotifyRow, f32>,
}

impl NotificationsUi {
    /// Returns the topmost hit at `(x, y)`; later-pushed button regions win
    /// over the card/background that contains them.
    pub fn hit(&self, x: f32, y: f32) -> Option<NotifyHit> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, action)| action.clone())
    }

    pub fn hit_boxes(&self) -> impl Iterator<Item = (HitBox, &NotifyHit)> {
        self.hits.iter().map(|(rect, hit)| (*rect, hit))
    }

    /// Rectangle of the topmost matching hit target, if present.
    pub fn hit_box(&self, target: &NotifyHit) -> Option<HitBox> {
        self.hits
            .iter()
            .rev()
            .find(|(_, hit)| hit == target)
            .map(|(rect, _)| *rect)
    }

    #[cfg(test)]
    pub fn popup_rect(&self, id: u32) -> Option<HitBox> {
        self.popup_rects
            .iter()
            .find(|(card_id, _)| *card_id == id)
            .map(|(_, rect)| *rect)
    }

    pub fn has_layers(&self) -> bool {
        self.background.is_some() && self.content.is_some() && self.chrome.is_some()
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

fn line_height(size: f32) -> f32 {
    size * 1.26
}

/// Wrap width with a small safety reserve so measured lines never touch
/// the card's rounded edge (the per-char table still approximates the
/// rendered Sans advances).
fn wrap_budget(max_width: f32, size: f32) -> f32 {
    (max_width - size * 0.18).max(size)
}

fn wrap_text(text: &str, max_width: f32, size: f32, weight: u16, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    let budget = wrap_budget(max_width, size);
    let measure = |s: &str| glint::desktop_widgets::text_width(s, size, weight);
    let ellipsis_w = measure("…");
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.lines() {
        let mut current = String::new();
        let mut current_w = 0.0_f32;
        let space_w = measure(" ");
        for word in paragraph.split_whitespace() {
            let word_w = measure(word);
            if word_w > budget {
                // Long unbroken word/URL: break by measured prefixes so no
                // chunk can cross the card padding.
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                    current_w = 0.0;
                }
                let mut chunk = String::new();
                let mut chunk_w = 0.0_f32;
                for ch in word.chars() {
                    let cw = measure(&ch.to_string());
                    if !chunk.is_empty() && chunk_w + cw > budget {
                        lines.push(std::mem::take(&mut chunk));
                        chunk_w = 0.0;
                    }
                    chunk.push(ch);
                    chunk_w += cw;
                }
                if !chunk.is_empty() {
                    lines.push(chunk);
                }
                continue;
            }
            let trial_w = if current.is_empty() {
                word_w
            } else {
                current_w + space_w + word_w
            };
            if trial_w <= budget {
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(word);
                current_w = trial_w;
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
            while !last.is_empty() && measure(last) + ellipsis_w > budget {
                last.pop();
            }
            last.push('…');
        }
    }
    lines
}

fn single_line(text: &str, max_width: f32, size: f32, weight: u16) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let budget = wrap_budget(max_width, size);
    let measure = |s: &str| glint::desktop_widgets::text_width(s, size, weight);
    if measure(&flat) <= budget {
        return flat;
    }
    let ellipsis_w = measure("…");
    let mut out = String::new();
    for ch in flat.chars() {
        if measure(&out) + measure(&ch.to_string()) + ellipsis_w > budget {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn glass_alpha(look: &LookConfig) -> f32 {
    if look.glass_alpha.is_finite() {
        look.glass_alpha.clamp(0.0, 1.0)
    } else {
        0.32
    }
}

fn color_alpha(color: Rgba, alpha: f32) -> Rgba {
    with_alpha(color, (color[3] * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0))
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    crate::render::mix_rgb(a, b, t)
}

fn has_default_action(notification: &Notification) -> bool {
    notification
        .actions
        .iter()
        .any(|action| action.key == DEFAULT_ACTION_KEY)
}

fn inline_reply_action(notification: &Notification) -> Option<&str> {
    notification
        .actions
        .iter()
        .find(|action| {
            let key = action.key.to_ascii_lowercase();
            key == "inline-reply" || key == "inline_reply"
        })
        .map(|action| action.key.as_str())
}

fn current_time_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0)
}

fn panel_outline(theme: &ThemePalette) -> Rgba {
    rgba(theme.outline_variant, 0.45)
}

fn card_outline(theme: &ThemePalette) -> Rgba {
    rgba(theme.outline_variant, 0.35)
}

fn panel_surface(theme: &ThemePalette, look: &LookConfig) -> Rgba {
    rgba(theme.surface_container, glass_alpha(look))
}

fn card_surface(theme: &ThemePalette, look: &LookConfig, shade: bool) -> Rgba {
    let role = if shade {
        theme.surface_container_high
    } else {
        theme.surface_container_highest
    };
    rgba(role, glass_alpha(look))
}

fn text_primary(theme: &ThemePalette) -> Rgba {
    rgba(theme.on_surface, 1.0)
}

fn text_secondary(theme: &ThemePalette) -> Rgba {
    rgba(theme.on_surface_variant, 1.0)
}

fn text_dim(theme: &ThemePalette) -> Rgba {
    rgba(theme.on_surface_variant, 0.72)
}

fn accent(theme: &ThemePalette) -> Rgba {
    rgba(theme.primary, 1.0)
}

fn on_accent(theme: &ThemePalette) -> Rgba {
    rgba(theme.on_primary, 1.0)
}

fn chip_surface(theme: &ThemePalette) -> Rgba {
    rgba(theme.secondary_container, 0.95)
}

fn chip_ink(theme: &ThemePalette) -> Rgba {
    rgba(theme.on_secondary_container, 1.0)
}

fn state_layer(color: Rgba, t: f32) -> Rgba {
    with_alpha(color, color[3] * t.clamp(0.0, 1.0))
}

fn paint_ripple(
    scene: &mut Scene,
    ripple: Option<&(NotifyHit, (f32, f32), glint::widgets::RippleTween)>,
    hit: &NotifyHit,
    rect: HitBox,
    radii: [f32; 4],
    tint: Rgba,
) {
    let Some((ripple_hit, local, tween)) = ripple else {
        return;
    };
    if ripple_hit != hit {
        return;
    }
    let (grow, fade) = tween.progress();
    let clamped = (
        local.0.clamp(0.0, rect.w.max(0.0)),
        local.1.clamp(0.0, rect.h.max(0.0)),
    );
    glint::widgets::press_ripple(
        scene,
        glint::render::Rect::new(rect.x, rect.y, rect.w, rect.h),
        radii,
        clamped,
        grow,
        fade,
        0.12,
        tint,
    );
}

#[derive(Clone, Copy)]
pub struct CardOptions<'a> {
    shade: bool,
    show_close: bool,
    show_app_name: bool,
    show_avatar: bool,
    group_count: usize,
    group_key: Option<&'a str>,
    hover: Option<&'a NotifyHit>,
    pressed: Option<&'a NotifyHit>,
    controls: Option<&'a HashMap<NotifyHit, ControlMotion>>,
    card_hover: Option<&'a HashMap<u32, f32>>,
    ripple: Option<&'a (NotifyHit, (f32, f32), glint::widgets::RippleTween)>,
    reply_open: bool,
    reply_text: &'a str,
    reply_cursor: usize,
    reply_anchor: usize,
    reply_caret_visible: bool,
    inline_reply: bool,
}

impl<'a> Default for CardOptions<'a> {
    fn default() -> Self {
        Self {
            shade: false,
            show_close: true,
            show_app_name: true,
            show_avatar: true,
            group_count: 0,
            group_key: None,
            hover: None,
            pressed: None,
            controls: None,
            card_hover: None,
            ripple: None,
            reply_open: false,
            reply_text: "",
            reply_cursor: 0,
            reply_anchor: 0,
            reply_caret_visible: true,
            inline_reply: false,
        }
    }
}

pub struct CardPaint {
    height: f32,
}

fn card_hover_value(
    card_hover: Option<&HashMap<u32, f32>>,
    hover: Option<&NotifyHit>,
    id: u32,
) -> f32 {
    if let Some(map) = card_hover {
        if let Some(value) = map.get(&id).copied() {
            return value.clamp(0.0, 1.0);
        }
        return 0.0;
    }
    let hovered = hover.is_some_and(|hit| match hit {
        NotifyHit::Close(card) | NotifyHit::Default(card) | NotifyHit::ReplyOpen(card) => {
            *card == id
        }
        NotifyHit::Invoke(card, _) | NotifyHit::ReplySend(card) | NotifyHit::ReplyInput(card) => {
            *card == id
        }
        _ => false,
    });
    f32::from(hovered)
}

fn card_hovered(options: &CardOptions<'_>, id: u32) -> bool {
    card_hover_t(options, id) > 0.01
}

fn card_hover_t(options: &CardOptions<'_>, id: u32) -> f32 {
    card_hover_value(options.card_hover, options.hover, id)
}

fn control_motion(
    controls: Option<&HashMap<NotifyHit, ControlMotion>>,
    hover: Option<&NotifyHit>,
    pressed: Option<&NotifyHit>,
    hit: &NotifyHit,
) -> ControlMotion {
    match controls {
        Some(controls) => controls.get(hit).copied().unwrap_or_default(),
        None => {
            let h = f32::from(hover == Some(hit));
            let p = f32::from(pressed == Some(hit) && hover == Some(hit));
            ControlMotion {
                hover: h,
                press: p,
                radius_t: p,
                icon_scale: 1.0 - 0.08 * p,
                jelly_stretch: 0.0,
                tint_t: 0.0,
                fill: 0.0,
            }
        }
    }
}

impl CardOptions<'_> {
    fn control(&self, hit: &NotifyHit) -> ControlMotion {
        control_motion(self.controls, self.hover, self.pressed, hit)
    }
}

fn hit_hovered(options: &CardOptions<'_>, target: &NotifyHit) -> bool {
    options.hover == Some(target)
}

fn hit_pressed(options: &CardOptions<'_>, target: &NotifyHit) -> bool {
    options.pressed == Some(target)
}

mod card;
mod shade;

pub use card::*;
pub use shade::*;

pub fn build_notifications_ui(
    snapshot: &NotificationStoreSnapshot,
    open: bool,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    top_offset: f32,
    icons: &HashMap<u32, Arc<IconAsset>>,
) -> NotificationsUi {
    // The legacy test helper preserves the historical ungrouped layout so
    // older assertions stay meaningful; production uses the default prefs.
    let mut prefs = NotificationPrefs::default();
    prefs.notif_grouping = false;
    build_notifications_ui_with_prefs(
        snapshot, &prefs, open, theme, look, width, height, top_offset, icons, 0,
    )
}

/// Build the notification overlay scene for the current snapshot and
/// effective notification preferences using the current wall clock for
/// relative timestamps.
#[allow(clippy::too_many_arguments)]
pub fn build_notifications_ui_with_prefs(
    snapshot: &NotificationStoreSnapshot,
    prefs: &NotificationPrefs,
    open: bool,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    top_offset: f32,
    icons: &HashMap<u32, Arc<IconAsset>>,
    history_start: usize,
) -> NotificationsUi {
    build_notifications_ui_with_prefs_at(
        snapshot,
        prefs,
        open,
        theme,
        look,
        width,
        height,
        top_offset,
        icons,
        history_start,
        current_time_ms(),
    )
}

/// Deterministic variant of [`build_notifications_ui_with_prefs`] with an
/// explicit `now_ms` for relative timestamp labels.
#[allow(clippy::too_many_arguments)]
pub fn build_notifications_ui_with_prefs_at(
    snapshot: &NotificationStoreSnapshot,
    prefs: &NotificationPrefs,
    open: bool,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    top_offset: f32,
    icons: &HashMap<u32, Arc<IconAsset>>,
    history_start: usize,
    now_ms: u64,
) -> NotificationsUi {
    let mut snapshot = snapshot.clone();
    if open && history_start > 0 {
        snapshot.history = snapshot.history.into_iter().skip(history_start).collect();
    }
    let state = NotifyUiState::default();
    build_notifications_ui_animated(
        &snapshot, prefs, open, theme, look, width, height, top_offset, icons, &state, now_ms,
        false,
    )
}

/// Full-featured builder used by the live shell: grouping, sections, inline
/// reply, smooth pixel scroll, hover/pressed states and popup animations.
#[allow(clippy::too_many_arguments)]
pub fn build_notifications_ui_animated(
    snapshot: &NotificationStoreSnapshot,
    prefs: &NotificationPrefs,
    open: bool,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    top_offset: f32,
    icons: &HashMap<u32, Arc<IconAsset>>,
    state: &NotifyUiState,
    now_ms: u64,
    quiet_now: bool,
) -> NotificationsUi {
    let width = width.max(1.0);
    let height = height.max(1.0);
    let side = look.dp(17.0).min(width * 0.06);
    let top = top_offset.max(look.dp(8.0));

    if open {
        return build_shade(
            snapshot, prefs, theme, look, width, height, top, side, icons, state, now_ms, quiet_now,
        );
    }

    let mut scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
    let mut hits: Vec<(HitBox, NotifyHit)> = Vec::new();
    if !prefs.toast_enabled {
        return NotificationsUi {
            scene,
            background: None,
            content: None,
            chrome: None,
            content_clip: None,
            hits,
            history_area: None,
            scrollbar_track: None,
            history_has_more: false,
            max_scroll: 0.0,
            popup_overflow: 0,
            popup_rects: Vec::new(),
            shade_rects: Vec::new(),
            row_targets: HashMap::new(),
        };
    }
    let avail_w = (width - side * 2.0).max(1.0);
    let card_w = look
        .dp(344.0)
        .min(avail_w)
        .max(avail_w.min(200.0))
        .min(width);
    let card_x = (width - side - card_w).max(0.0);
    let gap = card_gap(look);
    let mut y = top;
    let mut popup_rects = Vec::new();
    let mut row_targets = HashMap::new();

    // Leaving cards render underneath the live stack while they animate out.
    for leaving in &state.leaving {
        let progress = leaving.progress.clamp(0.0, 1.0);
        if progress >= 1.0 {
            continue;
        }
        let mut scratch = Scene::new([0.0; 4]);
        let mut scratch_hits = Vec::new();
        let options = CardOptions {
            shade: false,
            hover: None,
            pressed: None,
            inline_reply: prefs.notif_inline_reply,
            ..CardOptions::default()
        };
        draw_card(
            &mut scratch,
            &mut scratch_hits,
            &leaving.notification,
            prefs,
            card_x,
            leaving.y,
            card_w,
            options,
            theme,
            look,
            icons,
            now_ms,
        );
        let eased = crate::render::paint::cubic_bezier_ease(progress, 0.3, 0.0, 0.8, 0.15);
        scene.append_scaled_transformed(
            &scratch,
            (card_x + card_w, leaving.y),
            1.0 - 0.06 * eased,
            (0.0, leaving.start_dy - eased * look.dp(22.0)),
            1.0 - eased,
        );
    }

    let visible = prefs
        .toast_max_visible
        .clamp(1, MAX_VISIBLE_POPUPS)
        .min(snapshot.popups.len());
    for notification in snapshot.popups.iter().rev().take(visible) {
        let enter_t = state
            .popup_enter
            .get(&notification.id)
            .copied()
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let eased = if enter_t >= 1.0 {
            1.0
        } else {
            // Dynamic overshoot entry, matching the panel morphs.
            crate::render::paint::cubic_bezier_ease(enter_t, 0.05, 0.7, 0.1, 1.12)
        };
        let mut scratch = Scene::new([0.0; 4]);
        let mut scratch_hits = Vec::new();
        let options = CardOptions {
            shade: false,
            hover: state.hover.as_ref(),
            pressed: state.pressed.as_ref(),
            controls: Some(&state.controls),
            card_hover: Some(&state.card_hover),
            ripple: state.ripple.as_ref(),
            inline_reply: prefs.notif_inline_reply,
            reply_open: state.reply_open == Some(notification.id),
            reply_text: &state.reply_text,
            reply_cursor: state.reply_cursor,
            reply_anchor: state.reply_anchor,
            reply_caret_visible: state.reply_history.blink_visible_at(now_ms),
            ..CardOptions::default()
        };
        let painted_y = state.row_y(&mut row_targets, NotifyRow::Card(notification.id), y, 0.0);
        let paint = draw_card(
            &mut scratch,
            &mut scratch_hits,
            notification,
            prefs,
            card_x,
            painted_y,
            card_w,
            options,
            theme,
            look,
            icons,
            now_ms,
        );
        if y >= height || (!popup_rects.is_empty() && y + paint.height > height - look.dp(6.0)) {
            row_targets.remove(&NotifyRow::Card(notification.id));
            break;
        }
        let card_box = HitBox {
            x: card_x,
            y: painted_y,
            w: card_w,
            h: paint.height,
        };
        popup_rects.push((notification.id, card_box));
        let (drag_dx, drag_dy, drag_alpha) = match state.drag_card {
            Some((id, dx, dy)) if id == notification.id => {
                let threshold = look.dp(34.0).max(24.0);
                let up = (-dy).max(0.0);
                let resistance = if dy > 0.0 { dy * 0.25 } else { dy };
                let alpha = (1.0 - (up / (threshold * 2.2)) * 0.65).clamp(0.25, 1.0);
                (dx * 0.2, resistance, alpha)
            }
            _ => (0.0, 0.0, 1.0),
        };
        if enter_t < 1.0 {
            scene.append_scaled_transformed(
                &scratch,
                (card_x + card_w, painted_y),
                0.94 + 0.06 * eased,
                (drag_dx, drag_dy - (1.0 - eased) * look.dp(12.0)),
                (eased * drag_alpha).clamp(0.0, 1.0),
            );
        } else {
            scene.append_transformed(&scratch, (drag_dx, drag_dy), drag_alpha);
            hits.extend(scratch_hits);
        }
        y += paint.height + gap;
    }

    let overflow = snapshot.history.len().saturating_sub(popup_rects.len());
    if !snapshot.popups.is_empty() && overflow > 0 {
        let pill_h = look.dp(26.0).max(22.0);
        let text = format!("{overflow} more");
        let text_size = look.fs(10.5).max(9.0);
        let icon_size = look.dp(14.0).max(12.0);
        let pad_l = look.dp(12.0);
        let pad_r = look.dp(8.0);
        let icon_gap = look.dp(3.0);
        let text_w = measure_text(&text, text_size, 640);
        let pill_w = (pad_l + text_w + icon_gap + icon_size + pad_r)
            .min(card_w)
            .max(look.dp(68.0));
        let pill_x = card_x + (card_w - pill_w) * 0.5;
        let pill_y = popup_rects
            .last()
            .map_or(y, |(_, rect)| rect.y + rect.h + gap);
        if pill_y + pill_h <= height {
            let hover = state.hover == Some(NotifyHit::OpenCenter);
            let pressed = state.pressed == Some(NotifyHit::OpenCenter);
            let fill = if pressed {
                mix(panel_surface(theme, look), text_primary(theme), 0.12)
            } else if hover {
                mix(panel_surface(theme, look), text_primary(theme), 0.07)
            } else {
                panel_surface(theme, look)
            };
            scene.outlined_round_rect(
                pill_x,
                pill_y,
                pill_w,
                pill_h,
                pill_h * 0.5,
                1.0,
                fill,
                card_outline(theme),
            );
            let cy = pill_y + pill_h * 0.5;
            scene.text(
                pill_x + pad_l,
                text_vcenter(cy, text_size),
                text,
                text_size,
                640,
                text_secondary(theme),
                FontFamily::Sans,
            );
            scene.text_anchored(
                pill_x + pill_w - pad_r - icon_size * 0.5,
                icon_vcenter(cy, icon_size),
                "expand_more",
                icon_size,
                400,
                text_secondary(theme),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            hits.push((
                HitBox {
                    x: pill_x,
                    y: pill_y,
                    w: pill_w,
                    h: pill_h,
                },
                NotifyHit::OpenCenter,
            ));
        }
    }

    NotificationsUi {
        scene,
        background: None,
        content: None,
        chrome: None,
        content_clip: None,
        hits,
        history_area: None,
        scrollbar_track: None,
        history_has_more: false,
        max_scroll: 0.0,
        popup_overflow: overflow,
        popup_rects,
        shade_rects: Vec::new(),
        row_targets,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::notify::{NotificationAction, NotificationCloseReason};

    fn action(key: &str, label: &str) -> NotificationAction {
        NotificationAction {
            key: key.to_owned(),
            label: label.to_owned(),
        }
    }

    fn notification(id: u32, app: &str, summary: &str, body: &str) -> Notification {
        Notification {
            id,
            app_name: app.to_owned(),
            app_icon: None,
            summary: summary.to_owned(),
            body: body.to_owned(),
            actions: vec![
                action("default", "Open"),
                action("reply", "Reply"),
                action("mark", "Mark read"),
            ],
            urgency: Urgency::Normal,
            timeout_ms: 0,
            timestamp_ms: 1_000,
            sequence: id as u64,
            popup: true,
            desktop_entry: None,
            category: None,
            transient: false,
            resident: false,
            image: None,
            image_path: None,
            progress: None,
        }
    }

    #[test]
    fn collapsed_group_face_hides_its_rear_sheets() {
        let theme = ThemePalette::default();
        let mut look = LookConfig::default();
        look.glass_alpha = 0.30;
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![
                notification(1, "Mail", "First", "Message"),
                notification(2, "Mail", "Second", "Message"),
                notification(3, "Chat", "Separate", "Message"),
            ],
            unread_count: 3,
            dnd: false,
        };
        let prefs = NotificationPrefs {
            notif_grouping: true,
            ..NotificationPrefs::default()
        };
        let ui = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &NotifyUiState::default(),
            2_000,
            false,
        );
        let target = NotifyHit::ToggleGroup("mail".to_owned());
        let group = ui
            .hit_boxes()
            .filter(|(_, hit)| **hit == target)
            .map(|(rect, _)| rect)
            .max_by(|a, b| a.w.total_cmp(&b.w))
            .unwrap();
        let content = ui.content.unwrap();
        let cards = content
            .rects
            .iter()
            .filter(|rect| rect.w == group.w)
            .collect::<Vec<_>>();
        assert!(cards
            .iter()
            .any(|rect| rect.y == group.y && rect.fill[3] == 1.0));
        assert!(cards
            .iter()
            .any(|rect| rect.y != group.y && rect.fill[3] == look.glass_alpha));
    }

    #[test]
    fn moving_popups_use_visible_hits_and_exiting_popups_have_no_hits() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let prefs = NotificationPrefs::default();
        let items = vec![
            notification(1, "Mail", "First", "Message"),
            notification(2, "Chat", "Second", "Message"),
        ];
        let snapshot = NotificationStoreSnapshot {
            popups: vec![items[0].clone()],
            history: items.clone(),
            unread_count: 2,
            dnd: false,
        };
        let mut state = NotifyUiState::default();
        state.row_offsets.insert(NotifyRow::Card(1), 35.0);
        state.leaving.push(LeavingPopup {
            notification: items[1].clone(),
            progress: 0.2,
            y: 46.0,
            start_dy: 0.0,
        });
        let ui = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &state,
            2_000,
            false,
        );
        let live = ui.popup_rect(1).unwrap();
        assert_eq!(live.y, 81.0);
        assert_eq!(
            ui.hit(live.x + 5.0, live.y + 5.0),
            Some(NotifyHit::Default(1))
        );
        assert_eq!(ui.hit(live.x + 5.0, 46.0), None);
        assert!(ui.hit_box(&NotifyHit::Close(2)).is_none());
        assert_eq!(ui.row_targets.get(&NotifyRow::Card(1)), Some(&46.0));
    }

    #[test]
    fn shade_reflow_clips_painted_rows_and_hit_targets_at_the_viewport() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let prefs = NotificationPrefs::default();
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![notification(1, "Mail", "First", "Message")],
            unread_count: 1,
            dnd: false,
        };
        let mut state = NotifyUiState::default();
        let build = |state: &NotifyUiState| {
            build_notifications_ui_animated(
                &snapshot,
                &prefs,
                true,
                &theme,
                &look,
                960.0,
                600.0,
                46.0,
                &HashMap::new(),
                state,
                2_000,
                false,
            )
        };
        let settled = build(&state);
        let viewport = settled.content_clip.unwrap();
        let close = settled.hit_box(&NotifyHit::Close(1)).unwrap();
        state
            .row_offsets
            .insert(NotifyRow::Card(1), viewport.y - close.y - close.h * 0.5);
        let moving = build(&state);
        let clipped = moving.hit_box(&NotifyHit::Close(1)).unwrap();
        assert!((clipped.y - viewport.y).abs() < 0.01);
        assert!((clipped.h - close.h * 0.5).abs() < 0.01);
        assert_eq!(
            moving.content.unwrap().clip,
            Some([viewport.x, viewport.y, viewport.w, viewport.h])
        );
    }

    #[test]
    fn shade_history_can_reach_oldest_card_and_its_actions() {
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: (1..=10)
                .rev()
                .map(|id| notification(id, "Mail", &format!("Message {id}"), "A message"))
                .collect(),
            unread_count: 0,
            dnd: false,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let icons = HashMap::new();
        let first =
            build_notifications_ui(&snapshot, true, &theme, &look, 960.0, 420.0, 46.0, &icons);
        assert!(first.history_has_more);
        assert!(!first
            .hit_boxes()
            .any(|(_, hit)| *hit == NotifyHit::Close(1)));

        let last = build_notifications_ui_with_prefs(
            &snapshot,
            &NotificationPrefs::default(),
            true,
            &theme,
            &look,
            960.0,
            420.0,
            46.0,
            &icons,
            9,
        );
        assert!(!last.history_has_more);
        assert!(last.hit_boxes().any(|(_, hit)| *hit == NotifyHit::Close(1)));
    }

    #[test]
    fn rich_image_payloads_add_no_card_height() {
        // Lucid cards have no thumbnail slot: an `image-data` / `image-path`
        // payload must not resurrect the full-width picture block, so a
        // rich notification lays out exactly like the same text without one.
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let icons = HashMap::new();
        let card_h = |n: Notification| {
            let ui = build_notifications_ui(
                &NotificationStoreSnapshot {
                    popups: vec![n.clone()],
                    history: vec![n],
                    unread_count: 1,
                    dnd: false,
                },
                false,
                &theme,
                &look,
                960.0,
                600.0,
                46.0,
                &icons,
            );
            ui.popup_rects[0].1.h
        };
        let plain = card_h(notification(1, "Chat", "Photo", "A picture arrived"));
        let mut rich = notification(1, "Chat", "Photo", "A picture arrived");
        rich.image = Some(bwliss_shell::notify::NotificationImage {
            width: 2,
            height: 2,
            stride: 8,
            has_alpha: true,
            bits_per_sample: 8,
            channels: 4,
            premultiplied_rgba: true,
            data: vec![7u8; 16],
        });
        rich.image_path = Some("/tmp/photo.png".to_owned());
        assert_eq!(card_h(rich), plain);
    }

    #[test]
    fn popup_stack_shows_newest_first_and_routes_hits() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let snapshot = NotificationStoreSnapshot {
            popups: vec![
                notification(1, "Mail", "Old", "Body one"),
                notification(2, "Chat", "Middle", "Body two"),
                notification(3, "Build", "Newest", "Body three"),
            ],
            history: Vec::new(),
            unread_count: 3,
            dnd: false,
        };
        let ui = build_notifications_ui(
            &snapshot,
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
        );
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text.contains("Newest")));
        let card_box = ui
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, NotifyHit::Default(3)))
            .map(|(rect, _)| *rect)
            .expect("newest card hit");
        assert!((card_box.y - 46.0).abs() < 0.01);
        assert!(card_box.x + card_box.w <= 960.0);
        let close = ui
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, NotifyHit::Close(3)))
            .map(|(rect, _)| *rect)
            .unwrap();
        assert_eq!(
            ui.hit(close.x + close.w * 0.5, close.y + close.h * 0.5),
            Some(NotifyHit::Close(3))
        );
        let action_hit = ui
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, NotifyHit::Invoke(3, key) if key == "reply"))
            .map(|(rect, _)| *rect)
            .expect("reply action chip");
        assert_eq!(
            ui.hit(action_hit.x + 2.0, action_hit.y + 2.0),
            Some(NotifyHit::Invoke(3, "reply".to_owned()))
        );
        assert_eq!(
            ui.hit(card_box.x + 4.0, card_box.y + card_box.h - 4.0),
            Some(NotifyHit::Default(3))
        );
        assert_eq!(ui.hit(10.0, 590.0), None);
    }

    #[test]
    fn popup_without_default_opens_center_and_is_capped() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let items: Vec<Notification> = (1..=5)
            .map(|id| {
                let mut n = notification(id, "App", &format!("Title {id}"), "Body");
                n.actions.retain(|a| a.key != "default");
                n
            })
            .collect();
        let snapshot = NotificationStoreSnapshot {
            popups: items,
            history: Vec::new(),
            unread_count: 5,
            dnd: false,
        };
        let ui = build_notifications_ui(
            &snapshot,
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
        );
        assert!(!ui
            .scene
            .texts
            .iter()
            .any(|text| text.text.contains("Title 1")));
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text.contains("Title 5")));
        let top_card = ui
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, NotifyHit::OpenCenter))
            .map(|(rect, _)| *rect)
            .expect("open-center card");
        assert_eq!(
            ui.hit(top_card.x + 4.0, top_card.y + top_card.h - 4.0),
            Some(NotifyHit::OpenCenter)
        );
    }

    #[test]
    fn shade_panel_has_header_controls_history_and_scrim_close() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut first = notification(7, "Chat", "A message", "Hello there");
        first.popup = false;
        let mut second = notification(6, "Mail", "Newsletter", "Weekly digest");
        second.popup = false;
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![first, second],
            unread_count: 0,
            dnd: true,
        };
        let ui = build_notifications_ui(
            &snapshot,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
        );
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "Notifications"));
        assert!(ui.scene.texts.iter().any(|text| text.text == "Clear all"));
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text.contains("A message")));
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text.contains("Newsletter")));
        assert_eq!(ui.hit(2.0, 590.0), Some(NotifyHit::ClosePanel));
        let toggle = ui
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, NotifyHit::ToggleDnd))
            .map(|(rect, _)| *rect)
            .unwrap();
        assert_eq!(
            ui.hit(toggle.x + toggle.w * 0.5, toggle.y + toggle.h * 0.5),
            Some(NotifyHit::ToggleDnd)
        );
        let clear = ui
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, NotifyHit::ClearAll))
            .map(|(rect, _)| *rect)
            .unwrap();
        assert_eq!(
            ui.hit(clear.x + 2.0, clear.y + 2.0),
            Some(NotifyHit::ClearAll)
        );
        let close = ui
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, NotifyHit::Close(7)))
            .map(|(rect, _)| *rect)
            .unwrap();
        assert_eq!(
            ui.hit(close.x + close.w * 0.5, close.y + close.h * 0.5),
            Some(NotifyHit::Close(7))
        );
        let _ = NotificationCloseReason::DISMISSED;
    }

    #[test]
    fn closing_shade_rebuild_keeps_an_exit_face_when_popups_are_suspended() {
        // Regression: closing the shade suspends popups, so a UI rebuilt
        // in popup mode for the exit frame has no face rect and
        // `exit_frame` returns `None` (the surface snapped shut). The
        // shade rebuild always carries the panel face.
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut item = notification(7, "Chat", "A message", "Hello there");
        item.popup = false;
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![item],
            unread_count: 0,
            dnd: false,
        };
        let anchor = HitBox {
            x: 880.0,
            y: 4.0,
            w: 30.0,
            h: 28.0,
        };
        let shade = build_notifications_ui(
            &snapshot,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
        );
        let mut motion = ShadeMotion::default();
        let (start, done) = motion.frame(
            &shade.scene,
            anchor,
            true,
            std::time::Instant::now(),
            &look,
            false,
        );
        assert!(!done);
        assert!(start.unwrap().0.rects[0].w > 200.0);
    }

    #[test]
    fn icons_timestamps_and_progress_follow_preferences() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut item = notification(4, "Downloads", "File copy", "42% done");
        item.timestamp_ms = 100_000;
        item.progress = Some(42);
        let snapshot = NotificationStoreSnapshot {
            popups: vec![item.clone()],
            history: vec![item],
            unread_count: 1,
            dnd: false,
        };
        let icons = HashMap::new();

        let ui = build_notifications_ui_with_prefs_at(
            &snapshot,
            &NotificationPrefs::default(),
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &icons,
            0,
            160_000,
        );
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "Downloads · 1m"));
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "D" && text.family == FontFamily::Sans));
        let bar_y = ui
            .scene
            .texts
            .iter()
            .find(|text| text.text == "42% done")
            .map(|text| text.y + line_height(text.size) + look.dp(7.0))
            .unwrap();
        let bar_rects: Vec<_> = ui
            .scene
            .rects
            .iter()
            .filter(|rect| (rect.y - bar_y).abs() < 0.01 && rect.h <= look.dp(4.0).max(3.0) + 0.2)
            .collect();
        assert!(
            bar_rects.len() >= 3,
            "active, track and dot drawn: {bar_rects:?}"
        );

        let mut prefs = NotificationPrefs::default();
        prefs.notif_show_icons = false;
        prefs.notif_timestamps = false;
        prefs.notif_progress = false;
        let ui = build_notifications_ui_with_prefs_at(
            &snapshot, &prefs, false, &theme, &look, 960.0, 600.0, 46.0, &icons, 0, 160_000,
        );
        assert!(ui.scene.texts.iter().any(|text| text.text == "Downloads"));
        assert!(!ui.scene.texts.iter().any(|text| text.text.contains(" · ")));
        assert!(!ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "D" && text.family == FontFamily::Sans));
        let bar_rects = ui.scene.rects.iter().filter(|rect| {
            (rect.y - bar_y).abs() < 0.01
                && rect.h <= look.dp(4.0).max(3.0) + 0.2
                && rect.w < rect.h * 2.0
        });
        assert_eq!(bar_rects.count(), 0, "progress hidden when pref off");
        let close = ui
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, NotifyHit::Close(4)))
            .map(|(rect, _)| *rect)
            .unwrap();
        assert_eq!(
            ui.hit(close.x + close.w * 0.5, close.y + close.h * 0.5),
            Some(NotifyHit::Close(4))
        );
    }

    #[test]
    fn shade_panel_handles_empty_history_and_narrow_outputs() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let snapshot = NotificationStoreSnapshot::default();
        let ui = build_notifications_ui(
            &snapshot,
            true,
            &theme,
            &look,
            320.0,
            480.0,
            46.0,
            &HashMap::new(),
        );
        assert!(ui
            .scene
            .texts
            .iter()
            .any(|text| text.text == "No notifications"));
        assert!(!ui
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, NotifyHit::ClearAll)));
        for text in &ui.scene.texts {
            assert!(text.x.is_finite() && text.x >= 0.0 && text.x <= 320.0);
        }
    }

    #[test]
    fn grouping_sections_and_expand_collapse() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut a = notification(3, "Chat", "Newest", "body");
        a.timestamp_ms = 1_000_000;
        let mut b = notification(2, "Chat", "Older", "body");
        b.timestamp_ms = 900_000;
        let mut c = notification(1, "Mail", "Mail title", "body");
        c.timestamp_ms = 800_000;
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![a, b, c],
            unread_count: 3,
            dnd: false,
        };
        let prefs = NotificationPrefs::default();
        let ui = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            700.0,
            46.0,
            &HashMap::new(),
            &NotifyUiState::default(),
            1_000_000,
            false,
        );
        assert!(ui.scene.texts.iter().any(|t| t.text == "New"));
        // Collapsed group shows only the newest card and a count badge.
        assert!(ui.scene.texts.iter().any(|t| t.text == "Newest"));
        assert!(!ui.scene.texts.iter().any(|t| t.text == "Older"));
        assert!(ui
            .hits
            .iter()
            .any(|(_, h)| matches!(h, NotifyHit::ToggleGroup(k) if k == "chat")));

        let mut state = NotifyUiState::default();
        state.expanded_groups.insert("chat".to_owned());
        let expanded = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            700.0,
            46.0,
            &HashMap::new(),
            &state,
            1_000_000,
            false,
        );
        assert!(expanded.scene.texts.iter().any(|t| t.text == "Older"));
        assert!(expanded
            .hits
            .iter()
            .any(|(_, h)| matches!(h, NotifyHit::ClearGroup(k) if k == "chat")));
    }

    #[test]
    fn inline_reply_moves_from_chip_to_input_and_send() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut item = notification(9, "Chat", "Hi", "Message");
        item.actions = vec![action("inline-reply", "Reply"), action("mark", "Mark")];
        let snapshot = NotificationStoreSnapshot {
            popups: vec![item],
            history: Vec::new(),
            unread_count: 1,
            dnd: false,
        };
        let prefs = NotificationPrefs::default();
        let ui = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &NotifyUiState::default(),
            current_time_ms(),
            false,
        );
        let reply_hit = ui
            .hits
            .iter()
            .find(|(_, h)| *h == NotifyHit::ReplyOpen(9))
            .map(|(r, _)| *r)
            .expect("reply chip");
        assert_eq!(
            ui.hit(reply_hit.x + 2.0, reply_hit.y + 2.0),
            Some(NotifyHit::ReplyOpen(9))
        );
        let mut state = NotifyUiState::default();
        state.reply_open = Some(9);
        state.reply_text = "hello".to_owned();
        let open = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &state,
            current_time_ms(),
            false,
        );
        assert!(open.scene.texts.iter().any(|t| t.text == "hello"));
        assert!(open.hits.iter().any(|(_, h)| *h == NotifyHit::ReplySend(9)));
        let reply_input = open
            .hits
            .iter()
            .find(|(_, h)| *h == NotifyHit::ReplyInput(9))
            .map(|(rect, _)| *rect)
            .expect("reply input hit region");
        assert_eq!(open.hit_box(&NotifyHit::ReplyInput(9)), Some(reply_input));
        assert_eq!(
            open.hit(reply_input.x + 20.0, reply_input.y + reply_input.h * 0.5),
            Some(NotifyHit::ReplyInput(9))
        );
        assert_eq!(
            open.hit(
                reply_input.x + reply_input.w * 0.5,
                reply_input.y + reply_input.h * 0.5
            ),
            Some(NotifyHit::ReplyInput(9))
        );
    }

    #[test]
    fn smooth_scroll_offsets_content_and_tracks_max_scroll() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: (1..=12)
                .rev()
                .map(|id| notification(id, &format!("App{id}"), &format!("Message {id}"), "Body"))
                .collect(),
            unread_count: 0,
            dnd: false,
        };
        let prefs = NotificationPrefs::default();
        let mut state = NotifyUiState::default();
        state.pressed = None;
        let top = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            480.0,
            46.0,
            &HashMap::new(),
            &state,
            1_000_000,
            false,
        );
        let top_y = top
            .scene
            .texts
            .iter()
            .find(|t| t.text == "Message 12")
            .map(|t| t.y)
            .expect("top card");
        state.scroll_px = 37.0;
        let scrolled = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            480.0,
            46.0,
            &HashMap::new(),
            &state,
            1_000_000,
            false,
        );
        let scrolled_y = scrolled
            .scene
            .texts
            .iter()
            .find(|t| t.text == "Message 12")
            .map(|t| t.y)
            .expect("scrolled card");
        assert!((top_y - scrolled_y - 37.0).abs() < 0.01);
        assert!(scrolled.max_scroll > 0.0);
        assert!(scrolled.content_clip.is_some());
    }
    #[test]
    fn reply_edit_tracks_selection_cursor_and_blink_state() {
        let mut state = NotifyUiState::default();
        state.reply_open = Some(9);
        state.reset_reply_blink(100);
        let mut edit = state.reply_edit();
        edit.apply_paste("hello world");
        assert!(state.store_reply_edit(edit));
        assert_eq!(state.reply_text, "hello world");
        assert_eq!(state.reply_cursor, 11);
        let mut edit = state.reply_edit();
        edit.apply_key(
            &glint::text_input::TextInputKey::Insert("a".into()),
            false,
            true,
        );
        assert!(edit.has_selection());
        assert_eq!(edit.selected_text(), "hello world");
        assert!(!state.store_reply_edit(edit));
        assert_eq!(state.reply_text, "hello world");
        assert!(state.reply_edit().has_selection());
        state.reset_reply_blink(200);
        assert!(state.reply_history.blink_visible_at(200));
        assert!(!state.reply_history.blink_visible_at(700));
        state.clear_reply();
        assert!(state.reply_open.is_none());
        assert!(state.reply_text.is_empty());
        assert_eq!(state.reply_cursor, 0);
        assert_eq!(state.reply_anchor, 0);
        assert!(state.reply_history.blink_visible_at(0));
    }

    #[test]
    fn card_radii_follow_lucid_and_clamp_against_capsule_bloat() {
        let theme = ThemePalette::default();
        let mut look = LookConfig::default();
        look.corner_scale = 1.5;
        let item = notification(1, "Mail", "Short", "Hi");
        let snapshot = NotificationStoreSnapshot {
            popups: vec![item.clone()],
            history: vec![item],
            unread_count: 1,
            dnd: false,
        };
        let popup = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &NotifyUiState::default(),
            1_000,
            false,
        );
        let card = &popup.scene.rects[0];
        assert!(
            card.radii[0] <= card.h * 0.36 + 0.01,
            "popup radius should not bloat into a capsule: r={} h={}",
            card.radii[0],
            card.h
        );
        let shade = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &NotifyUiState::default(),
            1_000,
            false,
        );
        let shade_card = shade
            .content
            .as_ref()
            .expect("shade content")
            .rects
            .first()
            .expect("shade card rect");
        assert!(
            shade_card.radii[0] < card.radii[0],
            "shade card radius ({}) should be tighter than popup radius ({})",
            shade_card.radii[0],
            card.radii[0]
        );
    }

    #[test]
    fn header_and_summary_stay_tight_and_avatar_is_contain_fitted() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let item = notification(1, "Discord", "Maya sent a photo", "Check this out");
        let mut icons = HashMap::new();
        icons.insert(
            1,
            Arc::new(IconAsset {
                width: 320,
                height: 200,
                pixels: vec![255u8; 320 * 200 * 4].into(),
                key: bwliss_shell::icons::IconKey {
                    path: std::path::PathBuf::from("/fixture/discord-wide.png"),
                    size: 320,
                    mtime_ns: 0,
                    hash: 42,
                },
            }),
        );
        let snapshot = NotificationStoreSnapshot {
            popups: vec![item.clone()],
            history: vec![item],
            unread_count: 1,
            dnd: false,
        };
        let ui = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &icons,
            &NotifyUiState::default(),
            1_000,
            false,
        );
        let header = ui
            .scene
            .texts
            .iter()
            .find(|t| t.text.starts_with("Discord"))
            .expect("header text");
        let summary = ui
            .scene
            .texts
            .iter()
            .find(|t| t.text.contains("Maya"))
            .expect("summary text");
        let gap = summary.y - (header.y + header.size);
        assert!(
            gap < look.dp(10.0),
            "summary should sit close beneath header label, got gap={gap}"
        );
        assert_eq!(
            ui.scene.images.len(),
            1,
            "only the small avatar image is drawn"
        );
        let img = &ui.scene.images[0];
        let avatar_max = look.dp(28.0).max(22.0);
        assert!(img.w <= avatar_max + 0.01 && img.h <= avatar_max + 0.01);
        assert!(
            (img.w / img.h - 1.6).abs() < 0.05,
            "wide avatar should stay contain-fitted: {}x{}",
            img.w,
            img.h
        );
    }

    #[test]
    fn action_chips_wrap_onto_second_row_instead_of_dropping() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut many = notification(5, "Discord", "Design thread", "Checking chip wrap");
        many.actions = vec![
            action("inline-reply", "Reply"),
            action("mark", "Mark as read"),
            action("archive", "Archive thread"),
            action("mute", "Mute channel"),
        ];
        let mut one = many.clone();
        one.actions = vec![action("inline-reply", "Reply")];
        let build = |n: Notification| {
            build_notifications_ui_animated(
                &NotificationStoreSnapshot {
                    popups: vec![n.clone()],
                    history: vec![n],
                    unread_count: 1,
                    dnd: false,
                },
                &NotificationPrefs::default(),
                false,
                &theme,
                &look,
                960.0,
                600.0,
                46.0,
                &HashMap::new(),
                &NotifyUiState::default(),
                1_000,
                false,
            )
        };
        let ui_many = build(many);
        let ui_one = build(one);
        let reply = ui_many
            .hit_box(&NotifyHit::ReplyOpen(5))
            .expect("reply chip");
        let mute = ui_many
            .hit_box(&NotifyHit::Invoke(5, "mute".to_owned()))
            .expect("mute chip");
        assert!(
            mute.y > reply.y,
            "long action set should wrap onto a second row: reply={reply:?} mute={mute:?}"
        );
        let card = ui_many.popup_rects[0].1;
        assert!(
            mute.x + mute.w <= card.x + card.w && mute.y + mute.h <= card.y + card.h,
            "wrapped chip must stay inside card bounds: mute={mute:?} card={card:?}"
        );
        assert!(
            card.h > ui_one.popup_rects[0].1.h + look.dp(20.0),
            "card height should grow for wrapped chip row"
        );
    }

    #[test]
    fn progress_bar_zero_percent_has_no_leading_gap_and_critical_uses_alert_icon() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut dl = notification(2, "Downloads", "archive.tar", "Starting");
        dl.progress = Some(0);
        let mut crit = notification(3, "System", "Low battery", "Plug in charger");
        crit.urgency = Urgency::Critical;
        let snapshot = NotificationStoreSnapshot {
            popups: vec![dl, crit],
            history: Vec::new(),
            unread_count: 2,
            dnd: false,
        };
        let ui = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &NotifyUiState::default(),
            1_000,
            false,
        );
        let dl_text = ui
            .scene
            .texts
            .iter()
            .find(|t| t.text == "Starting")
            .expect("body text");
        let bar_y = dl_text.y + line_height(dl_text.size) + look.dp(7.0);
        let track = ui
            .scene
            .rects
            .iter()
            .find(|r| {
                (r.y - bar_y).abs() < 0.01 && r.h <= look.dp(4.0).max(3.0) + 0.2 && r.w > 20.0
            })
            .expect("0% empty track");
        assert!(
            (track.x - dl_text.x).abs() < 0.01,
            "0% track should start flush at text_x ({}), got {}",
            dl_text.x,
            track.x
        );
        assert!(
            ui.scene
                .texts
                .iter()
                .any(|t| t.text == "notifications_active" && t.family == FontFamily::Icons),
            "critical notification without image should show alert icon"
        );
    }

    #[test]
    fn shade_hides_expand_all_for_single_items_and_flips_to_collapse_all() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let prefs = NotificationPrefs::default();
        let solo = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![notification(1, "Mail", "Only one", "Hi")],
            unread_count: 1,
            dnd: false,
        };
        let solo_ui = build_notifications_ui_animated(
            &solo,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &NotifyUiState::default(),
            1_000,
            false,
        );
        assert!(
            !solo_ui
                .scene
                .texts
                .iter()
                .any(|t| t.text == "Expand all" || t.text == "Collapse all"),
            "no expand/collapse toggle when no group has multiple items"
        );
        let grouped = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![
                notification(2, "Discord", "Second", "b"),
                notification(1, "Discord", "First", "a"),
            ],
            unread_count: 2,
            dnd: false,
        };
        let collapsed = build_notifications_ui_animated(
            &grouped,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &NotifyUiState::default(),
            1_000,
            false,
        );
        assert!(collapsed.scene.texts.iter().any(|t| t.text == "Expand all"));
        let mut state = NotifyUiState::default();
        state.expanded_groups.insert("discord".to_owned());
        let expanded = build_notifications_ui_animated(
            &grouped,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &state,
            1_000,
            false,
        );
        assert!(expanded
            .scene
            .texts
            .iter()
            .any(|t| t.text == "Collapse all"));
        assert!(expanded.scene.texts.iter().any(|t| t.text == "Discord · 2"));
    }

    #[test]
    fn shade_clips_scrolled_hits_to_viewport_and_stays_in_narrow_outputs() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let prefs = NotificationPrefs::default();
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: (1..=12)
                .rev()
                .map(|id| notification(id, &format!("App{id}"), &format!("Title {id}"), "Body"))
                .collect(),
            unread_count: 12,
            dnd: false,
        };
        let mut state = NotifyUiState::default();
        state.scroll_px = 120.0;
        let ui = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            460.0,
            46.0,
            &HashMap::new(),
            &state,
            1_000,
            false,
        );
        let clip = ui.content_clip.expect("viewport clip");
        for (rect, hit) in ui.hit_boxes() {
            if matches!(
                hit,
                NotifyHit::Close(_)
                    | NotifyHit::Invoke(_, _)
                    | NotifyHit::Default(_)
                    | NotifyHit::ReplyOpen(_)
                    | NotifyHit::ClearGroup(_)
                    | NotifyHit::ToggleGroup(_)
            ) {
                assert!(
                    rect.y >= clip.y - 0.01 && rect.y + rect.h <= clip.y + clip.h + 0.01,
                    "content hit {hit:?} escaped viewport clip {clip:?}: {rect:?}"
                );
            }
        }
        // Ultra-narrow output: popup and shade stay within [0, width].
        for w in [260.0_f32, 180.0_f32] {
            let popup = build_notifications_ui_animated(
                &NotificationStoreSnapshot {
                    popups: vec![notification(
                        1,
                        "Mail",
                        "Long title here",
                        "Long body text here",
                    )],
                    history: vec![notification(
                        1,
                        "Mail",
                        "Long title here",
                        "Long body text here",
                    )],
                    unread_count: 1,
                    dnd: false,
                },
                &prefs,
                false,
                &theme,
                &look,
                w,
                500.0,
                46.0,
                &HashMap::new(),
                &NotifyUiState::default(),
                1_000,
                false,
            );
            let card = popup.popup_rects[0].1;
            assert!(
                card.x >= -0.01 && card.x + card.w <= w + 0.01,
                "popup overflowed width={w}: {card:?}"
            );
            let shade = build_notifications_ui_animated(
                &NotificationStoreSnapshot::default(),
                &prefs,
                true,
                &theme,
                &look,
                w,
                500.0,
                46.0,
                &HashMap::new(),
                &NotifyUiState::default(),
                1_000,
                false,
            );
            let panel = &shade.scene.rects[0];
            assert!(
                panel.x >= -0.01 && panel.x + panel.w <= w + 0.01,
                "shade overflowed width={w}: {panel:?}"
            );
        }
    }

    #[test]
    fn expanded_group_truncates_long_app_name_and_keeps_avatar_fallback() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let prefs = NotificationPrefs::default();
        let long_app = "Visual Studio Code Insiders Edition With A Very Long Name";
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![
                notification(2, long_app, "Build done", "All ok"),
                notification(1, long_app, "Lint done", "0 warnings"),
            ],
            unread_count: 2,
            dnd: false,
        };
        let mut state = NotifyUiState::default();
        state.expanded_groups.insert(long_app.to_lowercase());
        let ui = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &state,
            1_000,
            false,
        );
        let clear = ui
            .hit_box(&NotifyHit::ClearGroup(long_app.to_lowercase()))
            .expect("group clear button");
        let heading = ui
            .scene
            .texts
            .iter()
            .find(|t| t.text.starts_with("Visual Studio"))
            .expect("truncated heading");
        assert!(
            heading.text.ends_with('…'),
            "long group heading should elide: {:?}",
            heading.text
        );
        assert!(heading.x < clear.x);
        assert!(
            ui.scene
                .texts
                .iter()
                .any(|t| t.text == "V" && t.family == FontFamily::Sans),
            "expanded group heading without icon should render initial fallback"
        );
    }

    #[test]
    fn expanded_group_without_timestamps_places_summary_beside_close() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut prefs = NotificationPrefs::default();
        prefs.notif_timestamps = false;
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![
                notification(2, "Chat", "Top message", "Body two"),
                notification(1, "Chat", "Older message", "Body one"),
            ],
            unread_count: 2,
            dnd: false,
        };
        let mut state = NotifyUiState::default();
        state.expanded_groups.insert("chat".to_owned());
        let ui = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &state,
            1_000,
            false,
        );
        let summary = ui
            .scene
            .texts
            .iter()
            .find(|t| t.text == "Top message")
            .expect("expanded card summary");
        let close = ui.hit_box(&NotifyHit::Close(2)).expect("close button");
        assert!(
            (summary.y - close.y).abs() < look.dp(6.0),
            "summary should share top row with close when header is empty: summary_y={} close_y={}",
            summary.y,
            close.y
        );
    }

    #[test]
    fn control_anims_drive_jelly_corner_morph_and_dnd_icon_fill() {
        let look = LookConfig::default();
        let mut state = NotifyUiState::default();
        state.hover = Some(NotifyHit::ClearAll);
        state.pressed = Some(NotifyHit::ClearAll);
        assert!(state.advance_control_anims(0.016, true, &look, false));
        let pressed = state.control(&NotifyHit::ClearAll);
        assert!(pressed.hover > 0.0);
        assert!(pressed.press > 0.0);
        assert!(pressed.radius_t > 0.0);
        assert!(pressed.icon_scale < 1.0);
        if look.jelly_motion {
            assert!(pressed.jelly_stretch.abs() > 0.0);
        }
        for _ in 0..25 {
            state.advance_control_anims(0.02, true, &look, false);
        }
        assert!((state.dnd_t - 1.0).abs() < 0.02);
        let dnd_motion = state.control(&NotifyHit::ToggleDnd);
        assert!((dnd_motion.fill - 1.0).abs() < 0.02);

        state.pressed = None;
        state.hover = None;
        assert!(state.advance_control_anims(0.016, false, &look, true));
        assert_eq!(state.dnd_t, 0.0);
    }

    #[test]
    fn press_ripple_bakes_into_shade_buttons_and_respects_reduced_motion() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![notification(1, "Mail", "Hello", "World")],
            unread_count: 1,
            dnd: false,
        };
        let mut state = NotifyUiState::default();
        state.start_ripple(NotifyHit::ToggleDnd, (12.0, 12.0), false, 1.0);
        assert!(state.ripple_active());
        assert!(state.advance_ripple(0.08, false));
        let ui = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &state,
            2_000,
            false,
        );
        let chrome = ui.chrome.expect("shade chrome layer");
        assert!(chrome
            .rects
            .iter()
            .any(|rect| matches!(rect.mask, glint::render::RectMask::Circle { .. })));

        state.start_ripple(NotifyHit::ToggleDnd, (12.0, 12.0), true, 1.0);
        assert!(!state.ripple_active());
    }

    #[test]
    fn scrollbar_track_exposes_hitbox_and_respects_alpha_hover_and_drag() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: (1..=14)
                .rev()
                .map(|id| notification(id, &format!("App{id}"), &format!("Title {id}"), "Body"))
                .collect(),
            unread_count: 14,
            dnd: false,
        };
        let mut state = NotifyUiState::default();
        let hidden = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            true,
            &theme,
            &look,
            960.0,
            460.0,
            46.0,
            &HashMap::new(),
            &state,
            2_000,
            false,
        );
        let track = hidden.scrollbar_track.expect("scrollable track hitbox");
        let hidden_chrome = hidden.chrome.expect("chrome");
        assert!(!hidden_chrome
            .rects
            .iter()
            .any(|rect| rect.x >= track.x - 4.0 && rect.w < 10.0 && rect.h > 10.0));

        state.scrollbar_alpha = 1.0;
        state.scrollbar_hover_t = 1.0;
        state.scrollbar_drag_t = 1.0;
        let visible = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            true,
            &theme,
            &look,
            960.0,
            460.0,
            46.0,
            &HashMap::new(),
            &state,
            2_000,
            false,
        );
        let visible_chrome = visible.chrome.expect("chrome");
        let thumb = visible_chrome
            .rects
            .iter()
            .find(|rect| rect.x >= track.x - 4.0 && rect.w < 12.0 && rect.h > 10.0)
            .expect("visible scrollbar thumb");
        assert!(thumb.w > look.dp(4.0));
        assert!(thumb.fill[0] > 0.9 && thumb.fill[1] > 0.9 && thumb.fill[2] > 0.9);
    }

    #[test]
    fn swipe_drag_shifts_shade_and_popup_cards_with_fade() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let item = notification(1, "Chat", "Swipe me", "Drag test");
        let snapshot = NotificationStoreSnapshot {
            popups: vec![item.clone()],
            history: vec![item],
            unread_count: 1,
            dnd: false,
        };
        let mut rest = NotifyUiState::default();
        let base_shade = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &rest,
            2_000,
            false,
        );
        rest.drag_card = Some((1, 42.0, 0.0));
        let dragged_shade = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &rest,
            2_000,
            false,
        );
        let base_x = base_shade
            .content
            .as_ref()
            .unwrap()
            .texts
            .iter()
            .find(|t| t.text == "Swipe me")
            .unwrap()
            .x;
        let dragged_title = dragged_shade
            .content
            .as_ref()
            .unwrap()
            .texts
            .iter()
            .find(|t| t.text == "Swipe me")
            .unwrap();
        assert!((dragged_title.x - (base_x + 42.0)).abs() < 0.01);
        assert!(dragged_title.color[3] < 1.0);

        rest.drag_card = Some((1, 0.0, -30.0));
        let dragged_popup = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &rest,
            2_000,
            false,
        );
        let popup_title = dragged_popup
            .scene
            .texts
            .iter()
            .find(|t| t.text == "Swipe me")
            .unwrap();
        assert!(popup_title.color[3] < 1.0);
    }

    #[test]
    fn group_unfold_interpolates_panel_height_and_crossfades_cards() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let prefs = NotificationPrefs::default();
        let mut a = notification(2, "Chat", "Newest", "Body two");
        a.timestamp_ms = 2_000;
        let mut b = notification(1, "Chat", "Older", "Body one");
        b.timestamp_ms = 1_500;
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![a, b],
            unread_count: 2,
            dnd: false,
        };
        let build = |state: &NotifyUiState| {
            build_notifications_ui_animated(
                &snapshot,
                &prefs,
                true,
                &theme,
                &look,
                960.0,
                700.0,
                46.0,
                &HashMap::new(),
                state,
                2_000,
                false,
            )
        };
        let collapsed = build(&NotifyUiState::default());
        let collapsed_h = collapsed.scene.rects[0].h;

        let mut expanded_state = NotifyUiState::default();
        expanded_state.expanded_groups.insert("chat".to_owned());
        let expanded = build(&expanded_state);
        let expanded_h = expanded.scene.rects[0].h;
        assert!(expanded_h > collapsed_h + look.dp(40.0));

        let mut mid_state = expanded_state.clone();
        mid_state.group_progress.insert("chat".to_owned(), 0.5);
        let mid = build(&mid_state);
        let mid_h = mid.scene.rects[0].h;
        assert!(mid_h > collapsed_h && mid_h < expanded_h);
        assert!(mid.scene.texts.iter().any(|t| t.text == "Older"));
        assert!(mid.scene.texts.iter().any(|t| t.text == "Chat · 2"));
        assert!(mid.hit_box(&NotifyHit::ToggleGroup("chat".to_owned())).is_some());
    }

    #[test]
    fn dnd_toggle_crossfades_status_and_empty_state() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let prefs = NotificationPrefs::default();
        let empty = NotificationStoreSnapshot::default();
        let mut state = NotifyUiState::default();
        state.dnd_animating = true;
        state.dnd_t = 0.3;
        state.dnd_pulse = 0.6;
        let ui = build_notifications_ui_animated(
            &empty,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &state,
            2_000,
            false,
        );
        let chrome = ui.chrome.expect("chrome layer");
        assert!(chrome
            .rects
            .iter()
            .any(|rect| matches!(rect.mask, glint::render::RectMask::SoftShadow(_))));
        assert!(chrome.texts.iter().any(|t| t.text == "Nothing waiting"));
        assert!(chrome
            .texts
            .iter()
            .any(|t| t.text == "Do Not Disturb · 0 waiting" && t.fade_right.is_some()));
        let content = ui.content.expect("content layer");
        assert!(content.texts.iter().any(|t| t.text == "done_all"));
        assert!(content.texts.iter().any(|t| t.text == "bedtime"));
        assert!(content
            .texts
            .iter()
            .any(|t| t.text == "New notifications will show up here"));
        assert!(content
            .texts
            .iter()
            .any(|t| t.text == "Notifications are being held back"));
    }

    #[test]
    fn shade_arrival_expands_height_and_leaving_card_has_no_hits() {
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let prefs = NotificationPrefs::default();
        let item = notification(1, "Mail", "Incoming", "Body");
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![item.clone()],
            unread_count: 1,
            dnd: false,
        };
        let settled = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &NotifyUiState::default(),
            2_000,
            false,
        );
        let mut entering_state = NotifyUiState::default();
        entering_state.shade_enter.insert(1, 0.25);
        let entering = build_notifications_ui_animated(
            &snapshot,
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &entering_state,
            2_000,
            false,
        );
        assert!(entering.scene.rects[0].h < settled.scene.rects[0].h);
        assert!(entering.hit_box(&NotifyHit::Close(1)).is_none());

        let mut leaving_state = NotifyUiState::default();
        leaving_state.shade_leaving.push(LeavingShadeCard {
            notification: item,
            progress: 0.4,
            y: 120.0,
            height: 72.0,
            start_dx: 90.0,
            show_app_name: true,
            show_avatar: true,
        });
        let leaving = build_notifications_ui_animated(
            &NotificationStoreSnapshot::default(),
            &prefs,
            true,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &leaving_state,
            2_000,
            false,
        );
        let content = leaving.content.as_ref().expect("content layer");
        let title = content
            .texts
            .iter()
            .find(|t| t.text == "Incoming")
            .expect("leaving card painted");
        assert!(title.color[3] < 1.0);
        assert!(leaving.hit_box(&NotifyHit::Close(1)).is_none());
    }
}
