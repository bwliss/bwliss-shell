// SPDX-License-Identifier: MPL-2.0
//! Lively Material 3 Expressive unresponsive-window kill prompt.

use std::sync::Arc;
use std::time::Instant;

use bwliss_shell::icons::IconAsset;
use bwliss_shell::look::LookConfig;
use bwliss_shell::motion::Spring;
use bwliss_shell::theme::ThemePalette;

use crate::render::{
    icon_vcenter, text_vcenter, with_alpha, FontFamily, Rect, Rgba, Scene, TextAnchor,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnrHit {
    Wait,
    ForceQuit,
    Card,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnrPromptData {
    pub client_id: u64,
    pub pid: u32,
    pub elapsed_secs: u16,
    pub title: String,
    pub app_id: String,
    pub app_name: String,
    pub window_rect: Option<(f32, f32, f32, f32)>,
}

pub struct AnrCardState {
    pub open: bool,
    pub data: AnrPromptData,
    pub first_seen: Instant,
    pub focused: AnrHit,
    pub hover: Option<AnrHit>,
    pub pressed: Option<AnrHit>,
    pub open_spring: Spring,
    pub wait_hover: Spring,
    pub quit_hover: Spring,
    pub wait_press: Spring,
    pub quit_press: Spring,
    pub pulse_started: Instant,
    pub ripples: Vec<glint::render::MaterialRipple>,
    pub wait_rect: Rect,
    pub quit_rect: Rect,
    pub card_rect: Rect,
}

impl AnrCardState {
    fn new(data: AnrPromptData) -> Self {
        let now = Instant::now();
        Self {
            open: true,
            data,
            first_seen: now,
            focused: AnrHit::ForceQuit,
            hover: None,
            pressed: None,
            open_spring: Spring::styled(0.0, glint::motion::MotionRole::DefaultSpatial)
                .with_target(1.0),
            wait_hover: Spring::styled(0.0, glint::motion::MotionRole::FastSpatial)
                .with_target(0.0),
            quit_hover: Spring::styled(0.0, glint::motion::MotionRole::FastSpatial)
                .with_target(0.0),
            wait_press: Spring::styled(0.0, glint::motion::MotionRole::FastSpatial)
                .with_target(0.0),
            quit_press: Spring::styled(0.0, glint::motion::MotionRole::FastSpatial)
                .with_target(0.0),
            pulse_started: now,
            ripples: Vec::new(),
            wait_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            quit_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            card_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.open || self.open_spring.value > 0.004
    }

    pub fn animating(&self) -> bool {
        self.open
            || !self.open_spring.is_settled()
            || !self.wait_hover.is_settled()
            || !self.quit_hover.is_settled()
            || !self.wait_press.is_settled()
            || !self.quit_press.is_settled()
            || !self.ripples.is_empty()
    }

    pub fn step(&mut self, dt: f32) {
        self.open_spring.step(dt);
        self.wait_hover
            .retarget(if self.hover == Some(AnrHit::Wait) { 1.0 } else { 0.0 });
        self.quit_hover
            .retarget(if self.hover == Some(AnrHit::ForceQuit) { 1.0 } else { 0.0 });
        self.wait_press
            .retarget(if self.pressed == Some(AnrHit::Wait) { 1.0 } else { 0.0 });
        self.quit_press
            .retarget(if self.pressed == Some(AnrHit::ForceQuit) { 1.0 } else { 0.0 });
        self.wait_hover.step(dt);
        self.quit_hover.step(dt);
        self.wait_press.step(dt);
        self.quit_press.step(dt);
    }

    pub fn push_ripple(&mut self, bounds: Rect, point: (f32, f32), radius: f32) {
        self.ripples
            .push(glint::render::MaterialRipple::new(bounds, point, radius));
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<AnrHit> {
        if !self.open {
            return None;
        }
        if self.wait_rect.contains(x, y) {
            Some(AnrHit::Wait)
        } else if self.quit_rect.contains(x, y) {
            Some(AnrHit::ForceQuit)
        } else if self.card_rect.contains(x, y) {
            Some(AnrHit::Card)
        } else {
            None
        }
    }
}

#[derive(Default)]
pub struct AnrState {
    pub cards: Vec<AnrCardState>,
    pub pressed: Option<(u64, AnrHit)>,
}

impl AnrState {
    pub fn has_open(&self) -> bool {
        self.cards.iter().any(|c| c.open)
    }

    pub fn sync(&mut self, entries: Vec<AnrPromptData>) -> bool {
        let mut changed = false;
        let ids: Vec<u64> = entries.iter().map(|e| e.client_id).collect();
        for card in &mut self.cards {
            if !ids.contains(&card.data.client_id) && card.open {
                card.open = false;
                card.hover = None;
                card.pressed = None;
                card.open_spring.retarget(0.0);
                changed = true;
            }
        }
        for entry in entries {
            if let Some(card) = self
                .cards
                .iter_mut()
                .find(|c| c.data.client_id == entry.client_id)
            {
                let mut next = entry;
                if next.elapsed_secs == 0 {
                    next.elapsed_secs = card.first_seen.elapsed().as_secs().min(u16::MAX as u64) as u16;
                }
                if !card.open || card.data != next {
                    card.data = next;
                    card.open = true;
                    card.open_spring.retarget(1.0);
                    changed = true;
                }
            } else {
                self.cards.push(AnrCardState::new(entry));
                changed = true;
            }
        }
        changed
    }

    pub fn dismiss(&mut self, client_id: u64) {
        if let Some(card) = self.cards.iter_mut().find(|c| c.data.client_id == client_id) {
            card.open = false;
            card.hover = None;
            card.pressed = None;
            card.open_spring.retarget(0.0);
        }
        if self.pressed.is_some_and(|(id, _)| id == client_id) {
            self.pressed = None;
        }
    }

    pub fn is_visible(&self) -> bool {
        self.cards.iter().any(AnrCardState::is_visible)
    }

    pub fn animating(&self) -> bool {
        self.cards.iter().any(AnrCardState::animating)
    }

    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.05);
        for card in &mut self.cards {
            card.step(dt);
        }
        self.cards.retain(AnrCardState::is_visible);
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<(u64, AnrHit)> {
        self.cards
            .iter()
            .rev()
            .find_map(|card| card.hit_test(x, y).map(|hit| (card.data.client_id, hit)))
    }

    pub fn card_mut(&mut self, client_id: u64) -> Option<&mut AnrCardState> {
        self.cards.iter_mut().find(|c| c.data.client_id == client_id)
    }

    pub fn input_rects(&self) -> Vec<(i32, i32, i32, i32)> {
        self.cards
            .iter()
            .filter(|c| c.open && c.card_rect.w > 1.0 && c.card_rect.h > 1.0)
            .map(|c| {
                let x = c.card_rect.x.floor() as i32;
                let y = c.card_rect.y.floor() as i32;
                let w = (c.card_rect.right().ceil() as i32 - x).max(1);
                let h = (c.card_rect.bottom().ceil() as i32 - y).max(1);
                (x, y, w, h)
            })
            .collect()
    }
}

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha,
    ]
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub fn build_anr_scene<F>(
    state: &mut AnrState,
    width: f32,
    height: f32,
    palette: &ThemePalette,
    look: &LookConfig,
    mut icon_for: F,
) -> Scene
where
    F: FnMut(&AnrPromptData) -> Option<Arc<IconAsset>>,
{
    let mut scene = Scene::new([0.0; 4]);
    let s: f32 = look.ui_scale.clamp(0.75, 1.5);
    let err = rgba(palette.error, 1.0);
    let err_soft = rgba(palette.error_container, 1.0);
    let on_err = rgba(palette.on_error, 1.0);
    let on_err_soft = rgba(palette.on_error_container, 1.0);
    let surf_top = rgba(palette.surface_container_highest, 1.0);

    for card_state in &mut state.cards {
        let data = &card_state.data;
        let progress = card_state.open_spring.value.clamp(0.0, 1.12);
        let alpha = card_state.open_spring.value.clamp(0.0, 1.0);
        if alpha <= 0.002 {
            card_state.card_rect = Rect::new(0.0, 0.0, 0.0, 0.0);
            card_state.wait_rect = Rect::new(0.0, 0.0, 0.0, 0.0);
            card_state.quit_rect = Rect::new(0.0, 0.0, 0.0, 0.0);
            continue;
        }

        let max_card_w = match data.window_rect {
            Some((_, _, ww, _)) if ww > 200.0 => (ww - 24.0 * s).min(width - 24.0).max(260.0),
            _ => (width - 40.0).max(260.0),
        };
        let card_w = (360.0_f32 * s).min(max_card_w);
        let card_h = 228.0_f32 * s;
        let scale_anim = 0.88 + 0.12 * progress;
        let lift_y = (1.0 - alpha) * 18.0 * s;

        let (anchor_cx, anchor_cy) = match data.window_rect {
            Some((wx, wy, ww, wh)) if ww > 40.0 && wh > 40.0 => {
                (wx + ww * 0.5, wy + wh * 0.5)
            }
            _ => (width * 0.5, height * 0.5),
        };
        let margin = 12.0 * s;
        let max_x = (width - card_w - margin).max(margin);
        let max_y = (height - card_h - margin).max(margin);
        let card_x = (anchor_cx - card_w * 0.5).clamp(margin, max_x);
        let card_y = (anchor_cy - card_h * 0.5 + lift_y).clamp(margin, max_y);
        let card = Rect::new(card_x, card_y, card_w, card_h);
        card_state.card_rect = card;

        let card_rad = (24.0 * s).min(card_h * 0.25);

        let mut card_scene = Scene::new([0.0; 4]);
        let surf_hi = rgba(palette.surface_container_high, 0.96 * alpha);
        let on_surf = rgba(palette.on_surface, alpha);
        let on_var = rgba(palette.on_surface_variant, 0.9 * alpha);
        let outline = rgba(palette.outline_variant, 0.55 * alpha);

        card_scene.soft_shadow_round_rect(
            card.x,
            card.y + 8.0 * s,
            card.w,
            card.h,
            card_rad,
            20.0 * s,
            rgba(palette.shadow, 0.36 * alpha),
        );

        card_scene.round_rect(card.x, card.y, card.w, card.h, card_rad, surf_hi);
        if let Some(last) = card_scene.rects.last_mut() {
            last.border = Some((1.25 * s, with_alpha(err, 0.32 * alpha)));
        }

        let cx = card.cx();
        let badge_cy = card.y + 44.0 * s;
        let phase = card_state.pulse_started.elapsed().as_secs_f32();
        for ring in 0..2 {
            let t = ((phase * 0.65) + ring as f32 * 0.5).fract();
            let eased = 1.0 - (1.0 - t) * (1.0 - t);
            let r = (22.0 + eased * 22.0) * s;
            let ra = (1.0 - eased) * 0.24 * alpha;
            card_scene.circle(cx, badge_cy, r, with_alpha(err, ra));
        }

        let badge_s = 46.0 * s;
        let badge_r = 15.0 * s;
        card_scene.round_rect(
            cx - badge_s * 0.5,
            badge_cy - badge_s * 0.5,
            badge_s,
            badge_s,
            badge_r,
            with_alpha(err_soft, alpha),
        );
        if let Some(asset) = icon_for(data) {
            let ic = 28.0 * s;
            card_scene.image_rounded(
                cx - ic * 0.5,
                badge_cy - ic * 0.5,
                ic,
                ic,
                7.0 * s,
                asset,
                alpha,
            );
        } else {
            let gs = 26.0 * s;
            card_scene.text_anchored(
                cx,
                icon_vcenter(badge_cy, gs),
                "warning",
                gs,
                500,
                with_alpha(on_err_soft, alpha),
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }

        let chip_s = 18.0 * s;
        let chip_cx = cx + badge_s * 0.44;
        let chip_cy = badge_cy + badge_s * 0.34;
        card_scene.circle(chip_cx, chip_cy, chip_s * 0.58, surf_hi);
        card_scene.circle(chip_cx, chip_cy, chip_s * 0.46, with_alpha(err, alpha));
        let chip_icon = if (phase * 1.4).sin() >= 0.0 {
            "hourglass_top"
        } else {
            "hourglass_bottom"
        };
        card_scene.text_anchored(
            chip_cx,
            icon_vcenter(chip_cy, 11.0 * s),
            chip_icon,
            11.0 * s,
            500,
            with_alpha(on_err, alpha),
            FontFamily::Icons,
            TextAnchor::Center,
        );

        let title_str = format!("{} isn't responding", truncate_chars(&data.app_name, 22));
        let title_fs = 16.5 * s;
        card_scene.text_anchored(
            cx,
            text_vcenter(card.y + 92.0 * s, title_fs),
            &title_str,
            title_fs,
            700,
            on_surf,
            FontFamily::Display,
            TextAnchor::Center,
        );

        let sub_raw = if data.title.trim().is_empty() {
            "This window stopped answering the compositor.".to_owned()
        } else {
            truncate_chars(data.title.trim(), 40)
        };
        let sub_fs = 12.0 * s;
        card_scene.text_anchored(
            cx,
            text_vcenter(card.y + 115.0 * s, sub_fs),
            &sub_raw,
            sub_fs,
            400,
            on_var,
            FontFamily::Sans,
            TextAnchor::Center,
        );

        let pill_text = if data.pid > 0 {
            format!("PID {}  ·  frozen {}s", data.pid, data.elapsed_secs)
        } else {
            format!("frozen {}s", data.elapsed_secs)
        };
        let pill_w = 178.0 * s;
        let pill_h = 24.0 * s;
        let pill_x = cx - pill_w * 0.5;
        let pill_y = card.y + 132.0 * s;
        card_scene.round_rect(
            pill_x,
            pill_y,
            pill_w,
            pill_h,
            pill_h * 0.5,
            with_alpha(surf_top, 0.72 * alpha),
        );
        let dot_a = (0.45 + 0.55 * (phase * 3.0).sin().abs()) * alpha;
        card_scene.circle(
            pill_x + 13.0 * s,
            pill_y + pill_h * 0.5,
            3.2 * s,
            with_alpha(err, dot_a),
        );
        let meta_fs = 11.0 * s;
        card_scene.text_anchored(
            cx + 6.0 * s,
            text_vcenter(pill_y + pill_h * 0.5, meta_fs),
            &pill_text,
            meta_fs,
            500,
            on_var,
            FontFamily::Sans,
            TextAnchor::Center,
        );

        let pad = 18.0 * s;
        let gap = 10.0 * s;
        let btn_h = 40.0 * s;
        let btn_w = (card.w - pad * 2.0 - gap) * 0.5;
        let btn_y = card.bottom() - pad - btn_h;

        let wait_rect = Rect::new(card.x + pad, btn_y, btn_w, btn_h);
        let quit_rect = Rect::new(wait_rect.right() + gap, btn_y, btn_w, btn_h);
        card_state.wait_rect = wait_rect;
        card_state.quit_rect = quit_rect;

        let w_hov = card_state.wait_hover.value.clamp(0.0, 1.0);
        let w_prs = card_state.wait_press.value.clamp(0.0, 1.0);
        let w_rad = (btn_h * 0.5) - w_prs * 7.0 * s;
        let w_rect = Rect::new(
            wait_rect.x,
            wait_rect.y - w_hov * 1.5 * s + w_prs * 1.5 * s,
            wait_rect.w,
            wait_rect.h,
        );
        card_scene.round_rect(
            w_rect.x,
            w_rect.y,
            w_rect.w,
            w_rect.h,
            w_rad,
            with_alpha(surf_top, (0.78 + 0.16 * w_hov) * alpha),
        );
        if let Some(last) = card_scene.rects.last_mut() {
            last.border = Some((
                if card_state.focused == AnrHit::Wait {
                    2.0 * s
                } else {
                    1.0 * s
                },
                if card_state.focused == AnrHit::Wait {
                    rgba(palette.primary, 0.9 * alpha)
                } else {
                    outline
                },
            ));
        }
        let btn_fs = 13.0 * s;
        card_scene.text_anchored(
            w_rect.cx(),
            text_vcenter(w_rect.cy(), btn_fs),
            "Wait",
            btn_fs,
            600,
            on_surf,
            FontFamily::Display,
            TextAnchor::Center,
        );

        let q_hov = card_state.quit_hover.value.clamp(0.0, 1.0);
        let q_prs = card_state.quit_press.value.clamp(0.0, 1.0);
        let q_rad = (btn_h * 0.5) - q_prs * 7.0 * s;
        let q_rect = Rect::new(
            quit_rect.x,
            quit_rect.y - q_hov * 1.5 * s + q_prs * 1.5 * s,
            quit_rect.w,
            quit_rect.h,
        );
        card_scene.round_rect(
            q_rect.x,
            q_rect.y,
            q_rect.w,
            q_rect.h,
            q_rad,
            with_alpha(err, (0.92 + 0.08 * q_hov) * alpha),
        );
        if card_state.focused == AnrHit::ForceQuit {
            card_scene.rects.push(glint::render::RectItem {
                x: q_rect.x - 2.5 * s,
                y: q_rect.y - 2.5 * s,
                w: q_rect.w + 5.0 * s,
                h: q_rect.h + 5.0 * s,
                radii: [q_rad + 2.5 * s; 4],
                fill: [0.0; 4],
                border: Some((2.0 * s, with_alpha(err, 0.55 * alpha))),
                mask: glint::render::RectMask::None,
            });
        }
        card_scene.text_anchored(
            q_rect.cx(),
            text_vcenter(q_rect.cy(), btn_fs),
            "Force quit",
            btn_fs,
            700,
            with_alpha(on_err, alpha),
            FontFamily::Display,
            TextAnchor::Center,
        );

        let ripple_tint = with_alpha(on_surf, 0.9 * alpha);
        card_state
            .ripples
            .retain(|r| r.draw(&mut card_scene, ripple_tint, look));

        scene.append_scaled_transformed(
            &card_scene,
            (card.cx(), card.cy()),
            scale_anim,
            (0.0, 0.0),
            1.0,
        );
    }
    scene
}
