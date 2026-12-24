// SPDX-License-Identifier: LicenseRef-Unknown
//! Scene builder, spring tab transitions, and hit testing for the Emoji & GIF picker.

use super::*;
use crate::render::icon_vcenter;
use bwliss_shell::emoji::{
    EmojiDisplayItem, EmojiTab, EMOJI_GROUP_ICONS, KAOMOJI_GROUP_ICONS, SKIN_TONE_COLORS,
};
use bwliss_shell::gif::{
    GifCategory, GifEntry, GifLane, GifProvider, KLIPY_SETUP_HINT, TENOR_SETUP_HINT,
    TENOR_SHUTDOWN_NOTE,
};
use bwliss_shell::icons::IconAsset;

pub const EMOJI_PANEL_W: f32 = 540.0;
pub const EMOJI_PANEL_H: f32 = 620.0;
pub const EMOJI_COLS: usize = 10;
pub const KAOMOJI_COLS: usize = 2;
pub const EMOJI_CELL_H: f32 = 44.0;
pub const KAOMOJI_CELL_H: f32 = 40.0;
const EMOJI_PAD: f32 = 18.0;
const GIF_GAP: f32 = 8.0;
const BROWSE_CARD_H: f32 = 82.0;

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
    pub initialized: bool,
    pub last_tab: EmojiTab,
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

    pub fn step(&mut self, dt: f32) -> bool {
        let before = (
            self.tab_x.value,
            self.tab_w.value,
            self.cat_x.value,
            self.page_slide.value,
            self.page_fade.value,
        );
        self.tab_x.step(dt);
        self.tab_w.step(dt);
        self.cat_x.step(dt);
        self.page_slide.step(dt);
        self.page_fade.step(dt);
        let after = (
            self.tab_x.value,
            self.tab_w.value,
            self.cat_x.value,
            self.page_slide.value,
            self.page_fade.value,
        );
        let moving = !self.tab_x.is_settled()
            || !self.tab_w.is_settled()
            || !self.cat_x.is_settled()
            || !self.page_slide.is_settled()
            || !self.page_fade.is_settled();
        moving || before != after
    }

    #[must_use]
    pub fn is_animating(&self) -> bool {
        !self.tab_x.is_settled()
            || !self.tab_w.is_settled()
            || !self.cat_x.is_settled()
            || !self.page_slide.is_settled()
            || !self.page_fade.is_settled()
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
    pub has_key: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub entries: Vec<GifEntry>,
    pub previews: Vec<Option<Arc<IconAsset>>>,
    pub fav_flags: Vec<bool>,
    pub browse_tiles: Vec<GifBrowseTile>,
    pub categories: Vec<GifCategory>,
    pub selected: usize,
    pub scroll_offset: f32,
    pub gif_dir_label: String,
    pub shimmer_phase: f32,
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
    pub skin_tone: usize,
    pub last_copied_glyph: Option<String>,
    pub last_copied_label: &'static str,
    pub gif: Option<GifTabModel>,
    pub motion: Option<EmojiMotionSnapshot>,
}

#[derive(Clone, Copy, Debug)]
pub struct EmojiMotionSnapshot {
    pub tab_x: f32,
    pub tab_w: f32,
    pub cat_x: f32,
    pub page_slide: f32,
    pub page_fade: f32,
}

