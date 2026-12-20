// SPDX-License-Identifier: LicenseRef-Unknown
//! Notification popup cards and shade panel painted into a Bwliss scene.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bwliss_shell::icons::IconAsset;
use bwliss_shell::look::LookConfig;
use bwliss_shell::notify::{
    relative_age_label, Notification, NotificationPrefs, NotificationStoreSnapshot, Urgency,
};
use bwliss_shell::theme::ThemePalette;
use bwliss_shell::widgets::{local_utc_offset_minutes, DateTime};

use crate::render::{with_alpha, FontFamily, Rgba, Scene, TextAnchor};

mod motion;

/// Hard upper bound for simultaneously visible popups (`toastMaxVisible` 1..=6).
pub const MAX_VISIBLE_POPUPS: usize = 6;
const CARD_GAP: f32 = 8.0;
const GROUP_GAP: f32 = 6.0;
const DEFAULT_ACTION_KEY: &str = "default";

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

#[derive(Clone, Debug, PartialEq, Eq)]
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
    ReplyCancel,
    Noop,
}

/// One popup card that is leaving the stack and still animating out.
#[derive(Clone, Debug)]
pub struct LeavingPopup {
    pub notification: Notification,
    pub progress: f32,
    pub y: f32,
}

/// Mutable interaction/animation state owned by the Wayland shell.
#[derive(Clone, Debug, Default)]
pub struct NotifyUiState {
    pub hover: Option<NotifyHit>,
    pub pressed: Option<NotifyHit>,
    /// Smooth pixel scroll offset for the shade history.
    pub scroll_px: f32,
    pub expanded_groups: HashSet<String>,
    pub reply_open: Option<u32>,
    pub reply_text: String,
    /// Popup arrival progress 0..=1; missing entries are settled.
    pub popup_enter: HashMap<u32, f32>,
    /// Cards that just left the popup stack.
    pub leaving: Vec<LeavingPopup>,
    /// Optional image thumbnail assets keyed by notification id.
    pub thumbnails: HashMap<u32, Arc<IconAsset>>,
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
    pub history_has_more: bool,
    pub max_scroll: f32,
    #[allow(dead_code)]
    pub popup_overflow: usize,
    /// Settled popup card rectangles keyed by notification id.
    pub popup_rects: Vec<(u32, HitBox)>,
}

impl NotificationsUi {
    pub fn entry_frame(
        &self,
        anchor: HitBox,
        shade: bool,
        elapsed_ms: f32,
        look: &LookConfig,
    ) -> Option<Scene> {
        motion::entry_frame(&self.scene, anchor, shade, elapsed_ms, look)
    }

    pub fn exit_frame(
        &self,
        anchor: HitBox,
        shade: bool,
        elapsed_ms: f32,
        look: &LookConfig,
    ) -> Option<Scene> {
        motion::exit_frame(&self.scene, anchor, shade, elapsed_ms, look)
    }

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
    size * 1.15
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

fn single_line(text: &str, max_width: f32, size: f32) -> String {
    let mut out = wrap_text(text, max_width, size, 1)
        .pop()
        .unwrap_or_default();
    let char_w = (size * 0.56).max(1.0);
    let cap = ((max_width / char_w).floor() as usize).max(1);
    if out.chars().count() > cap {
        let mut chars: Vec<char> = out.chars().collect();
        chars.truncate(cap.saturating_sub(1));
        chars.push('…');
        out = chars.into_iter().collect();
    }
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

fn card_outline(theme: &ThemePalette) -> Rgba {
    rgba(theme.outline_variant, 0.35)
}

fn panel_surface(theme: &ThemePalette, look: &LookConfig) -> Rgba {
    rgba(theme.surface_container, glass_alpha(look))
}

fn card_surface(theme: &ThemePalette, look: &LookConfig, shade: bool) -> Rgba {
    if shade {
        rgba(theme.surface_container_high, glass_alpha(look))
    } else {
        rgba(
            theme.surface_container_high,
            (glass_alpha(look) + 0.05).clamp(0.0, 1.0),
        )
    }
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
    reply_open: bool,
    reply_text: &'a str,
    inline_reply: bool,
    thumbnail: Option<&'a Arc<IconAsset>>,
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
            reply_open: false,
            reply_text: "",
            inline_reply: false,
            thumbnail: None,
        }
    }
}

pub struct CardPaint {
    height: f32,
}

