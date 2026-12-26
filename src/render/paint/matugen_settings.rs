// SPDX-License-Identifier: MPL-2.0
//! Matugen tab under Appearance: installs and runs Bwliss's own Shell & KitWM
//! templates without touching the user's existing Matugen templates.

use bwliss_shell::matugen::{self, MATUGEN_SCHEMES};
use bwliss_shell::typography::TypeRole;

use super::{
    Palette, Rect, Scene, SettingsAnim, SettingsHit, SettingsLayout, SettingsModel,
};
use crate::render::{icon_vcenter, with_alpha, FontFamily, TextAnchor};

fn status_row_y(base: f32, idx: usize) -> f32 {
    base + idx as f32 * 44.0
}

#[allow(dead_code)]
pub fn content_height(layout: &SettingsLayout) -> f32 {
    let top = layout.pane.y + 104.0;
    top + 160.0 + 18.0 + 210.0 + 18.0 + 166.0 + 18.0 + 180.0 + 48.0
}

pub fn hit(model: &SettingsModel, layout: &SettingsLayout, x: f32, y: f32) -> Option<SettingsHit> {
    let top = layout.pane.y + 104.0;
    let cx = layout.content_x;
    let cw = layout.content_w;

    // Action buttons inside the Templates card (y = top + 178..top + 250)
    let act_top = top + 178.0;
    let btn_y = act_top + 74.0;
    let btn_h = 40.0;
    let install_w = 248.0_f32.min((cw - 56.0) * 0.52);
    let regen_w = 216.0_f32.min((cw - 56.0) * 0.44);
    let install_rect = Rect::new(cx + 22.0, btn_y, install_w, btn_h);
    if install_rect.contains(x, y) {
        return Some(SettingsHit::MatugenInstall);
    }
    let regen_rect = Rect::new(install_rect.right() + 12.0, btn_y, regen_w, btn_h);
    if regen_rect.contains(x, y) {
        return Some(SettingsHit::MatugenRegenerate);
    }

    // Scheme chips card (y = top + 178 + 140 = top + 318)
    let scheme_top = act_top + 142.0;
    let cols = if cw >= 620.0 { 3 } else { 2 };
    let gap = 10.0;
    let chip_w = ((cw - 44.0) - gap * (cols as f32 - 1.0)) / cols as f32;
    let chip_h = 38.0;
    for (idx, &(value, _label)) in MATUGEN_SCHEMES.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let rect = Rect::new(
            cx + 22.0 + col as f32 * (chip_w + gap),
            scheme_top + 56.0 + row as f32 * (chip_h + gap),
            chip_w,
            chip_h,
        );
        if rect.contains(x, y) {
            return Some(SettingsHit::PrefChoice("matugenScheme", value));
        }
    }

    // Mode + Contrast + Source index card
    let rows = MATUGEN_SCHEMES.len().div_ceil(cols);
    let tune_top = scheme_top + 68.0 + rows as f32 * (chip_h + gap) + 18.0;
    // Mode chips
    let mode_y = tune_top + 54.0;
    let mode_w = 88.0;
    for (idx, value) in ["dark", "light", "auto"].into_iter().enumerate() {
        let r = Rect::new(cx + cw - 22.0 - (3 - idx) as f32 * (mode_w + 6.0) + 6.0, mode_y, mode_w, 34.0);
        if r.contains(x, y) {
            return Some(SettingsHit::PrefChoice("colorMode", value));
        }
    }
    // Source color index chips (0..4)
    let src_y = tune_top + 114.0;
    let idx_w = 48.0;
    for i in 0..4 {
        let r = Rect::new(cx + cw - 22.0 - (4 - i) as f32 * (idx_w + 6.0) + 6.0, src_y, idx_w, 34.0);
        if r.contains(x, y) {
            return Some(SettingsHit::PrefValue("matugenSourceIndex", i as f32));
        }
    }
    // Contrast choices (-0.4, 0.0, 0.3, 0.6, 1.0)
    let con_y = tune_top + 170.0;
    let con_vals = [-0.4_f32, 0.0, 0.3, 0.6, 1.0];
    let con_w = 54.0;
    for (i, &val) in con_vals.iter().enumerate() {
        let r = Rect::new(cx + cw - 22.0 - (con_vals.len() - i) as f32 * (con_w + 6.0) + 6.0, con_y, con_w, 34.0);
        if r.contains(x, y) {
            return Some(SettingsHit::PrefValue("matugenContrast", val));
        }
    }
    let _ = model;
    None
}