impl From<&EmojiMotion> for EmojiMotionSnapshot {
    fn from(m: &EmojiMotion) -> Self {
        Self {
            tab_x: m.tab_x.value,
            tab_w: m.tab_w.value,
            cat_x: m.cat_x.value,
            page_slide: m.page_slide.value,
            page_fade: m.page_fade.value.clamp(0.0, 1.0),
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
    pub footer: Rect,
    pub tone_dots: Vec<Rect>,
    pub fav_btn: Rect,
    pub max_scroll: f32,
    pub content_height: f32,
    pub gif_chips: Vec<(GifLane, Rect)>,
    pub gif_back: Option<Rect>,
    pub gif_banner: Option<Rect>,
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

fn gif_masonry_height(entry: &GifEntry, col_w: f32) -> f32 {
    (col_w * entry.aspect_ratio()).round().clamp(68.0, 196.0)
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

    let header_y = panel.y + EMOJI_PAD - 2.0;
    let header_h = 30.0;
    let close_size = 28.0;
    let close_btn = Rect {
        x: panel.right() - EMOJI_PAD - close_size,
        y: header_y + (header_h - close_size) * 0.5,
        w: close_size,
        h: close_size,
    };

    let mut tabs = Vec::new();
    let mut tx = panel.x + EMOJI_PAD;
    for tab in EmojiTab::visible_tabs(model.has_kaomoji) {
        let tw = full_text_width(tab.label(), 14.5, 0.0).ceil() + 18.0;
        tabs.push((
            tab,
            Rect {
                x: tx,
                y: header_y,
                w: tw,
                h: header_h,
            },
        ));
        tx += tw + 8.0;
    }

    let search_bar = Rect {
        x: panel.x + EMOJI_PAD,
        y: header_y + header_h + 10.0,
        w: pw - EMOJI_PAD * 2.0,
        h: 38.0,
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
        let rail_avail_w = pw - (EMOJI_PAD - 4.0) * 2.0;
        let rail_step = (rail_avail_w / cat_count as f32).min(40.0);
        for i in 0..cat_count {
            rail_items.push(Rect {
                x: panel.x + EMOJI_PAD - 4.0 + i as f32 * rail_step,
                y: rail_y,
                w: rail_step,
                h: rail_h,
            });
        }
    }

    let caption_y = rail_y + rail_h + 10.0;
    let footer_h = 54.0;
    let footer = Rect {
        x: panel.x + EMOJI_PAD,
        y: panel.bottom() - EMOJI_PAD - footer_h + 6.0,
        w: pw - EMOJI_PAD * 2.0,
        h: footer_h,
    };

    let mut gif_chips = Vec::new();
    let mut gif_back = None;
    let mut gif_banner = None;
    let mut gif_retry = None;
    let mut gif_browse_rects = Vec::new();
    let mut gif_cards = Vec::new();

    let (grid, cols, cell_w, cell_h, content_height, max_scroll) = if let Some(gif) = &model.gif {
        let mut cx = panel.x + EMOJI_PAD;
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
            let cw = full_text_width(lane.label(), 11.5, 0.0).ceil() + 20.0;
            if cx + cw > panel.right() - EMOJI_PAD + 2.0 {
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
            cx += cw + 6.0;
        }

        let mut top = rail_y + rail_h + 8.0;
        let need_banner = gif.provider == GifProvider::Tenor || !gif.has_key;
        if need_banner {
            let banner_h = if gif.provider == GifProvider::Tenor && !gif.has_key {
                56.0
            } else {
                44.0
            };
            gif_banner = Some(Rect {
                x: panel.x + EMOJI_PAD,
                y: top,
                w: pw - EMOJI_PAD * 2.0,
                h: banner_h,
            });
            top += banner_h + 8.0;
        }

        let grid_bottom = footer.y - 10.0;
        let grid_x = panel.x + EMOJI_PAD;
        let grid_w = (pw - EMOJI_PAD * 2.0).max(120.0);
        let grid = Rect {
            x: grid_x,
            y: top,
            w: grid_w,
            h: (grid_bottom - top).max(80.0),
        };

        let col_w = ((grid.w - GIF_GAP) * 0.5).floor().max(60.0);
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
                gif_browse_rects.push(r);
            }
        } else if gif.error.is_some() && gif.entries.is_empty() {
            let rw = 104.0;
            let rh = 34.0;
            gif_retry = Some(Rect {
                x: grid.cx() - rw * 0.5,
                y: grid.cy() + 26.0,
                w: rw,
                h: rh,
            });
        } else {
            let mut col_y = [0.0f32, 0.0f32];
            for (idx, entry) in gif.entries.iter().enumerate() {
                let c = if col_y[0] <= col_y[1] { 0 } else { 1 };
                let h = gif_masonry_height(entry, col_w);
                let rect = Rect {
                    x: grid.x + c as f32 * (col_w + GIF_GAP),
                    y: grid.y + col_y[c],
                    w: col_w,
                    h,
                };
                let fav_rect = Rect {
                    x: rect.right() - 28.0,
                    y: rect.y + 4.0,
                    w: 24.0,
                    h: 24.0,
                };
                gif_cards.push(GifCardPlacement {
                    index: idx,
                    rect,
                    fav_rect,
                });
                col_y[c] += h + GIF_GAP;
            }
            total_h = col_y[0].max(col_y[1]).saturating_sub_f32(GIF_GAP);
        }

        let max_scroll = (total_h - grid.h).max(0.0);
        (grid, 2, col_w, BROWSE_CARD_H, total_h, max_scroll)
    } else {
        let grid_top = caption_y + 22.0;
        let grid_bottom = footer.y - 10.0;
        let grid_x = panel.x + EMOJI_PAD - 2.0;
        let grid_w = pw - (EMOJI_PAD - 2.0) * 2.0 - 10.0;
        let (cols, cell_h) = match model.tab {
            EmojiTab::Kaomoji => (KAOMOJI_COLS, KAOMOJI_CELL_H),
            _ => (EMOJI_COLS, EMOJI_CELL_H),
        };
        let raw_grid_h = (grid_bottom - grid_top).max(cell_h);
        let grid_h = (raw_grid_h / cell_h).floor().max(1.0) * cell_h;
        let grid = Rect {
            x: grid_x,
            y: grid_top,
            w: grid_w.max(80.0),
            h: grid_h,
        };
        let cell_w = (grid.w / cols as f32).max(24.0);
        let rows = (model.items.len() + cols - 1) / cols;
        let content_height = rows as f32 * cell_h;
        let max_scroll = (content_height - grid.h).max(0.0);
        (grid, cols, cell_w, cell_h, content_height, max_scroll)
    };

    let fav_btn = Rect {
        x: footer.right() - 32.0,
        y: footer.cy() - 16.0,
        w: 32.0,
        h: 32.0,
    };

    let mut tone_dots = Vec::new();
    if model.tab == EmojiTab::Emoji {
        let dot_slot = 18.0;
        let total_w = SKIN_TONE_COLORS.len() as f32 * dot_slot;
        let start_x = fav_btn.x - 10.0 - total_w;
        for i in 0..SKIN_TONE_COLORS.len() {
            tone_dots.push(Rect {
                x: start_x + i as f32 * dot_slot,
                y: footer.cy() - 10.0,
                w: dot_slot,
                h: 20.0,
            });
        }
    }

    EmojiPickerLayout {
        panel,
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
        gif_banner,
        gif_retry,
        gif_browse_rects,
        gif_cards,
    }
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
        if layout.fav_btn.contains(x, y) && gif.lane != GifLane::Browse && !gif.entries.is_empty() {
            return EmojiHit::FavToggle;
        }
        return EmojiHit::Panel;
    }

