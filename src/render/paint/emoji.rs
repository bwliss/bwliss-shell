// SPDX-License-Identifier: MPL-2.0
//! Scene builder, spring tab transitions, and hit testing for the Emoji & GIF picker.

use super::*;
use crate::render::icon_vcenter;
use bwliss_shell::emoji::{
    EmojiDisplayItem, EmojiTab, EMOJI_GROUP_ICONS, KAOMOJI_GROUP_ICONS, SKIN_TONE_COLORS,
};
use bwliss_shell::gif::{GifCategory, GifEntry, GifLane, GifProvider};
use bwliss_shell::icons::IconAsset;

pub const EMOJI_PANEL_W: f32 = 540.0;
pub const EMOJI_PANEL_H: f32 = 620.0;
pub const EMOJI_COLS: usize = 10;
pub const KAOMOJI_COLS: usize = 2;
pub const EMOJI_CELL_H: f32 = 44.0;
pub const KAOMOJI_CELL_H: f32 = 40.0;
const EMOJI_PAD: f32 = 16.0;
const GIF_GAP: f32 = 8.0;
const BROWSE_CARD_H: f32 = 82.0;
const TAB_TRACK_H: f32 = 54.0;
const TAB_INSET: f32 = 4.0;
const TAB_GAP: f32 = 4.0;

fn white_pixel_asset() -> Arc<IconAsset> {
    static ASSET: std::sync::OnceLock<Arc<IconAsset>> = std::sync::OnceLock::new();
    Arc::clone(ASSET.get_or_init(|| {
        Arc::new(
            IconAsset::from_premultiplied_rgba(1, 1, vec![255, 255, 255, 255])
                .expect("1x1 white asset"),
        )
    }))
}

fn kaomoji_heart_asset() -> Arc<IconAsset> {
    // Pixel-perfect `<3` bitmap extracted from GNF.ttf (11x7 native grid, 2x baked rows -> 23x14).
    const ROWS: &[&str] = &[
        "...............######..",
        "...............######..",
        ".......####..##......##",
        ".......####..##......##",
        "...####..............##",
        "...####..............##",
        ".##..............####..",
        ".##..............####..",
        "...####..............##",
        "...####..............##",
        ".......####..##......##",
        ".......####..##......##",
        "...............######..",
        "...............######..",
    ];
    static ASSET: std::sync::OnceLock<Arc<IconAsset>> = std::sync::OnceLock::new();
    Arc::clone(ASSET.get_or_init(|| {
        const SCALE: usize = 3;
        let src_w = ROWS[0].len();
        let src_h = ROWS.len();
        let w = src_w * SCALE;
        let h = src_h * SCALE;
        let mut rgba = vec![0u8; w * h * 4];
        for (sy, row) in ROWS.iter().enumerate() {
            for (sx, ch) in row.bytes().enumerate() {
                if ch != b'#' {
                    continue;
                }
                for dy in 0..SCALE {
                    for dx in 0..SCALE {
                        let i = ((sy * SCALE + dy) * w + (sx * SCALE + dx)) * 4;
                        rgba[i] = 255;
                        rgba[i + 1] = 255;
                        rgba[i + 2] = 255;
                        rgba[i + 3] = 255;
                    }
                }
            }
        }
        Arc::new(IconAsset::from_premultiplied_rgba(w as u32, h as u32, rgba).expect("gnf <3 asset"))
    }))
}