pub fn paint(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    _anim: &SettingsAnim,
) {
    let status = matugen::probe_status(&model.pref_extra);
    let top = layout.pane.y + 104.0;
    let x = layout.content_x;
    let w = layout.content_w;

    // 1. Live Status & Palette Hero
    let hero_h = 160.0;
    scene.round_rect(x, top, w, hero_h, 24.0, palette.container_high);
    let title = if status.templates_ready() {
        "Matugen is ready"
    } else if status.binary_path.is_some() {
        "Templates need setup"
    } else {
        "Matugen not installed"
    };
    let badge_col = if status.templates_ready() {
        palette.primary
    } else {
        palette.error
    };
    scene.round_rect(x + 22.0, top + 24.0, 42.0, 42.0, 14.0, with_alpha(badge_col, 0.16));
    scene.text_anchored(
        x + 43.0,
        icon_vcenter(top + 45.0, 22.0),
        if status.templates_ready() { "auto_awesome" } else { "warning" },
        22.0,
        400,
        badge_col,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    scene.text(
        x + 78.0,
        top + 24.0,
        title,
        palette.role_size(TypeRole::TitleLarge),
        TypeRole::TitleLarge.weight(),
        palette.on_surface,
        FontFamily::Sans,
    );
    let sub = format!(
        "{} · Bwliss template: {} · KitWM template: {}",
        status.version.as_deref().unwrap_or("binary missing"),
        if status.bwliss_template_installed { "ok" } else { "missing" },
        if status.kit_template_installed { "ok" } else { "missing" },
    );
    scene.text(
        x + 78.0,
        top + 54.0,
        sub,
        13.0,
        450,
        palette.on_surface_variant,
        FontFamily::Sans,
    );
    // Live palette strip
    let swatches = [
        ("Primary", palette.primary),
        ("Secondary", palette.secondary),
        ("Container", palette.secondary_container),
        ("Surface", palette.surface),
        ("Card", palette.container),
        ("Outline", palette.outline),
    ];
    let sw_gap = 8.0;
    let sw_w = ((w - 44.0) - sw_gap * (swatches.len() as f32 - 1.0)) / swatches.len() as f32;
    let sw_y = top + 92.0;
    for (i, (label, col)) in swatches.iter().enumerate() {
        let sx = x + 22.0 + i as f32 * (sw_w + sw_gap);
        scene.round_rect(sx, sw_y, sw_w, 46.0, 12.0, *col);
        scene.text_anchored(
            sx + sw_w * 0.5,
            sw_y + 23.0 - 5.0,
            *label,
            11.0,
            600,
            if i < 3 { palette.on_primary } else { palette.on_surface },
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    // 2. Bwliss & KitWM Templates card
    let act_top = top + hero_h + 18.0;
    let act_h = 128.0;
    scene.round_rect(x, act_top, w, act_h, 22.0, palette.container);
    scene.text(
        x + 22.0,
        act_top + 18.0,
        "Bwliss & KitWM templates",
        16.0,
        650,
        palette.on_surface,
        FontFamily::Sans,
    );
    scene.text(
        x + 22.0,
        act_top + 44.0,
        "Installs bwliss-colors.json and bwliss-kit.py in a fenced block. Existing user templates stay untouched.",
        13.0,
        420,
        palette.on_surface_variant,
        FontFamily::Sans,
    );
    let btn_y = act_top + 74.0;
    let btn_h = 40.0;
    let install_w = 248.0_f32.min((w - 56.0) * 0.52);
    let regen_w = 216.0_f32.min((w - 56.0) * 0.44);
    let install_rect = Rect::new(x + 22.0, btn_y, install_w, btn_h);
    let install_hov = model.hover == Some(SettingsHit::MatugenInstall);
    scene.round_rect(
        install_rect.x,
        install_rect.y,
        install_rect.w,
        install_rect.h,
        btn_h * 0.5,
        palette.primary,
    );
    if install_hov {
        scene.round_rect(
            install_rect.x,
            install_rect.y,
            install_rect.w,
            install_rect.h,
            btn_h * 0.5,
            with_alpha(palette.on_primary, 0.1),
        );
    }
    scene.text_anchored(
        install_rect.cx(),
        install_rect.cy() - 6.0,
        "Install Bwliss templates",
        13.5,
        650,
        palette.on_primary,
        FontFamily::Sans,
        TextAnchor::Center,
    );

    let regen_rect = Rect::new(install_rect.right() + 12.0, btn_y, regen_w, btn_h);
    let regen_hov = model.hover == Some(SettingsHit::MatugenRegenerate);
    scene.round_rect(
        regen_rect.x,
        regen_rect.y,
        regen_rect.w,
        regen_rect.h,
        btn_h * 0.5,
        palette.secondary_container,
    );
    if regen_hov {
        scene.round_rect(
            regen_rect.x,
            regen_rect.y,
            regen_rect.w,
            regen_rect.h,
            btn_h * 0.5,
            with_alpha(palette.on_secondary_container, 0.1),
        );
    }
    scene.text_anchored(
        regen_rect.cx(),
        regen_rect.cy() - 6.0,
        "Regenerate palette",
        13.5,
        600,
        palette.on_secondary_container,
        FontFamily::Sans,
        TextAnchor::Center,
    );

    // 3. Scheme card
    let scheme_top = act_top + act_h + 14.0;
    let cols = if w >= 620.0 { 3 } else { 2 };
    let gap = 10.0;
    let chip_w = ((w - 44.0) - gap * (cols as f32 - 1.0)) / cols as f32;
    let chip_h = 38.0;
    let rows = MATUGEN_SCHEMES.len().div_ceil(cols);
    let scheme_h = 68.0 + rows as f32 * (chip_h + gap);
    scene.round_rect(x, scheme_top, w, scheme_h, 22.0, palette.container);
    scene.text(
        x + 22.0,
        scheme_top + 18.0,
        "Colour scheme",
        16.0,
        650,
        palette.on_surface,
        FontFamily::Sans,
    );
    for (idx, &(value, label)) in MATUGEN_SCHEMES.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let rect = Rect::new(
            x + 22.0 + col as f32 * (chip_w + gap),
            scheme_top + 56.0 + row as f32 * (chip_h + gap),
            chip_w,
            chip_h,
        );
        let active = status.scheme == value;
        let hovered = model.hover == Some(SettingsHit::PrefChoice("matugenScheme", value));
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            if active { 19.0 } else { 12.0 },
            if active {
                palette.secondary_container
            } else {
                palette.container_high
            },
        );
        if hovered {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                if active { 19.0 } else { 12.0 },
                with_alpha(palette.on_surface, 0.08),
            );
        }
        scene.text_anchored(
            rect.cx(),
            rect.cy() - 6.0,
            label,
            13.0,
            if active { 650 } else { 500 },
            if active {
                palette.on_secondary_container
            } else {
                palette.on_surface
            },
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    // 4. Mode / Source color index / Contrast
    let tune_top = scheme_top + scheme_h + 18.0;
    let tune_h = 224.0;
    scene.round_rect(x, tune_top, w, tune_h, 22.0, palette.container);
    scene.text(
        x + 22.0,
        tune_top + 18.0,
        "Generation options",
        16.0,
        650,
        palette.on_surface,
        FontFamily::Sans,
    );
    let mode_y = tune_top + 54.0;
    scene.text(x + 22.0, mode_y + 10.0, "Polarity", 14.0, 500, palette.on_surface, FontFamily::Sans);
    let mode_w = 88.0;
    for (idx, (val, label)) in [("dark", "Dark"), ("light", "Light"), ("auto", "Auto")].into_iter().enumerate() {
        let r = Rect::new(x + w - 22.0 - (3 - idx) as f32 * (mode_w + 6.0) + 6.0, mode_y, mode_w, 34.0);
        let active = status.mode == val;
        scene.round_rect(
            r.x, r.y, r.w, r.h, 17.0,
            if active { palette.secondary_container } else { palette.container_high },
        );
        scene.text_anchored(
            r.cx(), r.cy() - 6.0, label, 13.0, if active { 650 } else { 500 },
            if active { palette.on_secondary_container } else { palette.on_surface },
            FontFamily::Sans, TextAnchor::Center,
        );
    }
    let src_y = tune_top + 114.0;
    scene.text(x + 22.0, src_y + 10.0, "Source color index", 14.0, 500, palette.on_surface, FontFamily::Sans);
    let idx_w = 48.0;
    for i in 0..4 {
        let r = Rect::new(x + w - 22.0 - (4 - i) as f32 * (idx_w + 6.0) + 6.0, src_y, idx_w, 34.0);
        let active = status.source_index == i as i64;
        scene.round_rect(
            r.x, r.y, r.w, r.h, 17.0,
            if active { palette.secondary_container } else { palette.container_high },
        );
        scene.text_anchored(
            r.cx(), r.cy() - 6.0, &i.to_string(), 13.0, if active { 650 } else { 500 },
            if active { palette.on_secondary_container } else { palette.on_surface },
            FontFamily::Sans, TextAnchor::Center,
        );
    }
    let con_y = tune_top + 170.0;
    scene.text(x + 22.0, con_y + 10.0, "Contrast", 14.0, 500, palette.on_surface, FontFamily::Sans);
    let con_vals = [(-0.4_f32, "-0.4"), (0.0, "0.0"), (0.3, "0.3"), (0.6, "0.6"), (1.0, "1.0")];
    let con_w = 54.0;
    for (i, &(val, label)) in con_vals.iter().enumerate() {
        let r = Rect::new(x + w - 22.0 - (con_vals.len() - i) as f32 * (con_w + 6.0) + 6.0, con_y, con_w, 34.0);
        let active = (status.contrast as f32 - val).abs() < 0.08;
        scene.round_rect(
            r.x, r.y, r.w, r.h, 17.0,
            if active { palette.secondary_container } else { palette.container_high },
        );
        scene.text_anchored(
            r.cx(), r.cy() - 6.0, label, 12.5, if active { 650 } else { 500 },
            if active { palette.on_secondary_container } else { palette.on_surface },
            FontFamily::Sans, TextAnchor::Center,
        );
    }
    let _ = status_row_y;
}