    for (idx, rect) in layout.rail_items.iter().enumerate() {
        if rect.contains(x, y) {
            return EmojiHit::Category(idx);
        }
    }
    if layout.fav_btn.contains(x, y) && model.current.is_some() {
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

    // Subtle modal scrim keeps focus on the floating picker over bright desktops.
    scene.rect(
        0.0,
        0.0,
        model.width,
        model.height,
        with_alpha([0.0, 0.0, 0.0, 1.0], 0.24),
    );
    scene.soft_shadow_round_rect(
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
    scene.outlined_round_rect(
        panel.x,
        panel.y,
        panel.w,
        panel.h,
        radius,
        1.0,
        panel_fill,
        with_alpha(palette.outline_variant, 0.55),
    );

    // Animated sliding tab indicator pill (matches Configure System nav rail).
    let active_tab_rect = layout.tab_rect(model.tab);
    let (ind_x, ind_w, slide_dx, content_alpha) = match model.motion {
        Some(m) => (m.tab_x, m.tab_w.max(24.0), m.page_slide, m.page_fade),
        None => (active_tab_rect.x, active_tab_rect.w, 0.0, 1.0),
    };
    scene.round_rect(
        ind_x,
        active_tab_rect.y + 1.0,
        ind_w,
        active_tab_rect.h - 2.0,
        (active_tab_rect.h - 2.0) * 0.5,
        with_alpha(palette.primary, 0.16),
    );
    scene.round_rect(
        ind_x + 10.0,
        active_tab_rect.bottom() - 2.5,
        (ind_w - 20.0).max(12.0),
        2.5,
        1.25,
        palette.primary,
    );

    for &(tab, rect) in &layout.tabs {
        let selected = model.tab == tab;
        let hovered = model.hover == Some(EmojiHit::Tab(tab));
        let alpha = if selected {
            1.0
        } else if hovered {
            0.9
        } else {
            0.62
        };
        scene.text_anchored(
            rect.cx(),
            text_vcenter(rect.cy() - 1.0, 14.0),
            tab.label(),
            14.0,
            if selected { 700 } else { 600 },
            with_alpha(
                if selected {
                    palette.on_surface
                } else {
                    palette.on_surface_variant
                },
                alpha,
            ),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    if model.last_copied_glyph.is_some() {
        let label = model.last_copied_label;
        let pill_w = full_text_width(label, 11.0, 0.0).ceil() + 20.0;
        let pill_h = 22.0;
        let pill_x = layout.close_btn.x - 10.0 - pill_w;
        let pill_y = layout.close_btn.cy() - pill_h * 0.5;
        scene.round_rect(
            pill_x,
            pill_y,
            pill_w,
            pill_h,
            pill_h * 0.5,
            with_alpha(palette.primary, 0.22),
        );
        scene.text_anchored(
            pill_x + pill_w * 0.5,
            text_vcenter(pill_y + pill_h * 0.5, 11.0),
            label,
            11.0,
            700,
            palette.primary,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    let close_hover = model.hover == Some(EmojiHit::Close);
    if close_hover {
        scene.round_rect(
            layout.close_btn.x,
            layout.close_btn.y,
            layout.close_btn.w,
            layout.close_btn.h,
            layout.close_btn.h * 0.5,
            with_alpha(palette.on_surface, 0.1),
        );
    }
    scene.text_anchored(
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

    // Search bar pill.
    let sb = layout.search_bar;
    scene.outlined_round_rect(
        sb.x,
        sb.y,
        sb.w,
        sb.h,
        sb.h * 0.5,
        1.0,
        palette.container_high,
        with_alpha(palette.primary, 0.35),
    );
    scene.text_anchored(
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
        EmojiTab::Tenor => "Search Tenor GIFs…",
        EmojiTab::Klipy => "Search Klipy GIFs…",
    };
    paint_inline_text_edit(
        &mut scene,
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
            scene.round_rect(
                clear.x,
                clear.y,
                clear.w,
                clear.h,
                clear.h * 0.5,
                with_alpha(palette.on_surface, 0.1),
            );
        }
        scene.text_anchored(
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

    // Build page body into a sub-scene so tab switches glide/crossfade like Configure System.
    let mut body = Scene::default();
    if let Some(gif) = &model.gif {
        paint_gif_tab(&mut body, model, gif, &layout, &palette);
    } else {
        paint_emoji_or_kaomoji_tab(&mut body, model, &layout, &palette);
    }

    let body_clip = Rect {
        x: panel.x + 2.0,
        y: sb.bottom() + 2.0,
        w: panel.w - 4.0,
        h: (layout.footer.y - 6.0) - (sb.bottom() + 2.0),
    };
    let body = body.with_clip(body_clip);
    scene.append_transformed(&body, (slide_dx, 0.0), content_alpha);

    // Footer divider.
    scene.round_rect(
        panel.x + EMOJI_PAD,
        layout.footer.y - 5.0,
        panel.w - EMOJI_PAD * 2.0,
        1.0,
        0.5,
        with_alpha(palette.outline_variant, 0.38),
    );

    if let Some(gif) = &model.gif {
        paint_gif_footer(&mut scene, model, gif, &layout, &palette);
    } else {
        paint_emoji_footer(&mut scene, model, &layout, &palette);
    }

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
        layout.panel.x + EMOJI_PAD + 2.0,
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
        paint_scrollbar(scene, layout, scroll, palette);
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
        let fill = if active {
            with_alpha(palette.primary, 0.22)
        } else if hovered {
            with_alpha(palette.on_surface, 0.08)
        } else {
            palette.container_high
        };
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            rect.h * 0.5,
            1.0,
            fill,
            if active {
                with_alpha(palette.primary, 0.55)
            } else {
                with_alpha(palette.outline_variant, 0.35)
            },
        );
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

    // Honest provider status / auth banner (never fabricates keys).
    if let Some(banner) = layout.gif_banner {
        let is_tenor = gif.provider == GifProvider::Tenor;
        let bg = if is_tenor {
            with_alpha(palette.error, 0.12)
        } else {
            palette.container_high
        };
        let border = if is_tenor {
            with_alpha(palette.error, 0.38)
        } else {
            with_alpha(palette.primary, 0.32)
        };
        scene.outlined_round_rect(
            banner.x, banner.y, banner.w, banner.h, SHAPE_S, 1.0, bg, border,
        );
        scene.text_anchored(
            banner.x + 18.0,
            icon_vcenter(banner.cy(), 17.0),
            if is_tenor { "warning" } else { "key" },
            17.0,
            600,
            if is_tenor {
                palette.error
            } else {
                palette.primary
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
        let text_x = banner.x + 34.0;
        let text_w = (banner.right() - text_x - 10.0).max(60.0);
        if is_tenor {
            let line1 = fit_inline_text(TENOR_SHUTDOWN_NOTE, text_w, 10.5);
            scene.text(
                text_x,
                text_vcenter(
                    if gif.has_key {
                        banner.cy()
                    } else {
                        banner.cy() - 8.0
                    },
                    10.5,
                ),
                &line1,
                10.5,
                600,
                palette.on_surface,
                FontFamily::Sans,
            );
            if !gif.has_key {
                let line2 = fit_inline_text(TENOR_SETUP_HINT, text_w, 10.0);
                scene.text(
                    text_x,
                    text_vcenter(banner.cy() + 9.0, 10.0),
                    &line2,
                    10.0,
                    500,
                    palette.on_surface_variant,
                    FontFamily::Sans,
                );
            }
        } else {
            let line1 = fit_inline_text(
                &format!(
                    "{} API key not configured — Browse Local, Favourites & Recents below",
                    gif.provider.label()
                ),
                text_w,
                11.0,
            );
            let line2 = fit_inline_text(KLIPY_SETUP_HINT, text_w, 9.8);
            scene.text(
                text_x,
                text_vcenter(banner.cy() - 7.0, 11.0),
                &line1,
                11.0,
                700,
                palette.on_surface,
                FontFamily::Sans,
            );
            scene.text(
                text_x,
                text_vcenter(banner.cy() + 8.0, 9.8),
                &line2,
                9.8,
                500,
                palette.on_surface_variant,
                FontFamily::Sans,
            );
        }
    }

    let scroll = gif.scroll_offset.clamp(0.0, layout.max_scroll);

    if gif.lane == GifLane::Browse {
        for (idx, tile) in gif.browse_tiles.iter().enumerate() {
            let Some(base_rect) = layout.gif_browse_rects.get(idx) else {
                continue;
            };
            let rect = Rect {
                x: base_rect.x,
                y: base_rect.y - scroll,
                w: base_rect.w,
                h: base_rect.h,
            };
            if rect.bottom() < layout.grid.y - 2.0 || rect.y > layout.grid.bottom() + 2.0 {
                continue;
            }
            let hovered = model.hover == Some(EmojiHit::GifBrowseTile(idx));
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
                    rect.cx(),
                    icon_vcenter(rect.cy() - 12.0, 20.0),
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
            let label = fit_inline_text(&tile.label, rect.w - 20.0, 13.0);
            scene.text_anchored(
                rect.cx(),
                text_vcenter(
                    if tile.preview.is_some() {
                        rect.cy() - 6.0
                    } else {
                        rect.cy() + 10.0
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
                    rect.cx(),
                    text_vcenter(
                        if tile.preview.is_some() {
                            rect.cy() + 12.0
                        } else {
                            rect.cy() + 26.0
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
            paint_scrollbar(scene, layout, scroll, palette);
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
            GifLane::Search if !gif.has_key => {
                ("key", "Configure an API key to search online GIFs")
            }
            GifLane::Trending if !gif.has_key => {
                ("key", "Configure an API key to load trending GIFs")
            }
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

    // 2-column masonry waterfall of GIF cards.
    for card in &layout.gif_cards {
        let rect = Rect {
            x: card.rect.x,
            y: card.rect.y - scroll,
            w: card.rect.w,
            h: card.rect.h,
        };
        if rect.bottom() < layout.grid.y - 2.0 || rect.y > layout.grid.bottom() + 2.0 {
            continue;
        }
        let entry = &gif.entries[card.index];
        let selected = gif.selected == card.index;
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
                palette.primary
            } else if selected {
                with_alpha(palette.primary, 0.85)
            } else {
                with_alpha(palette.primary, 0.45)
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
            palette.container_high,
        );

        if let Some(Some(asset)) = gif.previews.get(card.index) {
            scene.image_rounded(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                SHAPE_S,
                Arc::clone(asset),
                1.0,
            );
            scene.cover_crop_last_image();
            if hovered || copied {
                let tint = if copied {
                    palette.primary
                } else {
                    [0.0, 0.0, 0.0, 1.0]
                };
                scene.tint_last_image(tint, if copied { 0.28 } else { 0.22 }, false);
            }
        } else {
            scene.text_anchored(
                rect.cx(),
                icon_vcenter(rect.cy(), 22.0),
                "gif",
                22.0,
                500,
                with_alpha(palette.on_surface_variant, 0.55),
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }

        // Star icon draws in text pass (after images), so it stays crisp on top.
        if is_fav || hovered || selected {
            let fav_rect = Rect {
                x: card.fav_rect.x,
                y: card.fav_rect.y - scroll,
                w: card.fav_rect.w,
                h: card.fav_rect.h,
            };
            scene.icon_fill(if is_fav { 1.0 } else { 0.0 });
            scene.text_anchored(
                fav_rect.cx(),
                icon_vcenter(fav_rect.cy(), 17.0),
                "star",
                17.0,
                600,
                if is_fav {
                    palette.primary
                } else {
                    [1.0, 1.0, 1.0, 0.9]
                },
                FontFamily::Icons,
                TextAnchor::Center,
            );
            scene.icon_fill(0.0);
        }

        // Title overlay caption on hover/selection.
        if hovered || selected {
            let title = fit_inline_text(&entry.title, rect.w - 16.0, 10.5);
            scene.text(
                rect.x + 8.0,
                text_vcenter(rect.bottom() - 12.0, 10.5),
                &title,
                10.5,
                700,
                [1.0, 1.0, 1.0, 0.95],
                FontFamily::Sans,
            );
        }
    }

    if layout.max_scroll > 0.5 {
        paint_scrollbar(scene, layout, scroll, palette);
    }
}

fn paint_scrollbar(scene: &mut Scene, layout: &EmojiPickerLayout, scroll: f32, palette: &Palette) {
    let track_x = layout.grid.right() + 4.0;
    let track_h = layout.grid.h;
    let ratio = (layout.grid.h / layout.content_height.max(1.0)).clamp(0.08, 1.0);
    let thumb_h = (track_h * ratio).max(24.0);
    let progress = (scroll / layout.max_scroll).clamp(0.0, 1.0);
    let thumb_y = layout.grid.y + (track_h - thumb_h) * progress;
    scene.round_rect(
        track_x,
        thumb_y,
        5.0,
        thumb_h,
        2.5,
        with_alpha(palette.on_surface_variant, 0.34),
    );
}

fn paint_gif_footer(
    scene: &mut Scene,
    model: &EmojiPickerModel,
    gif: &GifTabModel,
    layout: &EmojiPickerLayout,
    palette: &Palette,
) {
    let footer = layout.footer;
    let selected_entry = if gif.lane == GifLane::Browse {
        None
    } else {
        gif.entries.get(gif.selected)
    };
    if let Some(entry) = selected_entry {
        let badge = entry.provider_badge();
        let badge_w = full_text_width(badge, 9.5, 0.0).ceil() + 14.0;
        scene.round_rect(
            footer.x,
            footer.cy() - 18.0,
            badge_w,
            18.0,
            9.0,
            with_alpha(palette.primary, 0.2),
        );
        scene.text_anchored(
            footer.x + badge_w * 0.5,
            text_vcenter(footer.cy() - 9.0, 9.5),
            badge,
            9.5,
            700,
            palette.primary,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        let title_x = footer.x + badge_w + 8.0;
        let meta_w = (layout.fav_btn.x - 10.0 - title_x).max(60.0);
        let title = fit_inline_text(&entry.title, meta_w, 12.0);
        scene.text(
            title_x,
            text_vcenter(footer.cy() - 9.0, 12.0),
            &title,
            12.0,
            700,
            palette.on_surface,
            FontFamily::Sans,
        );
        let action_hint = if entry.is_local() {
            "local file · Enter to copy GIF".to_owned()
        } else {
            format!("{} · Enter to copy shareable link", entry.share_domain())
        };
        let sub_w = (layout.fav_btn.x - 10.0 - footer.x).max(60.0);
        let sub = fit_inline_text(&action_hint, sub_w, 10.5);
        scene.text(
            footer.x,
            text_vcenter(footer.cy() + 10.0, 10.5),
            &sub,
            10.5,
            500,
            with_alpha(palette.on_surface_variant, 0.82),
            FontFamily::Sans,
        );

        let is_fav = gif.fav_flags.get(gif.selected).copied().unwrap_or(false);
        let fav_hover = model.hover == Some(EmojiHit::FavToggle);
        if fav_hover {
            scene.round_rect(
                layout.fav_btn.x,
                layout.fav_btn.y,
                layout.fav_btn.w,
                layout.fav_btn.h,
                layout.fav_btn.h * 0.5,
                with_alpha(palette.on_surface, 0.1),
            );
        }
        scene.icon_fill(if is_fav { 1.0 } else { 0.0 });
        scene.text_anchored(
            layout.fav_btn.cx(),
            icon_vcenter(layout.fav_btn.cy(), 20.0),
            "star",
            20.0,
            if is_fav { 700 } else { 400 },
            if is_fav {
                palette.primary
            } else {
                palette.on_surface_variant
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.icon_fill(0.0);
    } else {
        let hint = format!(
            "{} · Tab switches tabs · Enter selects · Esc closes",
            gif.provider.label()
        );
        scene.text(
            footer.x,
            text_vcenter(footer.cy(), 11.5),
            &hint,
            11.5,
            600,
            palette.on_surface_variant,
            FontFamily::Sans,
        );
    }
}

fn paint_emoji_footer(
    scene: &mut Scene,
    model: &EmojiPickerModel,
    layout: &EmojiPickerLayout,
    palette: &Palette,
) {
    let footer = layout.footer;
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
        let fav_hover = model.hover == Some(EmojiHit::FavToggle);
        if fav_hover {
            scene.round_rect(
                layout.fav_btn.x,
                layout.fav_btn.y,
                layout.fav_btn.w,
                layout.fav_btn.h,
                layout.fav_btn.h * 0.5,
                with_alpha(palette.on_surface, 0.1),
            );
        }
        scene.icon_fill(if model.current_is_fav { 1.0 } else { 0.0 });
        scene.text_anchored(
            layout.fav_btn.cx(),
            icon_vcenter(layout.fav_btn.cy(), 20.0),
            "star",
            20.0,
            if model.current_is_fav { 700 } else { 400 },
            if model.current_is_fav {
                palette.primary
            } else {
                palette.on_surface_variant
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.icon_fill(0.0);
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
            skin_tone: 0,
            last_copied_glyph: None,
            last_copied_label: "Copied",
            gif: None,
            motion: None,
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
        // Separate Tenor and Klipy tabs exist and are clickable.
        let tenor_r = layout.tab_rect(EmojiTab::Tenor);
        let klipy_r = layout.tab_rect(EmojiTab::Klipy);
        assert_eq!(
            emoji_picker_hit(&model, tenor_r.cx(), tenor_r.cy()),
            EmojiHit::Tab(EmojiTab::Tenor)
        );
        assert_eq!(
            emoji_picker_hit(&model, klipy_r.cx(), klipy_r.cy()),
            EmojiHit::Tab(EmojiTab::Klipy)
        );
        assert_ne!(tenor_r.x, klipy_r.x);
        assert!(layout.grid.bottom() <= layout.footer.y - 10.0);
        let scene = emoji_picker_scene(&model, &ThemePalette::default(), &LookConfig::default());
        assert!(!scene.texts.is_empty());
        assert!(!scene.rects.is_empty());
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
        motion.sync_targets(EmojiTab::Klipy, r1, Some(50.0), 0, 3, false);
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
            skin_tone: 0,
            last_copied_glyph: None,
            last_copied_label: "Copied",
            gif: None,
            motion: None,
            items,
        };
        let scene = emoji_picker_scene(&model, &ThemePalette::default(), &LookConfig::default());
        assert!(scene.texts.iter().any(|t| t.text == "😭"));
        assert!(scene.texts.iter().any(|t| t.text == ":sob:"));

        if let Ok(out_dir) = std::env::var("BWLISS_EMOJI_CAPTURE_DIR") {
            let out_dir = std::path::PathBuf::from(out_dir);
            std::fs::create_dir_all(&out_dir).expect("create capture dir");
            let mut renderer = crate::render::Renderer::new().expect("vulkan renderer");

            // 1. Klipy Browse tab (no key — honest setup banner + lanes)
            let klipy_browse = EmojiPickerModel {
                width: 640.0,
                height: 700.0,
                tab: EmojiTab::Klipy,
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
                skin_tone: 0,
                last_copied_glyph: None,
                last_copied_label: "Link copied",
                gif: Some(GifTabModel {
                    provider: GifProvider::Klipy,
                    lane: GifLane::Browse,
                    has_key: false,
                    loading: false,
                    error: None,
                    entries: Vec::new(),
                    previews: Vec::new(),
                    fav_flags: Vec::new(),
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
                            count: Some(0),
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
                    scroll_offset: 0.0,
                    gif_dir_label: "~/Pictures/GIFs".into(),
                    shimmer_phase: 0.0,
                }),
                motion: None,
            };
            let sc = emoji_picker_scene(
                &klipy_browse,
                &ThemePalette::default(),
                &LookConfig::default(),
            );
            renderer
                .render_to_image(&sc, 640, 700)
                .expect("klipy")
                .save_png(out_dir.join("gif-klipy-browse.png"))
                .expect("save");

            // 2. Tenor Browse tab (shutdown notice + honest legacy key note)
            let mut tenor_browse = klipy_browse.clone();
            tenor_browse.tab = EmojiTab::Tenor;
            if let Some(g) = tenor_browse.gif.as_mut() {
                g.provider = GifProvider::Tenor;
            }
            let sc = emoji_picker_scene(
                &tenor_browse,
                &ThemePalette::default(),
                &LookConfig::default(),
            );
            renderer
                .render_to_image(&sc, 640, 700)
                .expect("tenor")
                .save_png(out_dir.join("gif-tenor-browse.png"))
                .expect("save");

            // 3. Klipy Search results masonry wall (synthetic decoded frames showing real aspect-ratio cards + Link copied badge)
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
                    provider: "klipy".into(),
                    title: "Cat Jamming".into(),
                    share_url: "https://static.klipy.com/ii/demo/cat-jam.gif".into(),
                    page_url: "https://klipy.com/gifs/cat-jam".into(),
                    preview_url: "https://static.klipy.com/ii/demo/cat-jam-sm.gif".into(),
                    width: 480,
                    height: 320,
                    slug: "cat-jam".into(),
                    ..Default::default()
                },
                GifEntry {
                    id: "2".into(),
                    provider: "klipy".into(),
                    title: "Big Celebrate".into(),
                    share_url: "https://static.klipy.com/ii/demo/party.gif".into(),
                    page_url: "https://klipy.com/gifs/party".into(),
                    preview_url: "https://static.klipy.com/ii/demo/party-sm.gif".into(),
                    width: 300,
                    height: 360,
                    slug: "party".into(),
                    ..Default::default()
                },
                GifEntry {
                    id: "3".into(),
                    provider: "klipy".into(),
                    title: "Approved Thumbs Up".into(),
                    share_url: "https://static.klipy.com/ii/demo/ok.gif".into(),
                    page_url: "https://klipy.com/gifs/ok".into(),
                    preview_url: "https://static.klipy.com/ii/demo/ok-sm.gif".into(),
                    width: 400,
                    height: 240,
                    slug: "ok".into(),
                    ..Default::default()
                },
                GifEntry {
                    id: "4".into(),
                    provider: "klipy".into(),
                    title: "Mind Blown".into(),
                    share_url: "https://static.klipy.com/ii/demo/boom.gif".into(),
                    page_url: "https://klipy.com/gifs/boom".into(),
                    preview_url: "https://static.klipy.com/ii/demo/boom-sm.gif".into(),
                    width: 360,
                    height: 360,
                    slug: "boom".into(),
                    ..Default::default()
                },
            ];
            let klipy_results = EmojiPickerModel {
                width: 640.0,
                height: 700.0,
                tab: EmojiTab::Klipy,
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
                skin_tone: 0,
                last_copied_glyph: Some("https://static.klipy.com/ii/demo/cat-jam.gif".into()),
                last_copied_label: "Link copied",
                gif: Some(GifTabModel {
                    provider: GifProvider::Klipy,
                    lane: GifLane::Search,
                    has_key: true,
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
                    browse_tiles: Vec::new(),
                    categories: Vec::new(),
                    selected: 0,
                    scroll_offset: 0.0,
                    gif_dir_label: "~/Pictures/GIFs".into(),
                    shimmer_phase: 0.0,
                }),
                motion: None,
            };
            let sc = emoji_picker_scene(
                &klipy_results,
                &ThemePalette::default(),
                &LookConfig::default(),
            );
            renderer
                .render_to_image(&sc, 640, 700)
                .expect("results")
                .save_png(out_dir.join("gif-klipy-results-demo.png"))
                .expect("save");
        }
    }
}