fn overlay_round_rect(
    scene: &mut Scene,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    color: [f32; 4],
) {
    if color[3] <= 0.002 || w <= 0.0 || h <= 0.0 {
        return;
    }
    scene.image_rounded(x, y, w, h, radius, white_pixel_asset(), color[3]);
    scene.tint_last_image([color[0], color[1], color[2], 1.0], 1.0, false);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmojiHit {
    Outside,
    Panel,
    Tab(EmojiTab),
    Close,
    ClearSearch,
    Category(usize),
    Cell(usize),
    SkinTone(usize),
    FavToggle,
    GifLane(GifLane),
    GifBack,
    GifRetry,
    GifBrowseTile(usize),
    GifItem(usize),
    GifItemFav(usize),
    Scrollbar,
}

/// Spring-driven tab/rail indicator and page transition state matching
/// Configure System's `SettingsMotion` (`MotionRole::FastSpatial` /
/// `DefaultSpatial` / `FastEffects`).
#[derive(Clone, Debug)]
pub struct EmojiMotion {
    pub tab_x: Spring,
    pub tab_w: Spring,
    pub cat_x: Spring,
    pub page_slide: Spring,
    pub page_fade: Spring,
    pub gif_fav_t: std::collections::HashMap<String, Spring>,
    pub star_hover_t: std::collections::HashMap<String, Spring>,
    pub star_press_t: std::collections::HashMap<String, Spring>,
    pub scrollbar_hover_t: Spring,
    pub scrollbar_drag_t: Spring,
    pub gif_results_elapsed: f32,
    pub gif_results_sig: Option<(GifLane, usize, String)>,
    pub initialized: bool,
    pub last_tab: EmojiTab,
}

const GIF_REVEAL_STAGGER: f32 = 0.030;
const GIF_REVEAL_DURATION: f32 = 0.28;
const GIF_REVEAL_MAX_STAGGER_IDX: usize = 10;
const GIF_REVEAL_TOTAL: f32 =
    GIF_REVEAL_MAX_STAGGER_IDX as f32 * GIF_REVEAL_STAGGER + GIF_REVEAL_DURATION;

#[must_use]
pub fn gif_card_reveal(elapsed: f32, index: usize) -> f32 {
    if elapsed >= GIF_REVEAL_TOTAL {
        return 1.0;
    }
    let delay = index.min(GIF_REVEAL_MAX_STAGGER_IDX) as f32 * GIF_REVEAL_STAGGER;
    let u = ((elapsed - delay) / GIF_REVEAL_DURATION).clamp(0.0, 1.0);
    1.0 - (1.0 - u).powi(3)
}

impl Default for EmojiMotion {
    fn default() -> Self {
        Self::new()
    }
}

impl EmojiMotion {
    #[must_use]
    pub fn new() -> Self {
        Self {
            tab_x: spatial(0.0, MotionRole::FastSpatial),
            tab_w: spatial(48.0, MotionRole::FastSpatial),
            cat_x: spatial(0.0, MotionRole::FastSpatial),
            page_slide: spatial(0.0, MotionRole::DefaultSpatial),
            page_fade: effects(1.0, MotionRole::FastEffects),
            gif_fav_t: std::collections::HashMap::new(),
            star_hover_t: std::collections::HashMap::new(),
            star_press_t: std::collections::HashMap::new(),
            scrollbar_hover_t: effects(0.0, MotionRole::FastEffects),
            scrollbar_drag_t: spatial(0.0, MotionRole::FastSpatial),
            gif_results_elapsed: GIF_REVEAL_TOTAL,
            gif_results_sig: None,
            initialized: false,
            last_tab: EmojiTab::Emoji,
        }
    }

    pub fn sync_targets(
        &mut self,
        tab: EmojiTab,
        tab_rect: Rect,
        cat_cx: Option<f32>,
        tab_order_before: usize,
        tab_order_after: usize,
        reduced: bool,
    ) {
        if !self.initialized {
            self.tab_x = spatial(tab_rect.x, MotionRole::FastSpatial);
            self.tab_w = spatial(tab_rect.w, MotionRole::FastSpatial);
            if let Some(cx) = cat_cx {
                self.cat_x = spatial(cx, MotionRole::FastSpatial);
            }
            self.page_slide = spatial(0.0, MotionRole::DefaultSpatial);
            self.page_fade = effects(1.0, MotionRole::FastEffects);
            self.last_tab = tab;
            self.initialized = true;
            return;
        }
        self.tab_x.retarget(tab_rect.x);
        self.tab_w.retarget(tab_rect.w);
        if let Some(cx) = cat_cx {
            self.cat_x.retarget(cx);
        }
        if tab != self.last_tab {
            let dir = if tab_order_after >= tab_order_before {
                1.0
            } else {
                -1.0
            };
            self.last_tab = tab;
            if reduced {
                self.page_slide = spatial(0.0, MotionRole::DefaultSpatial);
                self.page_fade = effects(1.0, MotionRole::FastEffects);
            } else {
                self.page_slide = spatial(dir * 28.0, MotionRole::DefaultSpatial);
                self.page_slide.retarget(0.0);
                self.page_fade = effects(0.0, MotionRole::FastEffects);
                self.page_fade.retarget(1.0);
            }
        }
        if reduced {
            self.tab_x.snap();
            self.tab_w.snap();
            self.cat_x.snap();
            self.page_slide.snap();
            self.page_fade.snap();
        }
    }

    pub fn trigger_lane_slide(&mut self, forward: bool, reduced: bool) {
        if reduced {
            self.page_slide = spatial(0.0, MotionRole::DefaultSpatial);
            self.page_fade = effects(1.0, MotionRole::FastEffects);
            return;
        }
        let dir = if forward { 1.0 } else { -1.0 };
        self.page_slide = spatial(dir * 28.0, MotionRole::DefaultSpatial);
        self.page_slide.retarget(0.0);
        self.page_fade = effects(0.0, MotionRole::FastEffects);
        self.page_fade.retarget(1.0);
    }

    pub fn set_gif_fav_target(&mut self, key: &str, fav: bool, reduced: bool) {
        let target = if fav { 1.0 } else { 0.0 };
        let spring = self
            .gif_fav_t
            .entry(key.to_owned())
            .or_insert_with(|| effects(if fav { 0.0 } else { 1.0 }, MotionRole::FastEffects));
        spring.retarget(target);
        if reduced {
            spring.snap();
        }
    }

    pub fn trigger_gif_results_reveal(&mut self, reduced: bool) {
        self.gif_results_elapsed = if reduced { GIF_REVEAL_TOTAL } else { 0.0 };
    }

    pub fn sync_gif_results_sig(
        &mut self,
        lane: GifLane,
        count: usize,
        first_key: &str,
        reduced: bool,
    ) {
        if lane == GifLane::Browse || count == 0 {
            self.gif_results_sig = None;
            self.gif_results_elapsed = GIF_REVEAL_TOTAL;
            return;
        }
        let next = (lane, count, first_key.to_owned());
        if self.gif_results_sig.as_ref() != Some(&next) {
            self.gif_results_sig = Some(next);
            self.trigger_gif_results_reveal(reduced);
        }
    }

    pub fn fav_progress(&self, key: &str, is_fav: bool) -> f32 {
        self.gif_fav_t
            .get(key)
            .map(|s| s.value.clamp(0.0, 1.0))
            .unwrap_or(if is_fav { 1.0 } else { 0.0 })
    }

    pub fn sync_star_interaction(
        &mut self,
        hover_key: Option<&str>,
        press_key: Option<&str>,
        reduced: bool,
    ) {
        for (k, spring) in &mut self.star_hover_t {
            let target = if hover_key == Some(k.as_str()) {
                1.0
            } else {
                0.0
            };
            spring.retarget(target);
            if reduced {
                spring.snap();
            }
        }
        if let Some(k) = hover_key {
            let spring = self
                .star_hover_t
                .entry(k.to_owned())
                .or_insert_with(|| effects(0.0, MotionRole::FastEffects));
            spring.retarget(1.0);
            if reduced {
                spring.snap();
            }
        }
        for (k, spring) in &mut self.star_press_t {
            let target = if press_key == Some(k.as_str()) {
                1.0
            } else {
                0.0
            };
            spring.retarget(target);
            if reduced {
                spring.snap();
            }
        }
        if let Some(k) = press_key {
            let spring = self
                .star_press_t
                .entry(k.to_owned())
                .or_insert_with(|| spatial(0.0, MotionRole::FastSpatial));
            spring.retarget(1.0);
            if reduced {
                spring.snap();
            }
        }
    }

    pub fn star_hover_progress(&self, key: &str) -> f32 {
        self.star_hover_t
            .get(key)
            .map(|s| s.value.clamp(0.0, 1.0))
            .unwrap_or(0.0)
    }

    pub fn star_press_progress(&self, key: &str) -> f32 {
        self.star_press_t
            .get(key)
            .map(|s| s.value.clamp(-0.25, 1.25))
            .unwrap_or(0.0)
    }

    pub fn sync_scrollbar_interaction(&mut self, hovered: bool, dragging: bool, reduced: bool) {
        self.scrollbar_hover_t
            .retarget(if hovered || dragging { 1.0 } else { 0.0 });
        self.scrollbar_drag_t
            .retarget(if dragging { 1.0 } else { 0.0 });
        if reduced {
            self.scrollbar_hover_t.snap();
            self.scrollbar_drag_t.snap();
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let before = (
            self.tab_x.value,
            self.tab_w.value,
            self.cat_x.value,
            self.page_slide.value,
            self.page_fade.value,
            self.scrollbar_hover_t.value,
            self.scrollbar_drag_t.value,
            self.gif_results_elapsed,
        );
        self.tab_x.step(dt);
        self.tab_w.step(dt);
        self.cat_x.step(dt);
        self.page_slide.step(dt);
        self.page_fade.step(dt);
        self.scrollbar_hover_t.step(dt);
        self.scrollbar_drag_t.step(dt);
        if self.gif_results_elapsed < GIF_REVEAL_TOTAL {
            self.gif_results_elapsed = (self.gif_results_elapsed + dt).min(GIF_REVEAL_TOTAL);
        }
        let mut extra_moving = false;
        for spring in self.gif_fav_t.values_mut() {
            let prev = spring.value;
            spring.step(dt);
            if !spring.is_settled() || (spring.value - prev).abs() > f32::EPSILON {
                extra_moving = true;
            }
        }
        for spring in self.star_hover_t.values_mut() {
            let prev = spring.value;
            spring.step(dt);
            if !spring.is_settled() || (spring.value - prev).abs() > f32::EPSILON {
                extra_moving = true;
            }
        }
        self.star_hover_t
            .retain(|_, s| !s.is_settled() || s.value.abs() > 0.002);
        for spring in self.star_press_t.values_mut() {
            let prev = spring.value;
            spring.step(dt);
            if !spring.is_settled() || (spring.value - prev).abs() > f32::EPSILON {
                extra_moving = true;
            }
        }
        self.star_press_t
            .retain(|_, s| !s.is_settled() || s.value.abs() > 0.002);
        let after = (
            self.tab_x.value,
            self.tab_w.value,
            self.cat_x.value,
            self.page_slide.value,
            self.page_fade.value,
            self.scrollbar_hover_t.value,
            self.scrollbar_drag_t.value,
            self.gif_results_elapsed,
        );
        let moving = extra_moving
            || self.gif_results_elapsed < GIF_REVEAL_TOTAL
            || !self.tab_x.is_settled()
            || !self.tab_w.is_settled()
            || !self.cat_x.is_settled()
            || !self.page_slide.is_settled()
            || !self.page_fade.is_settled()
            || !self.scrollbar_hover_t.is_settled()
            || !self.scrollbar_drag_t.is_settled();
        moving || before != after
    }

    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.gif_results_elapsed < GIF_REVEAL_TOTAL
            || self.gif_fav_t.values().any(|s| !s.is_settled())
            || self.star_hover_t.values().any(|s| !s.is_settled())
            || self.star_press_t.values().any(|s| !s.is_settled())
            || !self.tab_x.is_settled()
            || !self.tab_w.is_settled()
            || !self.cat_x.is_settled()
            || !self.page_slide.is_settled()
            || !self.page_fade.is_settled()
            || !self.scrollbar_hover_t.is_settled()
            || !self.scrollbar_drag_t.is_settled()
    }
}

#[derive(Clone, Debug)]
pub struct GifBrowseTile {
    pub lane: GifLane,
    pub label: String,
    pub search_term: Option<String>,
    pub count: Option<usize>,
    pub preview: Option<Arc<IconAsset>>,
}

#[derive(Clone, Debug)]
pub struct GifTabModel {
    pub provider: GifProvider,
    pub lane: GifLane,
    pub loading: bool,
    pub error: Option<String>,
    pub entries: Vec<GifEntry>,
    pub previews: Vec<Option<Arc<IconAsset>>>,
    pub fav_flags: Vec<bool>,
    pub fav_progress: Vec<f32>,
    pub fav_hover: Vec<f32>,
    pub fav_press: Vec<f32>,
    pub browse_tiles: Vec<GifBrowseTile>,
    pub categories: Vec<GifCategory>,
    pub selected: usize,
    pub selected_active: bool,
    pub scroll_offset: f32,
    pub gif_dir_label: String,
    pub shimmer_phase: f32,
    pub results_elapsed: f32,
}

#[derive(Clone, Debug)]
pub struct EmojiPickerModel {
    pub width: f32,
    pub height: f32,
    pub tab: EmojiTab,
    pub has_kaomoji: bool,
    pub category: usize,
    pub category_count: usize,
    pub searching: bool,
    pub caption: String,
    pub query: String,
    pub query_cursor: usize,
    pub query_anchor: usize,
    pub caret_visible: bool,
    pub items: Vec<EmojiDisplayItem>,
    pub fav_flags: Vec<bool>,
    pub selected: usize,
    pub hover: Option<EmojiHit>,
    pub scroll_offset: f32,
    pub current: Option<EmojiDisplayItem>,
    pub current_is_fav: bool,
    pub current_has_tones: bool,
    pub footer_fav_hover: f32,
    pub footer_fav_press: f32,
    pub skin_tone: usize,
    pub last_copied_glyph: Option<String>,
    pub last_copied_label: &'static str,
    pub gif: Option<GifTabModel>,
    pub motion: Option<EmojiMotionSnapshot>,
    pub open_progress: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct EmojiMotionSnapshot {
    pub tab_x: f32,
    pub tab_w: f32,
    pub cat_x: f32,
    pub page_slide: f32,
    pub page_fade: f32,
    pub scrollbar_hover: f32,
    pub scrollbar_drag: f32,
}

impl From<&EmojiMotion> for EmojiMotionSnapshot {
    fn from(m: &EmojiMotion) -> Self {
        Self {
            tab_x: m.tab_x.value,
            tab_w: m.tab_w.value,
            cat_x: m.cat_x.value,
            page_slide: m.page_slide.value,
            page_fade: m.page_fade.value.clamp(0.0, 1.0),
            scrollbar_hover: m.scrollbar_hover_t.value.clamp(0.0, 1.0),
            scrollbar_drag: m.scrollbar_drag_t.value.clamp(0.0, 1.0),
        }
    }
}

#[derive(Clone, Debug)]
pub struct GifCardPlacement {
    pub index: usize,
    pub rect: Rect,
    pub fav_rect: Rect,
}

#[derive(Clone, Debug)]
pub struct EmojiPickerLayout {
    pub panel: Rect,
    pub tab_track: Rect,
    pub close_btn: Rect,
    pub tabs: Vec<(EmojiTab, Rect)>,
    pub search_bar: Rect,
    pub search_text_x: f32,
    pub search_text_max_w: f32,
    pub clear_btn: Option<Rect>,
    pub rail_items: Vec<Rect>,
    pub caption_y: f32,
    pub grid: Rect,
    pub cols: usize,
    pub cell_w: f32,
    pub cell_h: f32,
    pub footer: Option<Rect>,
    pub tone_dots: Vec<Rect>,
    pub fav_btn: Rect,
    pub max_scroll: f32,
    pub content_height: f32,
    pub gif_chips: Vec<(GifLane, Rect)>,
    pub gif_back: Option<Rect>,
    pub gif_retry: Option<Rect>,
    pub gif_browse_rects: Vec<Rect>,
    pub gif_cards: Vec<GifCardPlacement>,
}

impl EmojiPickerLayout {
    #[must_use]
    pub fn tab_rect(&self, tab: EmojiTab) -> Rect {
        self.tabs
            .iter()
            .find(|(t, _)| *t == tab)
            .map(|(_, r)| *r)
            .unwrap_or(self.panel)
    }

    #[must_use]
    pub fn cell_rect(&self, index: usize, scroll_offset: f32) -> Rect {
        let col = index % self.cols.max(1);
        let row = index / self.cols.max(1);
        Rect {
            x: self.grid.x + col as f32 * self.cell_w,
            y: self.grid.y + row as f32 * self.cell_h - scroll_offset,
            w: self.cell_w,
            h: self.cell_h,
        }
    }

    #[must_use]
    pub fn scroll_for_index(&self, index: usize, current_scroll: f32) -> f32 {
        let row = index / self.cols.max(1);
        let top = row as f32 * self.cell_h;
        let bottom = top + self.cell_h;
        let mut scroll = current_scroll.clamp(0.0, self.max_scroll);
        if top < scroll {
            scroll = top;
        } else if bottom > scroll + self.grid.h {
            scroll = (bottom - self.grid.h).max(0.0);
        }
        scroll.clamp(0.0, self.max_scroll)
    }
}

fn gif_card_height(entry: &GifEntry, preview: Option<&Arc<IconAsset>>, col_w: f32) -> f32 {
    let ratio = match preview.as_deref() {
        Some(asset) if asset.width > 0 && asset.height > 0 => {
            asset.height as f32 / asset.width as f32
        }
        _ if entry.width > 0 && entry.height > 0 => entry.height as f32 / entry.width as f32,
        _ => 0.72,
    };
    (col_w * ratio).round().max(48.0)
}

#[must_use]
pub fn emoji_picker_layout(model: &EmojiPickerModel) -> EmojiPickerLayout {
    let margin = if model.height < 700.0 { 40.0 } else { 16.0 };
    let pw = EMOJI_PANEL_W.min((model.width - 32.0).max(360.0));
    let ph = EMOJI_PANEL_H.min((model.height - margin * 2.0).max(380.0));
    let panel = Rect {
        x: ((model.width - pw) * 0.5).round(),
        y: ((model.height - ph) * 0.5).round(),
        w: pw,
        h: ph,
    };

    let inner_x = panel.x + EMOJI_PAD;
    let inner_w = pw - EMOJI_PAD * 2.0;

    // Dock sits at the bottom of the panel.
    let tab_track = Rect {
        x: inner_x,
        y: panel.bottom() - EMOJI_PAD - TAB_TRACK_H,
        w: inner_w,
        h: TAB_TRACK_H,
    };
    let visible_tabs = EmojiTab::visible_tabs(model.has_kaomoji);
    let tab_count = visible_tabs.len().max(1);
    let total_gap = TAB_GAP * (tab_count.saturating_sub(1)) as f32;
    let tab_w = ((tab_track.w - TAB_INSET * 2.0 - total_gap) / tab_count as f32).max(40.0);
    let tab_h = tab_track.h - TAB_INSET * 2.0;
    let mut tabs = Vec::with_capacity(tab_count);
    for (i, tab) in visible_tabs.into_iter().enumerate() {
        tabs.push((
            tab,
            Rect {
                x: tab_track.x + TAB_INSET + i as f32 * (tab_w + TAB_GAP),
                y: tab_track.y + TAB_INSET,
                w: tab_w,
                h: tab_h,
            },
        ));
    }

    // Search bar + close button sit at the top.
    let search_h = 38.0;
    let search_y = panel.y + EMOJI_PAD;
    let close_size = search_h;
    let close_btn = Rect {
        x: inner_x + inner_w - close_size,
        y: search_y,
        w: close_size,
        h: close_size,
    };
    let search_bar = Rect {
        x: inner_x,
        y: search_y,
        w: (inner_w - close_size - 8.0).max(120.0),
        h: search_h,
    };
    let search_text_x = search_bar.x + 40.0;
    let clear_btn = if !model.query.is_empty() {
        Some(Rect {
            x: search_bar.right() - 32.0,
            y: search_bar.y + 6.0,
            w: 26.0,
            h: 26.0,
        })
    } else {
        None
    };
    let clear_reserve = if clear_btn.is_some() { 38.0 } else { 14.0 };
    let search_text_max_w = (search_bar.right() - clear_reserve - search_text_x).max(40.0);

    let rail_y = search_bar.bottom() + 10.0;
    let rail_h = 32.0;
    let mut rail_items = Vec::new();
    if !model.tab.is_gif() {
        let cat_count = model.category_count.max(1);
        let rail_step = (inner_w / cat_count as f32).min(46.0);
        for i in 0..cat_count {
            rail_items.push(Rect {
                x: inner_x + i as f32 * rail_step,
                y: rail_y,
                w: rail_step,
                h: rail_h,
            });
        }
    }

    let caption_y = rail_y + rail_h + 10.0;

    // Show the preview footer only for Emoji/Kaomoji or when a GIF card is active.
    let show_footer = match &model.gif {
        Some(gif) => gif.lane != GifLane::Browse && !gif.entries.is_empty(),
        None => true,
    };
    let footer_h = 52.0;
    let footer = show_footer.then_some(Rect {
        x: inner_x,
        y: tab_track.y - 10.0 - footer_h,
        w: inner_w,
        h: footer_h,
    });
    let grid_bottom = match footer {
        Some(f) => f.y - 10.0,
        None => tab_track.y - 12.0,
    };

    let mut gif_chips = Vec::new();
    let mut gif_back = None;
    let mut gif_retry = None;
    let mut gif_browse_rects = Vec::new();
    let mut gif_cards = Vec::new();

    let (grid, cols, cell_w, cell_h, content_height, max_scroll) = if let Some(gif) = &model.gif {
        let mut cx = inner_x;
        if gif.lane != GifLane::Browse {
            let back_r = Rect {
                x: cx,
                y: rail_y + 2.0,
                w: 28.0,
                h: 28.0,
            };
            gif_back = Some(back_r);
            cx = back_r.right() + 6.0;
        }
        for lane in [
            GifLane::Browse,
            GifLane::Trending,
            GifLane::Favourites,
            GifLane::Recents,
            GifLane::Local,
        ] {
            let cw = full_text_width(lane.label(), 11.5, 0.0).ceil() + 16.0;
            if cx + cw > inner_x + inner_w {
                break;
            }
            gif_chips.push((
                lane,
                Rect {
                    x: cx,
                    y: rail_y + 3.0,
                    w: cw,
                    h: 26.0,
                },
            ));
            cx += cw + 5.0;
        }

        let top = rail_y + rail_h + 10.0;
        let base_grid = Rect {
            x: inner_x,
            y: top,
            w: inner_w.max(120.0),
            h: (grid_bottom - top).max(80.0),
        };

        let compute_gif_layout = |grid: Rect| {
            let col_w = ((grid.w - GIF_GAP) * 0.5).floor().max(60.0);
            let mut browse = Vec::new();
            let mut cards = Vec::new();
            let mut retry = None;
            let mut total_h = 0.0f32;
            if gif.lane == GifLane::Browse {
                for (i, _) in gif.browse_tiles.iter().enumerate() {
                    let col = i % 2;
                    let row = i / 2;
                    let r = Rect {
                        x: grid.x + col as f32 * (col_w + GIF_GAP),
                        y: grid.y + row as f32 * (BROWSE_CARD_H + GIF_GAP),
                        w: col_w,
                        h: BROWSE_CARD_H,
                    };
                    total_h = total_h.max(r.bottom() - grid.y);
                    browse.push(r);
                }
            } else if gif.error.is_some() && gif.entries.is_empty() {
                let rw = 104.0;
                let rh = 34.0;
                retry = Some(Rect {
                    x: grid.cx() - rw * 0.5,
                    y: grid.cy() + 26.0,
                    w: rw,
                    h: rh,
                });
            } else {
                let mut row_y = 0.0f32;
                for (row_idx, pair) in gif.entries.chunks(2).enumerate() {
                    let mut row_h = 0.0f32;
                    for (col, entry) in pair.iter().enumerate() {
                        let idx = row_idx * 2 + col;
                        let preview = gif.previews.get(idx).and_then(|p| p.as_ref());
                        let h = gif_card_height(entry, preview, col_w);
                        row_h = row_h.max(h);
                        let rect = Rect {
                            x: grid.x + col as f32 * (col_w + GIF_GAP),
                            y: grid.y + row_y,
                            w: col_w,
                            h,
                        };
                        let fav_rect = Rect {
                            x: rect.right() - 30.0,
                            y: rect.y + 6.0,
                            w: 24.0,
                            h: 24.0,
                        };
                        cards.push(GifCardPlacement {
                            index: idx,
                            rect,
                            fav_rect,
                        });
                    }
                    row_y += row_h + GIF_GAP;
                }
                total_h = row_y.saturating_sub_f32(GIF_GAP);
            }
            let max_scroll = (total_h - grid.h).max(0.0);
            (col_w, browse, cards, retry, total_h, max_scroll)
        };

        let (mut col_w, mut browse, mut cards, mut retry, mut total_h, mut max_scroll) =
            compute_gif_layout(base_grid);
        let mut grid = base_grid;
        if max_scroll > 0.5 {
            grid.w = (grid.w - 10.0).max(120.0);
            (col_w, browse, cards, retry, total_h, max_scroll) = compute_gif_layout(grid);
        }
        gif_browse_rects = browse;
        gif_cards = cards;
        gif_retry = retry;
        (grid, 2, col_w, BROWSE_CARD_H, total_h, max_scroll)
    } else {
        let grid_top = caption_y + 22.0;
        let (cols, cell_h) = match model.tab {
            EmojiTab::Kaomoji => (KAOMOJI_COLS, KAOMOJI_CELL_H),
            _ => (EMOJI_COLS, EMOJI_CELL_H),
        };
        let raw_grid_h = (grid_bottom - grid_top).max(cell_h);
        let grid_h = (raw_grid_h / cell_h).floor().max(1.0) * cell_h;
        let rows = (model.items.len() + cols - 1) / cols;
        let content_height = rows as f32 * cell_h;
        let max_scroll = (content_height - grid_h).max(0.0);
        let grid_w = if max_scroll > 0.5 {
            (inner_w - 10.0).max(80.0)
        } else {
            inner_w.max(80.0)
        };
        let grid = Rect {
            x: inner_x,
            y: grid_top,
            w: grid_w,
            h: grid_h,
        };
        let cell_w = (grid.w / cols as f32).max(24.0);
        (grid, cols, cell_w, cell_h, content_height, max_scroll)
    };

    let fav_anchor = footer.unwrap_or(tab_track);
    let fav_btn = Rect {
        x: fav_anchor.right() - 32.0,
        y: fav_anchor.cy() - 16.0,
        w: 32.0,
        h: 32.0,
    };

    let mut tone_dots = Vec::new();
    if model.tab == EmojiTab::Emoji && model.current_has_tones {
        if let Some(f) = footer {
            let dot_slot = 18.0;
            let total_w = SKIN_TONE_COLORS.len() as f32 * dot_slot;
            let start_x = fav_btn.x - 10.0 - total_w;
            for i in 0..SKIN_TONE_COLORS.len() {
                tone_dots.push(Rect {
                    x: start_x + i as f32 * dot_slot,
                    y: f.cy() - 10.0,
                    w: dot_slot,
                    h: 20.0,
                });
            }
        }
    }

    EmojiPickerLayout {
        panel,
        tab_track,
        close_btn,
        tabs,
        search_bar,
        search_text_x,
        search_text_max_w,
        clear_btn,
        rail_items,
        caption_y,
        grid,
        cols,
        cell_w,
        cell_h,
        footer,
        tone_dots,
        fav_btn,
        max_scroll,
        content_height,
        gif_chips,
        gif_back,
        gif_retry,
        gif_browse_rects,
        gif_cards,
    }
}

pub fn scrollbar_track(layout: &EmojiPickerLayout) -> Option<Rect> {
    if layout.max_scroll <= 0.5 {
        return None;
    }
    Some(Rect {
        x: layout.grid.right() + 0.5,
        y: layout.grid.y,
        w: 13.0,
        h: layout.grid.h,
    })
}

pub fn scrollbar_thumb(layout: &EmojiPickerLayout, scroll: f32) -> Option<Rect> {
    let track = scrollbar_track(layout)?;
    let ratio = (layout.grid.h / layout.content_height.max(1.0)).clamp(0.08, 1.0);
    let thumb_h = (track.h * ratio).max(24.0);
    let progress = (scroll / layout.max_scroll).clamp(0.0, 1.0);
    let thumb_y = track.y + (track.h - thumb_h) * progress;
    Some(Rect {
        x: track.x,
        y: thumb_y,
        w: track.w,
        h: thumb_h,
    })
}

trait SaturatingSubF32 {
    fn saturating_sub_f32(self, rhs: f32) -> f32;
}
impl SaturatingSubF32 for f32 {
    fn saturating_sub_f32(self, rhs: f32) -> f32 {
        (self - rhs).max(0.0)
    }
}

#[must_use]
pub fn emoji_picker_hit(model: &EmojiPickerModel, x: f32, y: f32) -> EmojiHit {
    let layout = emoji_picker_layout(model);
    if !layout.panel.contains(x, y) {
        return EmojiHit::Outside;
    }
    if layout.close_btn.contains(x, y) {
        return EmojiHit::Close;
    }
    for &(tab, rect) in &layout.tabs {
        if rect.contains(x, y) {
            return EmojiHit::Tab(tab);
        }
    }
    if let Some(clear) = layout.clear_btn {
        if clear.contains(x, y) {
            return EmojiHit::ClearSearch;
        }
    }
    if let Some(track) = scrollbar_track(&layout) {
        if track.contains(x, y) {
            return EmojiHit::Scrollbar;
        }
    }
    if let Some(gif) = &model.gif {
        if let Some(back) = layout.gif_back {
            if back.contains(x, y) {
                return EmojiHit::GifBack;
            }
        }
        for &(lane, rect) in &layout.gif_chips {
            if rect.contains(x, y) {
                return EmojiHit::GifLane(lane);
            }
        }
        if let Some(retry) = layout.gif_retry {
            if retry.contains(x, y) {
                return EmojiHit::GifRetry;
            }
        }
        if layout.grid.contains(x, y) {
            let scroll = gif.scroll_offset.clamp(0.0, layout.max_scroll);
            let sy = y + scroll;
            if gif.lane == GifLane::Browse {
                for (idx, rect) in layout.gif_browse_rects.iter().enumerate() {
                    if rect.contains(x, sy) {
                        return EmojiHit::GifBrowseTile(idx);
                    }
                }
            } else {
                for card in &layout.gif_cards {
                    if card.fav_rect.contains(x, sy) {
                        return EmojiHit::GifItemFav(card.index);
                    }
                    if card.rect.contains(x, sy) {
                        return EmojiHit::GifItem(card.index);
                    }
                }
            }
        }
        if layout.footer.is_some()
            && layout.fav_btn.contains(x, y)
            && gif.lane != GifLane::Browse
            && !gif.entries.is_empty()
        {
            return EmojiHit::FavToggle;
        }
        return EmojiHit::Panel;
    }

    for (idx, rect) in layout.rail_items.iter().enumerate() {
        if rect.contains(x, y) {
            return EmojiHit::Category(idx);
        }
    }
    if layout.footer.is_some() && layout.fav_btn.contains(x, y) && model.current.is_some() {
        return EmojiHit::FavToggle;
    }
    for (idx, rect) in layout.tone_dots.iter().enumerate() {
        if rect.contains(x, y) {
            return EmojiHit::SkinTone(idx);
        }
    }
    if layout.grid.contains(x, y) {
        let scroll = model.scroll_offset.clamp(0.0, layout.max_scroll);
        let col = ((x - layout.grid.x) / layout.cell_w).floor() as isize;
        let row = ((y - layout.grid.y + scroll) / layout.cell_h).floor() as isize;
        if col >= 0 && col < layout.cols as isize && row >= 0 {
            let idx = row as usize * layout.cols + col as usize;
            if idx < model.items.len() {
                return EmojiHit::Cell(idx);
            }
        }
    }
    EmojiHit::Panel
}

#[must_use]
pub fn emoji_picker_scene(
    model: &EmojiPickerModel,
    theme: &ThemePalette,
    look: &LookConfig,
) -> Scene {
    let mut scene = Scene::default();
    let palette = Palette::from_theme_with_glass(theme, look.glass_alpha);
    let layout = emoji_picker_layout(model);
    let panel = layout.panel;
    let radius = SHAPE_XL.min(panel.h * 0.12);
    let frame = glint::modal::ModalFrame::new(model.open_progress);

    // Subtle modal scrim keeps focus on the floating picker over bright desktops.
    scene.rect(
        0.0,
        0.0,
        model.width,
        model.height,
        with_alpha([0.0, 0.0, 0.0, 1.0], 0.24 * frame.scrim),
    );

    let mut content = Scene::default();
    let s = &mut content;

    s.soft_shadow_round_rect(
        panel.x,
        panel.y + 10.0,
        panel.w,
        panel.h,
        radius,
        24.0,
        with_alpha([0.0, 0.0, 0.0, 1.0], 0.34),
    );
    let panel_fill = [
        palette.container[0],
        palette.container[1],
        palette.container[2],
        0.97,
    ];
    s.outlined_round_rect(
        panel.x,
        panel.y,
        panel.w,
        panel.h,
        radius,
        1.0,
        panel_fill,
        with_alpha(palette.outline_variant, 0.5),
    );

    // Full-width segmented tab bar: icon stacked above label.
    let track = layout.tab_track;
    s.round_rect(
        track.x,
        track.y,
        track.w,
        track.h,
        SHAPE_L,
        palette.container_high,
    );
    let active_tab_rect = layout.tab_rect(model.tab);
    let (ind_x, ind_w, slide_dx, content_alpha) = match model.motion {
        Some(m) => (m.tab_x, m.tab_w.max(40.0), m.page_slide, m.page_fade),
        None => (active_tab_rect.x, active_tab_rect.w, 0.0, 1.0),
    };
    s.round_rect(
        ind_x,
        active_tab_rect.y,
        ind_w,
        active_tab_rect.h,
        SHAPE_M,
        with_alpha(palette.primary, 0.18),
    );

    for &(tab, rect) in &layout.tabs {
        let selected = model.tab == tab;
        let hovered = model.hover == Some(EmojiHit::Tab(tab));
        if hovered && !selected {
            s.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                SHAPE_M,
                with_alpha(palette.on_surface, 0.06),
            );
        }
        let color = if selected {
            palette.primary
        } else if hovered {
            palette.on_surface
        } else {
            with_alpha(palette.on_surface_variant, 0.78)
        };
        if tab == EmojiTab::Kaomoji {
            let icon_h = 14.0_f32;
            let icon_w = (icon_h * 23.0 / 14.0).round();
            let ix = rect.cx() - icon_w * 0.5;
            let iy = rect.y + 15.0 - icon_h * 0.5;
            s.image_rounded(ix, iy, icon_w, icon_h, 0.0, kaomoji_heart_asset(), color[3]);
            s.tint_last_image([color[0], color[1], color[2], 1.0], 1.0, false);
        } else {
            s.text_anchored(
                rect.cx(),
                icon_vcenter(rect.y + 15.0, 20.0),
                tab.icon(),
                20.0,
                if selected { 600 } else { 400 },
                color,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            s.icon_fill(if selected { 1.0 } else { 0.0 });
        }
        s.text_anchored(
            rect.cx(),
            text_vcenter(rect.bottom() - 11.0, 11.5),
            tab.label(),
            11.5,
            if selected { 700 } else { 600 },
            color,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    // Search bar pill + close button aligned on the same row.
    let sb = layout.search_bar;
    s.outlined_round_rect(
        sb.x,
        sb.y,
        sb.w,
        sb.h,
        sb.h * 0.5,
        1.0,
        palette.container_high,
        with_alpha(palette.outline_variant, 0.35),
    );
    s.text_anchored(
        sb.x + 21.0,
        icon_vcenter(sb.cy(), 18.0),
        "search",
        18.0,
        500,
        palette.on_surface_variant,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let placeholder = match model.tab {
        EmojiTab::Emoji => "Search emoji or :shortcode:…",
        EmojiTab::Kaomoji => "Search text faces…",
        EmojiTab::Gifs => "Search GIFs…",
    };
    paint_inline_text_edit(
        s,
        &model.query,
        model.query_cursor,
        model.query_anchor,
        layout.search_text_x,
        sb.cy(),
        13.5,
        500,
        layout.search_text_max_w,
        placeholder,
        palette.on_surface,
        with_alpha(palette.on_surface_variant, 0.72),
        with_alpha(palette.primary, 0.28),
        palette.primary,
        model.caret_visible,
    );
    if let Some(clear) = layout.clear_btn {
        let hovered = model.hover == Some(EmojiHit::ClearSearch);
        if hovered {
            s.round_rect(
                clear.x,
                clear.y,
                clear.w,
                clear.h,
                clear.h * 0.5,
                with_alpha(palette.on_surface, 0.1),
            );
        }
        s.text_anchored(
            clear.cx(),
            icon_vcenter(clear.cy(), 16.0),
            "close",
            16.0,
            500,
            palette.on_surface_variant,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }

    let close_hover = model.hover == Some(EmojiHit::Close);
    s.round_rect(
        layout.close_btn.x,
        layout.close_btn.y,
        layout.close_btn.w,
        layout.close_btn.h,
        layout.close_btn.h * 0.5,
        if close_hover {
            with_alpha(palette.on_surface, 0.12)
        } else {
            palette.container_high
        },
    );
    s.text_anchored(
        layout.close_btn.cx(),
        icon_vcenter(layout.close_btn.cy(), 18.0),
        "close",
        18.0,
        500,
        if close_hover {
            palette.on_surface
        } else {
            palette.on_surface_variant
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );

    // Build page body into a sub-scene so tab/lane switches glide/crossfade.
    let mut body = Scene::default();
    if let Some(gif) = &model.gif {
        paint_gif_tab(&mut body, model, gif, &layout, &palette);
    } else {
        paint_emoji_or_kaomoji_tab(&mut body, model, &layout, &palette);
    }

    let body_bottom = match layout.footer {
        Some(f) => f.y - 6.0,
        None => layout.tab_track.y - 8.0,
    };
    let body_clip = Rect {
        x: panel.x + 2.0,
        y: sb.bottom() + 2.0,
        w: panel.w - 4.0,
        h: body_bottom - (sb.bottom() + 2.0),
    };
    let body = body.with_clip(body_clip);
    s.append_transformed(&body, (slide_dx, 0.0), content_alpha);

    if let Some(footer_rect) = layout.footer {
        s.round_rect(
            panel.x + EMOJI_PAD,
            footer_rect.y - 5.0,
            panel.w - EMOJI_PAD * 2.0,
            1.0,
            0.5,
            with_alpha(palette.outline_variant, 0.35),
        );
        if let Some(gif) = &model.gif {
            paint_gif_footer(s, model, gif, &layout, footer_rect, &palette);
        } else {
            paint_emoji_footer(s, model, &layout, footer_rect, &palette);
        }
    }

    if model.last_copied_glyph.is_some() {
        let label = model.last_copied_label;
        let pill_w = full_text_width(label, 11.0, 0.0).ceil() + 20.0;
        let pill_h = 22.0;
        let pill_x = if layout.footer.is_some() {
            layout.fav_btn.x - 10.0 - pill_w
        } else {
            panel.right() - EMOJI_PAD - pill_w
        };
        let pill_y = match layout.footer {
            Some(f) => f.cy() - pill_h * 0.5,
            None => layout.tab_track.y - pill_h - 10.0,
        };
        s.round_rect(
            pill_x,
            pill_y,
            pill_w,
            pill_h,
            pill_h * 0.5,
            palette.primary,
        );
        s.text_anchored(
            pill_x + pill_w * 0.5,
            text_vcenter(pill_y + pill_h * 0.5, 11.0),
            label,
            11.0,
            700,
            palette.on_primary,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    frame.paint(&mut scene, &content, panel);
    scene
}

fn paint_emoji_or_kaomoji_tab(
    scene: &mut Scene,
    model: &EmojiPickerModel,
    layout: &EmojiPickerLayout,
    palette: &Palette,
) {
    // Sliding category indicator.
    if !model.searching {
        let active_cx = layout
            .rail_items
            .get(model.category)
            .map(|r| r.cx())
            .unwrap_or(0.0);
        let cx = model.motion.map(|m| m.cat_x).unwrap_or(active_cx);
        if let Some(first) = layout.rail_items.first() {
            scene.round_rect(
                cx - 8.0,
                first.bottom() - 2.5,
                16.0,
                2.5,
                1.25,
                palette.primary,
            );
        }
    }

    for (idx, rect) in layout.rail_items.iter().enumerate() {
        let selected = !model.searching && model.category == idx;
        let hovered = model.hover == Some(EmojiHit::Category(idx));
        let opacity = if selected {
            1.0
        } else if hovered {
            0.85
        } else {
            0.48
        };
        let color = with_alpha(
            if selected {
                palette.primary
            } else {
                palette.on_surface
            },
            opacity,
        );
        let icon_name = if idx == 0 {
            Some("schedule")
        } else if idx == 1 {
            Some("star")
        } else if model.tab == EmojiTab::Emoji {
            Some(
                EMOJI_GROUP_ICONS
                    .get(idx - 2)
                    .copied()
                    .unwrap_or("category"),
            )
        } else {
            None
        };
        if let Some(icon_name) = icon_name {
            glint::navigation::paint_tab_glyph_label(
                scene,
                Some(rect.cx()),
                rect.cx(),
                rect.cy() - 2.0,
                Some(icon_name),
                "",
                19.0,
                if selected { 600 } else { 400 },
                11.0,
                700,
                color,
                [0.0; 4],
            );
            if let Some(item) = scene.texts.last_mut() {
                item.icon_fill = Some(if selected { 1.0 } else { 0.0 });
            }
        } else {
            let label = KAOMOJI_GROUP_ICONS.get(idx - 2).copied().unwrap_or("•");
            glint::navigation::paint_tab_glyph_label(
                scene,
                None,
                rect.cx(),
                rect.cy() - 2.0,
                None,
                label,
                11.0,
                700,
                11.0,
                700,
                [0.0; 4],
                color,
            );
        }
    }

    scene.text(
        layout.panel.x + EMOJI_PAD,
        text_vcenter(layout.caption_y + 7.0, 11.5),
        &model.caption,
        11.5,
        700,
        palette.on_surface_variant,
        FontFamily::Sans,
    );

    let scroll = model.scroll_offset.clamp(0.0, layout.max_scroll);
    if model.items.is_empty() {
        let icon = if model.searching {
            "search_off"
        } else if model.category == 0 {
            "schedule"
        } else {
            "star"
        };
        let empty_msg = if model.searching {
            format!("Nothing matches \"{}\"", model.query.trim())
        } else if model.category == 0 {
            "Nothing used yet".to_owned()
        } else {
            "Right-click any item to favourite it".to_owned()
        };
        scene.text_anchored(
            layout.grid.cx(),
            icon_vcenter(layout.grid.cy() - 16.0, 32.0),
            icon,
            32.0,
            400,
            with_alpha(palette.on_surface_variant, 0.55),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.text_anchored(
            layout.grid.cx(),
            text_vcenter(layout.grid.cy() + 20.0, 12.5),
            &empty_msg,
            12.5,
            600,
            palette.on_surface_variant,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        return;
    }

    let first_row = (scroll / layout.cell_h).floor().max(0.0) as usize;
    let last_row = ((scroll + layout.grid.h) / layout.cell_h).ceil().max(0.0) as usize;
    let start_idx = first_row * layout.cols;
    let end_idx = (last_row * layout.cols).min(model.items.len());
    let pad = 2.0;

    for idx in start_idx..end_idx {
        let item = &model.items[idx];
        let cell = layout.cell_rect(idx, scroll);
        if cell.y < layout.grid.y - 0.5 || cell.bottom() > layout.grid.bottom() + 0.5 {
            continue;
        }
        let selected = model.selected == idx;
        let hovered = model.hover == Some(EmojiHit::Cell(idx));
        let copied = model
            .last_copied_glyph
            .as_deref()
            .is_some_and(|g| g == item.glyph);
        let is_fav = model.fav_flags.get(idx).copied().unwrap_or(false);

        let bg = if copied {
            Some(with_alpha(palette.primary, 0.36))
        } else if hovered {
            Some(with_alpha(palette.primary, 0.16))
        } else if selected {
            Some(palette.container_highest)
        } else {
            None
        };
        if let Some(fill) = bg {
            scene.round_rect(
                cell.x + pad,
                cell.y + pad,
                cell.w - pad * 2.0,
                cell.h - pad * 2.0,
                SHAPE_S,
                fill,
            );
        }
        if selected {
            scene.outlined_round_rect(
                cell.x + pad,
                cell.y + pad,
                cell.w - pad * 2.0,
                cell.h - pad * 2.0,
                SHAPE_S,
                1.0,
                [0.0, 0.0, 0.0, 0.0],
                with_alpha(palette.primary, 0.52),
            );
        }
        if item.is_kaomoji {
            let shown = fit_inline_text(&item.glyph, cell.w - 14.0, 13.0);
            scene.text_anchored(
                cell.cx(),
                text_vcenter(cell.cy(), 13.0),
                &shown,
                13.0,
                500,
                palette.on_surface,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        } else {
            scene.text_anchored(
                cell.cx(),
                text_vcenter(cell.cy(), 24.0),
                &item.glyph,
                24.0,
                400,
                palette.on_surface,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        if is_fav {
            scene.round_rect(
                cell.right() - 9.0,
                cell.y + 5.0,
                5.0,
                5.0,
                2.5,
                palette.primary,
            );
        }
    }

    if layout.max_scroll > 0.5 {
        paint_scrollbar(scene, model, layout, scroll, palette);
    }
}

fn paint_gif_tab(
    scene: &mut Scene,
    model: &EmojiPickerModel,
    gif: &GifTabModel,
    layout: &EmojiPickerLayout,
    palette: &Palette,
) {
    // Sub-nav chips (Back + Browse / Trending / Favourites / Recents / Local).
    if let Some(back) = layout.gif_back {
        let hovered = model.hover == Some(EmojiHit::GifBack);
        if hovered {
            scene.round_rect(
                back.x,
                back.y,
                back.w,
                back.h,
                back.h * 0.5,
                with_alpha(palette.on_surface, 0.1),
            );
        }
        scene.text_anchored(
            back.cx(),
            icon_vcenter(back.cy(), 18.0),
            "chevron_left",
            18.0,
            600,
            palette.on_surface,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
    for &(lane, rect) in &layout.gif_chips {
        let active = gif.lane == lane;
        let hovered = model.hover == Some(EmojiHit::GifLane(lane));
        if active {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                with_alpha(palette.primary, 0.2),
            );
        } else {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                if hovered {
                    with_alpha(palette.on_surface, 0.08)
                } else {
                    palette.container_high
                },
            );
        }
        scene.text_anchored(
            rect.cx(),
            text_vcenter(rect.cy(), 11.5),
            lane.label(),
            11.5,
            if active { 700 } else { 600 },
            if active {
                palette.primary
            } else {
                palette.on_surface_variant
            },
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    // Dimmed attribution shown only when GIFs tab is active.
    let attr = format!("Powered by {}", gif.provider.label());
    let attr_w = full_text_width(&attr, 10.0, 0.0);
    let last_chip_right = layout
        .gif_chips
        .last()
        .map(|(_, r)| r.right())
        .unwrap_or(layout.panel.x + EMOJI_PAD);
    if layout.panel.right() - EMOJI_PAD - attr_w > last_chip_right + 12.0 {
        let chip_cy = layout
            .gif_chips
            .first()
            .map(|(_, r)| r.cy())
            .unwrap_or(layout.search_bar.bottom() + 26.0);
        scene.text_anchored(
            layout.panel.right() - EMOJI_PAD,
            text_vcenter(chip_cy, 10.0),
            &attr,
            10.0,
            500,
            with_alpha(palette.on_surface_variant, 0.58),
            FontFamily::Sans,
            TextAnchor::End,
        );
    }

    let scroll = gif.scroll_offset.clamp(0.0, layout.max_scroll);

    if gif.lane == GifLane::Browse {
        for (idx, tile) in gif.browse_tiles.iter().enumerate() {
            let Some(base_rect) = layout.gif_browse_rects.get(idx) else {
                continue;
            };
            let full_rect = Rect {
                x: base_rect.x,
                y: base_rect.y - scroll,
                w: base_rect.w,
                h: base_rect.h,
            };
            let vis_top = full_rect.y.max(layout.grid.y);
            let vis_bottom = full_rect.bottom().min(layout.grid.bottom());
            if vis_bottom <= vis_top + 4.0 {
                continue;
            }
            let fully_visible = full_rect.y >= layout.grid.y - 0.5
                && full_rect.bottom() <= layout.grid.bottom() + 0.5;
            let rect = Rect {
                x: full_rect.x,
                y: vis_top,
                w: full_rect.w,
                h: vis_bottom - vis_top,
            };
            let hovered = fully_visible && model.hover == Some(EmojiHit::GifBrowseTile(idx));
            let base_fill = if hovered {
                palette.container_highest
            } else {
                palette.container_high
            };
            scene.outlined_round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                SHAPE_M,
                if hovered { 1.5 } else { 1.0 },
                base_fill,
                if hovered {
                    with_alpha(palette.primary, 0.65)
                } else {
                    with_alpha(palette.outline_variant, 0.32)
                },
            );
            if let Some(asset) = &tile.preview {
                scene.image_rounded(
                    rect.x + 1.0,
                    rect.y + 1.0,
                    rect.w - 2.0,
                    rect.h - 2.0,
                    SHAPE_M - 1.0,
                    Arc::clone(asset),
                    1.0,
                );
                scene.cover_crop_last_image();
                scene.tint_last_image(
                    [0.0, 0.0, 0.0, 1.0],
                    if hovered { 0.35 } else { 0.52 },
                    false,
                );
            }
            if !fully_visible {
                continue;
            }
            let title_color = if tile.preview.is_some() {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                palette.on_surface
            };
            let sub_color = if tile.preview.is_some() {
                [1.0, 1.0, 1.0, 0.78]
            } else {
                palette.on_surface_variant
            };
            let icon = match tile.lane {
                GifLane::Favourites => "star",
                GifLane::Trending => "trending_up",
                GifLane::Recents => "schedule",
                GifLane::Local => "folder",
                _ => "category",
            };
            if tile.preview.is_none() {
                scene.text_anchored(
                    full_rect.cx(),
                    icon_vcenter(full_rect.cy() - 12.0, 20.0),
                    icon,
                    20.0,
                    500,
                    if hovered {
                        palette.primary
                    } else {
                        palette.on_surface_variant
                    },
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
            let label = fit_inline_text(&tile.label, full_rect.w - 20.0, 13.0);
            scene.text_anchored(
                full_rect.cx(),
                text_vcenter(
                    if tile.preview.is_some() {
                        full_rect.cy() - 6.0
                    } else {
                        full_rect.cy() + 10.0
                    },
                    13.0,
                ),
                &label,
                13.0,
                700,
                title_color,
                FontFamily::Sans,
                TextAnchor::Center,
            );
            if let Some(count) = tile.count {
                let sub = format!("{count} {}", if count == 1 { "GIF" } else { "GIFs" });
                scene.text_anchored(
                    full_rect.cx(),
                    text_vcenter(
                        if tile.preview.is_some() {
                            full_rect.cy() + 12.0
                        } else {
                            full_rect.cy() + 26.0
                        },
                        10.0,
                    ),
                    &sub,
                    10.0,
                    600,
                    sub_color,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }
        if layout.max_scroll > 0.5 {
            paint_scrollbar(scene, model, layout, scroll, palette);
        }
        return;
    }

    // Loading shimmer skeleton masonry wall.
    if gif.loading && gif.entries.is_empty() {
        let col_w = ((layout.grid.w - GIF_GAP) * 0.5).floor();
        let pulse = 0.5 + 0.5 * (gif.shimmer_phase * 4.2).sin();
        let shimmer = with_alpha(palette.on_surface, 0.06 + pulse * 0.07);
        let heights = [[112.0, 148.0, 96.0], [142.0, 98.0, 128.0]];
        for c in 0..2 {
            let mut y = layout.grid.y;
            for h in heights[c] {
                if y + h > layout.grid.bottom() {
                    break;
                }
                scene.round_rect(
                    layout.grid.x + c as f32 * (col_w + GIF_GAP),
                    y,
                    col_w,
                    h,
                    SHAPE_S,
                    shimmer,
                );
                y += h + GIF_GAP;
            }
        }
        scene.text_anchored(
            layout.grid.cx(),
            text_vcenter(layout.grid.y + 18.0, 11.5),
            &format!("Loading {} GIFs…", gif.provider.label()),
            11.5,
            600,
            palette.on_surface_variant,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        return;
    }

    // Error state with Retry button.
    if let Some(err) = &gif.error {
        if gif.entries.is_empty() {
            scene.text_anchored(
                layout.grid.cx(),
                icon_vcenter(layout.grid.cy() - 28.0, 30.0),
                "cloud_off",
                30.0,
                400,
                with_alpha(palette.error, 0.8),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            let shown = fit_inline_text(err, layout.grid.w - 32.0, 12.0);
            scene.text_anchored(
                layout.grid.cx(),
                text_vcenter(layout.grid.cy() + 4.0, 12.0),
                &shown,
                12.0,
                600,
                palette.on_surface,
                FontFamily::Sans,
                TextAnchor::Center,
            );
            if let Some(retry) = layout.gif_retry {
                let hovered = model.hover == Some(EmojiHit::GifRetry);
                scene.round_rect(
                    retry.x,
                    retry.y,
                    retry.w,
                    retry.h,
                    retry.h * 0.5,
                    if hovered {
                        with_alpha(palette.primary, 0.3)
                    } else {
                        with_alpha(palette.primary, 0.18)
                    },
                );
                scene.text_anchored(
                    retry.cx(),
                    text_vcenter(retry.cy(), 12.0),
                    "Retry",
                    12.0,
                    700,
                    palette.primary,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
            return;
        }
    }

    // Empty state for Favourites, Recents, Local, Search, Trending.
    if gif.entries.is_empty() {
        let (icon, msg) = match gif.lane {
            GifLane::Favourites => (
                "star",
                "Hover or select a GIF and click the star to save it",
            ),
            GifLane::Recents => ("schedule", "GIFs you copy appear here"),
            GifLane::Local => ("folder_open", "No .gif files found in your GIFs folder"),
            _ => ("search_off", "No GIFs matched your search"),
        };
        scene.text_anchored(
            layout.grid.cx(),
            icon_vcenter(layout.grid.cy() - 18.0, 30.0),
            icon,
            30.0,
            400,
            with_alpha(palette.on_surface_variant, 0.55),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        let shown = fit_inline_text(msg, layout.grid.w - 28.0, 12.0);
        scene.text_anchored(
            layout.grid.cx(),
            text_vcenter(layout.grid.cy() + 16.0, 12.0),
            &shown,
            12.0,
            600,
            palette.on_surface_variant,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        if gif.lane == GifLane::Local {
            let path_hint = fit_inline_text(&gif.gif_dir_label, layout.grid.w - 28.0, 10.5);
            scene.text_anchored(
                layout.grid.cx(),
                text_vcenter(layout.grid.cy() + 36.0, 10.5),
                &path_hint,
                10.5,
                500,
                with_alpha(palette.on_surface_variant, 0.72),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        return;
    }

    // 2-column masonry waterfall of GIF cards, clipped strictly to layout.grid.
    for card in &layout.gif_cards {
        let reveal = gif_card_reveal(gif.results_elapsed, card.index);
        if reveal <= 0.005 {
            continue;
        }
        let lift = (1.0 - reveal) * 14.0;
        let full_rect = Rect {
            x: card.rect.x,
            y: card.rect.y - scroll + lift,
            w: card.rect.w,
            h: card.rect.h,
        };
        let vis_top = full_rect.y.max(layout.grid.y);
        let vis_bottom = full_rect.bottom().min(layout.grid.bottom());
        if vis_bottom <= vis_top + 4.0 {
            continue;
        }
        let clipped_top = full_rect.y < layout.grid.y;
        let clipped_bottom = full_rect.bottom() > layout.grid.bottom();
        let rect = Rect {
            x: full_rect.x,
            y: vis_top,
            w: full_rect.w,
            h: vis_bottom - vis_top,
        };
        let entry = &gif.entries[card.index];
        let selected = gif.selected_active && gif.selected == card.index;
        let hovered = model.hover == Some(EmojiHit::GifItem(card.index))
            || model.hover == Some(EmojiHit::GifItemFav(card.index));
        let is_fav = gif.fav_flags.get(card.index).copied().unwrap_or(false);
        let copied = model
            .last_copied_glyph
            .as_deref()
            .is_some_and(|k| k == entry.key());

        // Selection/hover border sits behind/around image (rects draw before images in libglint).
        if selected || hovered || copied {
            let border = if copied {
                with_alpha(palette.primary, reveal)
            } else if selected {
                with_alpha(palette.primary, 0.88 * reveal)
            } else {
                with_alpha(palette.primary, 0.55 * reveal)
            };
            scene.round_rect(
                rect.x - 2.0,
                rect.y - 2.0,
                rect.w + 4.0,
                rect.h + 4.0,
                SHAPE_S + 2.0,
                border,
            );
        }
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            SHAPE_S,
            with_alpha(palette.container_high, palette.container_high[3] * reveal),
        );

        if let Some(Some(asset)) = gif.previews.get(card.index) {
            scene.image_rounded(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                SHAPE_S.min(rect.w.min(rect.h) * 0.5),
                Arc::clone(asset),
                reveal,
            );
            if hovered || copied {
                let tint = if copied {
                    palette.primary
                } else {
                    [0.0, 0.0, 0.0, 1.0]
                };
                scene.tint_last_image(tint, (if copied { 0.28 } else { 0.22 }) * reveal, false);
            }
        } else if !clipped_top && !clipped_bottom {
            scene.text_anchored(
                rect.cx(),
                icon_vcenter(rect.cy(), 22.0),
                "gif",
                22.0,
                500,
                with_alpha(palette.on_surface_variant, 0.55 * reveal),
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }

        // Star badge: morphs fluidly from rounded outlined white star to filled accent star,
        // with animated hover highlight and squircle + size spring on click.
        let fav_t = gif
            .fav_progress
            .get(card.index)
            .copied()
            .unwrap_or(if is_fav { 1.0 } else { 0.0 })
            .clamp(0.0, 1.0);
        let star_hover_t = gif
            .fav_hover
            .get(card.index)
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let star_press_t = gif
            .fav_press
            .get(card.index)
            .copied()
            .unwrap_or(0.0)
            .clamp(-0.25, 1.25);
        if (is_fav || fav_t > 0.02 || star_hover_t > 0.02 || hovered || selected) && !clipped_top {
            let fav_rect = Rect {
                x: card.fav_rect.x,
                y: card.fav_rect.y - scroll + lift,
                w: card.fav_rect.w,
                h: card.fav_rect.h,
            };
            let pulse = (fav_t * std::f32::consts::PI).sin();
            if pulse > 0.02 {
                let ring_d = fav_rect.w * (1.0 + 0.52 * fav_t);
                overlay_round_rect(
                    scene,
                    fav_rect.cx() - ring_d * 0.5,
                    fav_rect.cy() - ring_d * 0.5,
                    ring_d,
                    ring_d,
                    ring_d * 0.5,
                    with_alpha(palette.primary, 0.36 * pulse * reveal),
                );
            }
            let pop = 1.0 + 0.12 * star_hover_t - 0.14 * star_press_t + 0.16 * pulse;
            let badge_d = fav_rect.w * pop;
            let badge_r = badge_d * (0.34 - 0.08 * star_press_t.clamp(0.0, 1.0));
            let scrim_alpha = (0.42 + 0.10 * fav_t) * reveal;
            overlay_round_rect(
                scene,
                fav_rect.cx() - badge_d * 0.5,
                fav_rect.cy() - badge_d * 0.5,
                badge_d,
                badge_d,
                badge_r,
                [0.0, 0.0, 0.0, scrim_alpha],
            );
            let hover_a = (0.24 * star_hover_t + 0.12 * star_press_t.max(0.0)).clamp(0.0, 0.36);
            if hover_a > 0.01 {
                overlay_round_rect(
                    scene,
                    fav_rect.cx() - badge_d * 0.5,
                    fav_rect.cy() - badge_d * 0.5,
                    badge_d,
                    badge_d,
                    badge_r,
                    [1.0, 1.0, 1.0, hover_a * reveal],
                );
            }
            let star_color = [
                1.0 + (palette.primary[0] - 1.0) * fav_t,
                1.0 + (palette.primary[1] - 1.0) * fav_t,
                1.0 + (palette.primary[2] - 1.0) * fav_t,
                (0.94 + 0.06 * fav_t) * reveal,
            ];
            let star_size = (16.0 * (1.0 + 0.10 * star_hover_t - 0.18 * star_press_t + 0.14 * pulse))
                .max(10.0);
            scene.text_anchored(
                fav_rect.cx(),
                icon_vcenter(fav_rect.cy(), star_size),
                "star",
                star_size,
                if fav_t > 0.5 { 600 } else { 400 },
                star_color,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            scene.icon_fill(fav_t);
        }

        // Title overlay caption on hover/selection with soft scrim pill for readability.
        if (hovered || selected) && !clipped_bottom {
            let title = fit_inline_text(&entry.title, rect.w - 34.0, 10.5);
            let pill_w = (full_text_width(&title, 10.5, 0.0).ceil() + 24.0).min(rect.w - 10.0);
            let pill_h = 20.0;
            let pill_x = rect.x + 5.0;
            let pill_y = rect.bottom() - pill_h - 5.0;
            overlay_round_rect(
                scene,
                pill_x,
                pill_y,
                pill_w,
                pill_h,
                pill_h * 0.5,
                [0.0, 0.0, 0.0, 0.58 * reveal],
            );
            scene.text_anchored(
                pill_x + pill_w * 0.5,
                text_vcenter(pill_y + pill_h * 0.5, 10.5),
                &title,
                10.5,
                700,
                [1.0, 1.0, 1.0, 0.96 * reveal],
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }

    if layout.max_scroll > 0.5 {
        paint_scrollbar(scene, model, layout, scroll, palette);
    }
}

fn paint_scrollbar(
    scene: &mut Scene,
    model: &EmojiPickerModel,
    layout: &EmojiPickerLayout,
    scroll: f32,
    palette: &Palette,
) {
    let Some(thumb) = scrollbar_thumb(layout, scroll) else {
        return;
    };
    let hover_t = model.motion.map(|m| m.scrollbar_hover).unwrap_or(0.0);
    let drag_t = model.motion.map(|m| m.scrollbar_drag).unwrap_or(0.0);
    let width = 4.0 + 2.0 * hover_t + 1.5 * drag_t;
    let cx = layout.grid.right() + 6.5;
    let base = with_alpha(palette.on_surface_variant, 0.34);
    let hovered = [
        base[0] + (1.0 - base[0]) * hover_t,
        base[1] + (1.0 - base[1]) * hover_t,
        base[2] + (1.0 - base[2]) * hover_t,
        base[3] + (0.88 - base[3]) * hover_t,
    ];
    let color = [
        hovered[0] + (palette.primary[0] - hovered[0]) * drag_t,
        hovered[1] + (palette.primary[1] - hovered[1]) * drag_t,
        hovered[2] + (palette.primary[2] - hovered[2]) * drag_t,
        hovered[3] + (1.0 - hovered[3]) * drag_t,
    ];
    scene.round_rect(
        cx - width * 0.5,
        thumb.y,
        width,
        thumb.h,
        width * 0.5,
        color,
    );
}

fn paint_gif_footer(
    scene: &mut Scene,
    model: &EmojiPickerModel,
    gif: &GifTabModel,
    layout: &EmojiPickerLayout,
    footer: Rect,
    palette: &Palette,
) {
    let selected_entry = if gif.lane == GifLane::Browse {
        None
    } else {
        gif.entries.get(gif.selected)
    };
    if let Some(entry) = selected_entry {
        let meta_w = (layout.fav_btn.x - 10.0 - footer.x).max(60.0);
        let title = fit_inline_text(&entry.title, meta_w, 12.5);
        scene.text(
            footer.x,
            text_vcenter(footer.cy(), 12.5),
            &title,
            12.5,
            600,
            palette.on_surface,
            FontFamily::Sans,
        );

        let is_fav = gif.fav_flags.get(gif.selected).copied().unwrap_or(false);
        let fav_t = gif
            .fav_progress
            .get(gif.selected)
            .copied()
            .unwrap_or(if is_fav { 1.0 } else { 0.0 })
            .clamp(0.0, 1.0);
        let hover_t = model.footer_fav_hover.clamp(0.0, 1.0);
        let press_t = model.footer_fav_press.clamp(-0.25, 1.25);
        let pulse = (fav_t * std::f32::consts::PI).sin();
        if hover_t > 0.02 || press_t.abs() > 0.02 {
            let bg_scale = 1.0 + 0.08 * hover_t - 0.14 * press_t + 0.06 * pulse;
            let bg_d = layout.fav_btn.w * bg_scale;
            let bg_r = bg_d * (0.34 - 0.08 * press_t.clamp(0.0, 1.0));
            let bg_a = (0.14 * hover_t + 0.10 * press_t.max(0.0)).clamp(0.0, 0.28);
            scene.round_rect(
                layout.fav_btn.cx() - bg_d * 0.5,
                layout.fav_btn.cy() - bg_d * 0.5,
                bg_d,
                bg_d,
                bg_r,
                [1.0, 1.0, 1.0, bg_a],
            );
        }
        let star_color = [
            palette.on_surface_variant[0]
                + (palette.primary[0] - palette.on_surface_variant[0]) * fav_t,
            palette.on_surface_variant[1]
                + (palette.primary[1] - palette.on_surface_variant[1]) * fav_t,
            palette.on_surface_variant[2]
                + (palette.primary[2] - palette.on_surface_variant[2]) * fav_t,
            palette.on_surface_variant[3] + (1.0 - palette.on_surface_variant[3]) * fav_t,
        ];
        let star_size =
            (20.0 * (1.0 + 0.10 * hover_t - 0.18 * press_t + 0.14 * pulse)).max(12.0);
        scene.text_anchored(
            layout.fav_btn.cx(),
            icon_vcenter(layout.fav_btn.cy(), star_size),
            "star",
            star_size,
            if fav_t > 0.5 { 600 } else { 400 },
            star_color,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.icon_fill(fav_t);
    }
}

fn paint_emoji_footer(
    scene: &mut Scene,
    model: &EmojiPickerModel,
    layout: &EmojiPickerLayout,
    footer: Rect,
    palette: &Palette,
) {
    let preview_size = 40.0;
    let preview_rect = Rect {
        x: footer.x,
        y: footer.cy() - preview_size * 0.5,
        w: preview_size,
        h: preview_size,
    };
    let right_limit = layout
        .tone_dots
        .first()
        .map(|r| r.x - 10.0)
        .unwrap_or(layout.fav_btn.x - 10.0);
    let meta_x = preview_rect.right() + 10.0;
    let meta_w = (right_limit - meta_x).max(60.0);

    if let Some(current) = &model.current {
        scene.round_rect(
            preview_rect.x,
            preview_rect.y,
            preview_rect.w,
            preview_rect.h,
            SHAPE_S,
            palette.container_high,
        );
        if current.is_kaomoji {
            let shown = fit_inline_text(&current.glyph, preview_rect.w - 6.0, 11.0);
            scene.text_anchored(
                preview_rect.cx(),
                text_vcenter(preview_rect.cy(), 11.0),
                &shown,
                11.0,
                600,
                palette.on_surface,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        } else {
            scene.text_anchored(
                preview_rect.cx(),
                text_vcenter(preview_rect.cy(), 26.0),
                &current.glyph,
                26.0,
                400,
                palette.on_surface,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }

        let title_y = text_vcenter(footer.cy() - 9.0, 12.5);
        if let Some(sc) = &current.shortcode {
            let sc_shown = fit_inline_text(sc, meta_w * 0.65, 12.5);
            let sc_w = full_text_width(&sc_shown, 12.5, 0.0);
            scene.text(
                meta_x,
                title_y,
                &sc_shown,
                12.5,
                700,
                palette.primary,
                FontFamily::Sans,
            );
            let rem_w = (meta_w - sc_w - 8.0).max(0.0);
            if rem_w > 24.0 {
                let name_shown = fit_inline_text(&current.name, rem_w, 12.0);
                scene.text(
                    meta_x + sc_w + 8.0,
                    title_y,
                    &name_shown,
                    12.0,
                    600,
                    palette.on_surface,
                    FontFamily::Sans,
                );
            }
        } else {
            let name_shown = fit_inline_text(&current.name, meta_w, 12.5);
            scene.text(
                meta_x,
                title_y,
                &name_shown,
                12.5,
                700,
                palette.on_surface,
                FontFamily::Sans,
            );
        }

        let sub = if current.keywords.is_empty() {
            "Click or Enter to copy · Right-click to favourite"
        } else {
            &current.keywords
        };
        let sub_shown = fit_inline_text(sub, meta_w, 10.5);
        scene.text(
            meta_x,
            text_vcenter(footer.cy() + 10.0, 10.5),
            &sub_shown,
            10.5,
            500,
            with_alpha(palette.on_surface_variant, 0.8),
            FontFamily::Sans,
        );
    } else {
        scene.text(
            footer.x,
            text_vcenter(footer.cy(), 12.0),
            "Click or press Enter to copy · Esc to close",
            12.0,
            600,
            palette.on_surface_variant,
            FontFamily::Sans,
        );
    }

    for (idx, dot) in layout.tone_dots.iter().enumerate() {
        let selected = model.skin_tone == idx;
        let hovered = model.hover == Some(EmojiHit::SkinTone(idx));
        let size = if selected {
            13.0
        } else if hovered {
            11.0
        } else {
            9.5
        };
        let color = rgba(
            SKIN_TONE_COLORS[idx],
            if selected || hovered { 1.0 } else { 0.72 },
        );
        if selected {
            scene.round_rect(
                dot.cx() - size * 0.5 - 2.0,
                dot.cy() - size * 0.5 - 2.0,
                size + 4.0,
                size + 4.0,
                (size + 4.0) * 0.5,
                with_alpha(palette.primary, 0.55),
            );
        }
        scene.round_rect(
            dot.cx() - size * 0.5,
            dot.cy() - size * 0.5,
            size,
            size,
            size * 0.5,
            color,
        );
    }

    if model.current.is_some() {
        let hover_t = model.footer_fav_hover.clamp(0.0, 1.0);
        let press_t = model.footer_fav_press.clamp(-0.25, 1.25);
        if hover_t > 0.02 || press_t.abs() > 0.02 {
            let bg_scale = 1.0 + 0.08 * hover_t - 0.14 * press_t;
            let bg_d = layout.fav_btn.w * bg_scale;
            let bg_r = bg_d * (0.34 - 0.08 * press_t.clamp(0.0, 1.0));
            let bg_a = (0.14 * hover_t + 0.10 * press_t.max(0.0)).clamp(0.0, 0.28);
            scene.round_rect(
                layout.fav_btn.cx() - bg_d * 0.5,
                layout.fav_btn.cy() - bg_d * 0.5,
                bg_d,
                bg_d,
                bg_r,
                [1.0, 1.0, 1.0, bg_a],
            );
        }
        let star_size = (20.0 * (1.0 + 0.10 * hover_t - 0.18 * press_t)).max(12.0);
        scene.text_anchored(
            layout.fav_btn.cx(),
            icon_vcenter(layout.fav_btn.cy(), star_size),
            "star",
            star_size,
            if model.current_is_fav { 600 } else { 400 },
            if model.current_is_fav {
                palette.primary
            } else {
                palette.on_surface_variant
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.icon_fill(if model.current_is_fav { 1.0 } else { 0.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::emoji::{EmojiPrefs, EmojiRegistry};

    fn sample_model(query: &str, items: Vec<EmojiDisplayItem>) -> EmojiPickerModel {
        let current = items.first().cloned();
        let fav_flags = vec![false; items.len()];
        EmojiPickerModel {
            width: 1280.0,
            height: 800.0,
            tab: EmojiTab::Emoji,
            has_kaomoji: true,
            category: 2,
            category_count: 11,
            searching: !query.is_empty(),
            caption: "Smileys & Emotion".to_owned(),
            query: query.to_owned(),
            query_cursor: query.len(),
            query_anchor: query.len(),
            caret_visible: true,
            items,
            fav_flags,
            selected: 0,
            hover: None,
            scroll_offset: 0.0,
            current,
            current_is_fav: false,
            current_has_tones: true,
            footer_fav_hover: 0.0,
            footer_fav_press: 0.0,
            skin_tone: 0,
            last_copied_glyph: None,
            last_copied_label: "Copied",
            gif: None,
            motion: None,
            open_progress: 1.0,
        }
    }

    #[test]
    fn emoji_picker_layout_and_hits_cover_controls() {
        let reg = EmojiRegistry::load_default();
        let items: Vec<EmojiDisplayItem> = reg
            .entries_in_group(0)
            .into_iter()
            .take(40)
            .map(|i| {
                let e = &reg.entries[i];
                EmojiDisplayItem {
                    glyph: e.glyph.clone(),
                    name: e.name.clone(),
                    shortcode: Some(e.display_shortcode()),
                    keywords: e.keywords.clone(),
                    is_kaomoji: false,
                }
            })
            .collect();
        let model = sample_model("", items);
        let layout = emoji_picker_layout(&model);
        assert_eq!(emoji_picker_hit(&model, 10.0, 10.0), EmojiHit::Outside);
        assert_eq!(
            emoji_picker_hit(&model, layout.close_btn.cx(), layout.close_btn.cy()),
            EmojiHit::Close
        );
        assert_eq!(
            emoji_picker_hit(&model, layout.fav_btn.cx(), layout.fav_btn.cy()),
            EmojiHit::FavToggle
        );
        let cell0 = layout.cell_rect(0, 0.0);
        assert_eq!(
            emoji_picker_hit(&model, cell0.cx(), cell0.cy()),
            EmojiHit::Cell(0)
        );
        let dot2 = layout.tone_dots[2];
        assert_eq!(
            emoji_picker_hit(&model, dot2.cx(), dot2.cy()),
            EmojiHit::SkinTone(2)
        );
        // Three full-width tabs: Emoji, Kaomoji, GIFs.
        let emoji_r = layout.tab_rect(EmojiTab::Emoji);
        let kaomoji_r = layout.tab_rect(EmojiTab::Kaomoji);
        let gifs_r = layout.tab_rect(EmojiTab::Gifs);
        assert_eq!(layout.tabs.len(), 3);
        assert_eq!(
            emoji_picker_hit(&model, emoji_r.cx(), emoji_r.cy()),
            EmojiHit::Tab(EmojiTab::Emoji)
        );
        assert_eq!(
            emoji_picker_hit(&model, kaomoji_r.cx(), kaomoji_r.cy()),
            EmojiHit::Tab(EmojiTab::Kaomoji)
        );
        assert_eq!(
            emoji_picker_hit(&model, gifs_r.cx(), gifs_r.cy()),
            EmojiHit::Tab(EmojiTab::Gifs)
        );
        assert!((emoji_r.w - kaomoji_r.w).abs() < 0.5);
        assert!((kaomoji_r.w - gifs_r.w).abs() < 0.5);
        assert!(layout.grid.bottom() <= layout.footer.expect("emoji footer").y - 10.0);
        assert!(layout.tab_track.y > layout.grid.bottom());
        let mut no_tone_model = model.clone();
        no_tone_model.current_has_tones = false;
        assert!(emoji_picker_layout(&no_tone_model).tone_dots.is_empty());
        let scene = emoji_picker_scene(&model, &ThemePalette::default(), &LookConfig::default());
        assert!(!scene.texts.is_empty());
        assert!(!scene.rects.is_empty());
        assert!(!scene.texts.iter().any(|t| t.text.contains("Powered by")));
    }

    #[test]
    fn tab_motion_interpolates_like_configure_system_rail() {
        let mut motion = EmojiMotion::new();
        let r0 = Rect {
            x: 100.0,
            y: 20.0,
            w: 50.0,
            h: 30.0,
        };
        let r1 = Rect {
            x: 260.0,
            y: 20.0,
            w: 64.0,
            h: 30.0,
        };
        motion.sync_targets(EmojiTab::Emoji, r0, Some(50.0), 0, 0, false);
        assert_eq!(motion.tab_x.value, 100.0);
        motion.sync_targets(EmojiTab::Gifs, r1, Some(50.0), 0, 2, false);
        assert!(motion.is_animating());
        assert!(motion.page_slide.value > 0.0);
        assert_eq!(motion.page_fade.value, 0.0);
        motion.step(0.032);
        assert!(motion.tab_x.value > 100.0 && motion.tab_x.value < 280.0);
        assert!(motion.page_fade.value > 0.0 && motion.page_fade.value <= 1.0);
        for _ in 0..80 {
            motion.step(0.016);
        }
        assert!((motion.tab_x.value - 260.0).abs() < 1.0);
        assert!((motion.page_slide.value).abs() < 1.0);
        assert!((motion.page_fade.value - 1.0).abs() < 0.02);
    }

    #[test]
    fn emoji_picker_renders_real_png_with_system_emoji_font() {
        let reg = EmojiRegistry::load_default();
        let mut prefs = EmojiPrefs::default();
        prefs.recent_emoji = vec!["😂".into(), "😭".into(), "💀".into()];
        let mut state = bwliss_shell::emoji::EmojiPickerState::new(reg, prefs);
        state.category = 0;
        let items = state.items().to_vec();
        let current = items.get(1).cloned();
        let model = EmojiPickerModel {
            width: 640.0,
            height: 680.0,
            tab: EmojiTab::Emoji,
            has_kaomoji: true,
            category: 0,
            category_count: state.category_count(),
            searching: false,
            caption: state.caption(),
            query: String::new(),
            query_cursor: 0,
            query_anchor: 0,
            caret_visible: true,
            fav_flags: vec![false; items.len()],
            selected: 1,
            hover: None,
            scroll_offset: 0.0,
            current,
            current_is_fav: false,
            current_has_tones: false,
            footer_fav_hover: 0.0,
            footer_fav_press: 0.0,
            skin_tone: 0,
            last_copied_glyph: None,
            last_copied_label: "Copied",
            gif: None,
            motion: None,
            open_progress: 1.0,
            items,
        };
        let scene = emoji_picker_scene(&model, &ThemePalette::default(), &LookConfig::default());
        assert!(scene.texts.iter().any(|t| t.text == "😭"));
        assert!(scene.texts.iter().any(|t| t.text == ":sob:"));

        if let Ok(out_dir) = std::env::var("BWLISS_EMOJI_CAPTURE_DIR") {
            let out_dir = std::path::PathBuf::from(out_dir);
            std::fs::create_dir_all(&out_dir).expect("create capture dir");
            let mut renderer = crate::render::Renderer::new().expect("vulkan renderer");

            renderer
                .render_to_image(&scene, 640, 680)
                .expect("emoji")
                .save_png(out_dir.join("emoji-tab.png"))
                .expect("save");

            let gif_browse = EmojiPickerModel {
                width: 640.0,
                height: 700.0,
                tab: EmojiTab::Gifs,
                has_kaomoji: true,
                category: 0,
                category_count: 0,
                searching: false,
                caption: String::new(),
                query: String::new(),
                query_cursor: 0,
                query_anchor: 0,
                caret_visible: true,
                items: Vec::new(),
                fav_flags: Vec::new(),
                selected: 0,
                hover: None,
                scroll_offset: 0.0,
                current: None,
                current_is_fav: false,
                current_has_tones: false,
                footer_fav_hover: 0.0,
                footer_fav_press: 0.0,
                skin_tone: 0,
                last_copied_glyph: None,
                last_copied_label: "Link copied",
                gif: Some(GifTabModel {
                    provider: GifProvider::Tenor,
                    lane: GifLane::Browse,
                    loading: false,
                    error: None,
                    entries: Vec::new(),
                    previews: Vec::new(),
                    fav_flags: Vec::new(),
                    fav_progress: Vec::new(),
                    fav_hover: Vec::new(),
                    fav_press: Vec::new(),
                    browse_tiles: vec![
                        GifBrowseTile {
                            lane: GifLane::Favourites,
                            label: "Favourites".into(),
                            search_term: None,
                            count: Some(2),
                            preview: None,
                        },
                        GifBrowseTile {
                            lane: GifLane::Trending,
                            label: "Trending GIFs".into(),
                            search_term: None,
                            count: Some(24),
                            preview: None,
                        },
                        GifBrowseTile {
                            lane: GifLane::Recents,
                            label: "Recents".into(),
                            search_term: None,
                            count: Some(3),
                            preview: None,
                        },
                        GifBrowseTile {
                            lane: GifLane::Local,
                            label: "Local".into(),
                            search_term: None,
                            count: Some(0),
                            preview: None,
                        },
                    ],
                    categories: Vec::new(),
                    selected: 0,
                    selected_active: false,
                    scroll_offset: 0.0,
                    gif_dir_label: "~/Pictures/GIFs".into(),
                    shimmer_phase: 0.0,
                    results_elapsed: GIF_REVEAL_TOTAL,
                }),
                motion: None,
                open_progress: 1.0,
            };
            let sc = emoji_picker_scene(
                &gif_browse,
                &ThemePalette::default(),
                &LookConfig::default(),
            );
            assert!(sc.texts.iter().any(|t| t.text == "Powered by Tenor"));
            assert!(emoji_picker_layout(&gif_browse).footer.is_none());
            assert!(!sc.texts.iter().any(|t| t.text.contains("Tab switches tabs")));
            renderer
                .render_to_image(&sc, 640, 700)
                .expect("gif-browse")
                .save_png(out_dir.join("gif-browse.png"))
                .expect("save");

            let mk_frame = |r: u8, g: u8, b: u8, w: u32, h: u32| -> Arc<IconAsset> {
                let mut px = Vec::with_capacity((w * h * 4) as usize);
                for y in 0..h {
                    for x in 0..w {
                        let f = y as f32 / h.max(1) as f32;
                        let g2 = x as f32 / w.max(1) as f32;
                        px.push(((r as f32) * (0.55 + 0.45 * f)) as u8);
                        px.push(((g as f32) * (0.55 + 0.45 * g2)) as u8);
                        px.push(((b as f32) * (0.7 + 0.3 * (1.0 - f))) as u8);
                        px.push(255);
                    }
                }
                Arc::new(IconAsset::from_premultiplied_rgba(w, h, px).expect("asset"))
            };
            let sample_entries = vec![
                GifEntry {
                    id: "1".into(),
                    provider: "tenor".into(),
                    title: "Cat Jamming".into(),
                    share_url: "https://media.tenor.com/demo/cat-jam.gif".into(),
                    page_url: "https://tenor.com/view/cat-jam".into(),
                    preview_url: "https://media.tenor.com/demo/cat-jam.gif".into(),
                    width: 480,
                    height: 320,
                    slug: String::new(),
                    ..Default::default()
                },
                GifEntry {
                    id: "2".into(),
                    provider: "tenor".into(),
                    title: "Big Celebrate".into(),
                    share_url: "https://media.giphy.com/media/party/giphy.gif".into(),
                    page_url: "https://giphy.com/gifs/party".into(),
                    preview_url: "https://media.giphy.com/media/party/giphy.gif".into(),
                    width: 300,
                    height: 360,
                    slug: String::new(),
                    ..Default::default()
                },
                GifEntry {
                    id: "3".into(),
                    provider: "tenor".into(),
                    title: "Approved Thumbs Up".into(),
                    share_url: "https://media.tenor.com/demo/ok.gif".into(),
                    page_url: "https://tenor.com/view/ok".into(),
                    preview_url: "https://media.tenor.com/demo/ok.gif".into(),
                    width: 400,
                    height: 240,
                    slug: String::new(),
                    ..Default::default()
                },
                GifEntry {
                    id: "4".into(),
                    provider: "tenor".into(),
                    title: "Mind Blown".into(),
                    share_url: "https://media.giphy.com/media/boom/giphy.gif".into(),
                    page_url: "https://giphy.com/gifs/boom".into(),
                    preview_url: "https://media.giphy.com/media/boom/giphy.gif".into(),
                    width: 360,
                    height: 360,
                    slug: String::new(),
                    ..Default::default()
                },
            ];
            let gif_results = EmojiPickerModel {
                width: 640.0,
                height: 700.0,
                tab: EmojiTab::Gifs,
                has_kaomoji: true,
                category: 0,
                category_count: 0,
                searching: true,
                caption: String::new(),
                query: "cat jam".into(),
                query_cursor: 7,
                query_anchor: 7,
                caret_visible: true,
                items: Vec::new(),
                fav_flags: Vec::new(),
                selected: 0,
                hover: Some(EmojiHit::GifItem(0)),
                scroll_offset: 0.0,
                current: None,
                current_is_fav: false,
                current_has_tones: false,
                footer_fav_hover: 0.0,
                footer_fav_press: 0.0,
                skin_tone: 0,
                last_copied_glyph: Some("https://media.tenor.com/demo/cat-jam.gif".into()),
                last_copied_label: "Link copied",
                gif: Some(GifTabModel {
                    provider: GifProvider::Tenor,
                    lane: GifLane::Search,
                    loading: false,
                    error: None,
                    entries: sample_entries,
                    previews: vec![
                        Some(mk_frame(230, 145, 95, 240, 160)),
                        Some(mk_frame(120, 165, 235, 200, 240)),
                        Some(mk_frame(110, 205, 165, 240, 144)),
                        Some(mk_frame(205, 120, 195, 220, 220)),
                    ],
                    fav_flags: vec![true, false, false, true],
                    fav_progress: vec![1.0, 0.0, 0.0, 1.0],
                    fav_hover: vec![0.0; 4],
                    fav_press: vec![0.0; 4],
                    browse_tiles: Vec::new(),
                    categories: Vec::new(),
                    selected: 0,
                    selected_active: false,
                    scroll_offset: 0.0,
                    gif_dir_label: "~/Pictures/GIFs".into(),
                    shimmer_phase: 0.0,
                    results_elapsed: GIF_REVEAL_TOTAL,
                }),
                motion: None,
                open_progress: 1.0,
            };
            let sc = emoji_picker_scene(
                &gif_results,
                &ThemePalette::default(),
                &LookConfig::default(),
            );
            renderer
                .render_to_image(&sc, 640, 700)
                .expect("results")
                .save_png(out_dir.join("gif-results-demo.png"))
                .expect("save");
        }
    }

    #[test]
    fn gif_star_morphs_fill_and_color_and_no_static_first_highlight() {
        let entry = GifEntry {
            id: "1".into(),
            provider: "tenor".into(),
            title: "Test GIF".into(),
            share_url: "https://media.tenor.com/demo/test.gif".into(),
            page_url: "https://tenor.com/view/test".into(),
            preview_url: "https://media.tenor.com/demo/test.gif".into(),
            width: 320,
            height: 240,
            ..Default::default()
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let palette = Palette::from_theme_with_glass(&theme, look.glass_alpha);

        // No static highlight or caption on first result when not hovered or kb-selected.
        let idle = EmojiPickerModel {
            width: 640.0,
            height: 700.0,
            tab: EmojiTab::Gifs,
            has_kaomoji: true,
            category: 0,
            category_count: 0,
            searching: true,
            caption: String::new(),
            query: "test".into(),
            query_cursor: 4,
            query_anchor: 4,
            caret_visible: true,
            items: Vec::new(),
            fav_flags: Vec::new(),
            selected: 0,
            hover: None,
            scroll_offset: 0.0,
            current: None,
            current_is_fav: false,
            current_has_tones: false,
            footer_fav_hover: 0.0,
            footer_fav_press: 0.0,
            skin_tone: 0,
            last_copied_glyph: None,
            last_copied_label: "Link copied",
            gif: Some(GifTabModel {
                provider: GifProvider::Tenor,
                lane: GifLane::Search,
                loading: false,
                error: None,
                entries: vec![entry.clone()],
                previews: vec![None],
                fav_flags: vec![false],
                fav_progress: vec![0.5],
                fav_hover: vec![1.0],
                fav_press: vec![0.6],
                browse_tiles: Vec::new(),
                categories: Vec::new(),
                selected: 0,
                selected_active: false,
                scroll_offset: 0.0,
                gif_dir_label: "~/Pictures/GIFs".into(),
                shimmer_phase: 0.0,
                results_elapsed: GIF_REVEAL_TOTAL,
            }),
            motion: None,
            open_progress: 1.0,
        };
        let sc = emoji_picker_scene(&idle, &theme, &look);
        // Star icon on card carries continuous icon_fill = 0.5 (not wiped to 0.0).
        let card_star = sc
            .texts
            .iter()
            .find(|t| t.text == "star" && t.icon_fill.is_some_and(|f| (f - 0.5).abs() < 1e-4));
        assert!(card_star.is_some(), "star should carry icon_fill = 0.5");
        let star = card_star.unwrap();
        assert!(
            (star.color[0] - (1.0 + palette.primary[0]) * 0.5).abs() < 1e-3,
            "star color should lerp from white to primary"
        );
        // No overlay caption pill for unhovered, unselected first card.
        assert!(
            !sc.texts.iter().any(|t| t.text == "Test GIF" && t.size == 10.5),
            "first result must not show static hover caption"
        );

        // Staggered reveal increases over time and later cards trail earlier cards.
        let r0 = gif_card_reveal(0.10, 0);
        let r3 = gif_card_reveal(0.10, 3);
        assert!(r0 > r3);
        assert_eq!(gif_card_reveal(GIF_REVEAL_TOTAL, 10), 1.0);

        let mut motion = EmojiMotion::new();
        motion.sync_gif_results_sig(GifLane::Search, 12, "tenor:1", false);
        assert!(motion.is_animating());
        motion.set_gif_fav_target("tenor:1", true, false);
        assert!(motion.is_animating());
        motion.sync_star_interaction(Some("tenor:1"), Some("tenor:1"), false);
        assert!(motion.is_animating());
        for _ in 0..80 {
            motion.step(0.016);
        }
        assert!(!motion.is_animating());
        assert!((motion.fav_progress("tenor:1", true) - 1.0).abs() < 0.02);
        assert!((motion.star_hover_progress("tenor:1") - 1.0).abs() < 0.02);
        assert!((motion.star_press_progress("tenor:1") - 1.0).abs() < 0.02);
        motion.sync_star_interaction(None, None, false);
        for _ in 0..80 {
            motion.step(0.016);
        }
        assert!(!motion.is_animating());
        assert_eq!(motion.star_hover_progress("tenor:1"), 0.0);
        assert_eq!(motion.star_press_progress("tenor:1"), 0.0);
    }
}