fn card_hovered(options: &CardOptions<'_>, id: u32) -> bool {
    options.hover.is_some_and(|hit| match hit {
        NotifyHit::Close(card) | NotifyHit::Default(card) | NotifyHit::ReplyOpen(card) => {
            *card == id
        }
        NotifyHit::Invoke(card, _) | NotifyHit::ReplySend(card) => *card == id,
        _ => false,
    })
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
    let side = look.dp(17.0);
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
            history_has_more: false,
            max_scroll: 0.0,
            popup_overflow: 0,
            popup_rects: Vec::new(),
        };
    }
    let card_w = look.dp(344.0).min(width - side * 2.0).max(220.0);
    let card_x = width - side - card_w;
    let mut y = top;
    let mut popup_rects = Vec::new();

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
            thumbnail: state.thumbnails.get(&leaving.notification.id),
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
            (0.0, -eased * look.dp(18.0)),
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
            crate::render::paint::cubic_bezier_ease(enter_t, 0.05, 0.7, 0.1, 1.0)
        };
        let mut scratch = Scene::new([0.0; 4]);
        let mut scratch_hits = Vec::new();
        let options = CardOptions {
            shade: false,
            hover: state.hover.as_ref(),
            pressed: state.pressed.as_ref(),
            inline_reply: prefs.notif_inline_reply,
            reply_open: state.reply_open == Some(notification.id),
            reply_text: &state.reply_text,
            thumbnail: state.thumbnails.get(&notification.id),
            ..CardOptions::default()
        };
        let paint = draw_card(
            &mut scratch,
            &mut scratch_hits,
            notification,
            prefs,
            card_x,
            y,
            card_w,
            options,
            theme,
            look,
            icons,
            now_ms,
        );
        if y >= height {
            break;
        }
        let card_box = HitBox {
            x: card_x,
            y,
            w: card_w,
            h: paint.height,
        };
        popup_rects.push((notification.id, card_box));
        if enter_t < 1.0 {
            scene.append_scaled_transformed(
                &scratch,
                (card_x + card_w, y),
                0.94 + 0.06 * eased,
                (0.0, -(1.0 - eased) * look.dp(12.0)),
                eased,
            );
        } else {
            scene.append_transformed(&scratch, (0.0, 0.0), 1.0);
            hits.extend(scratch_hits);
        }
        y += paint.height + CARD_GAP;
    }

    let overflow = snapshot.history.len().saturating_sub(visible);
    if !snapshot.popups.is_empty() && overflow > 0 {
        let pill_h = look.dp(26.0);
        let text = format!("{overflow} more");
        let text_size = look.fs(10.0).max(8.0);
        let text_w = text.chars().count() as f32 * text_size * 0.58;
        let pill_w = (text_w + look.dp(4.0) + look.dp(13.0) + look.dp(22.0)).max(look.dp(60.0));
        let pill_x = card_x + (card_w - pill_w) * 0.5;
        let pill_y = y;
        if pill_y + pill_h <= height {
            let hover = state.hover == Some(NotifyHit::OpenCenter);
            let fill = if hover {
                rgba(theme.surface_container_highest, 0.92)
            } else {
                panel_surface(theme, look)
            };
            scene.round_rect(pill_x, pill_y, pill_w, pill_h, pill_h * 0.5, fill);
            scene.text(
                pill_x + look.dp(11.0),
                pill_y + (pill_h - text_size * 1.22) * 0.5,
                text,
                text_size,
                650,
                text_secondary(theme),
                FontFamily::Sans,
            );
            scene.text_anchored(
                pill_x + pill_w - look.dp(11.0) - look.dp(13.0) * 0.5,
                pill_y + (pill_h - look.dp(13.0)) * 0.5,
                "expand_more",
                look.dp(13.0),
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
        history_has_more: false,
        max_scroll: 0.0,
        popup_overflow: overflow,
        popup_rects,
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
        let start = shade
            .exit_frame(anchor, true, 0.0, &look)
            .expect("shade exit frame at t=0");
        assert!(start.rects[0].w > 200.0, "panel face kept: {:?}", start.rects[0]);
        // The shade exit (220ms) outlasts the popup exit (190ms).
        let late = look.bar_ms(200.0);
        assert!(shade.exit_frame(anchor, true, late, &look).is_some());

        let popup = build_notifications_ui(
            &snapshot,
            false,
            &theme,
            &look,
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
        );
        assert!(popup.scene.rects.is_empty());
        assert!(popup.exit_frame(anchor, false, 0.0, &look).is_none());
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
            .map(|text| text.y + line_height(text.size) + look.dp(6.0))
            .unwrap();
        let bar_rects: Vec<_> = ui
            .scene
            .rects
            .iter()
            .filter(|rect| (rect.y - bar_y).abs() < 0.01 && rect.h <= look.dp(4.0).max(2.0) + 0.2)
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
                && rect.h <= look.dp(4.0).max(2.0) + 0.2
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
}
