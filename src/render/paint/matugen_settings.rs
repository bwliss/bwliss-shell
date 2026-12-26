// SPDX-License-Identifier: MPL-2.0
//! Simplified Matugen tab under Appearance focused on Bwliss's own Shell &
//! KitWM templates without touching existing user templates.

use bwliss_shell::matugen::{self, MATUGEN_SCHEMES};
use bwliss_shell::typography::TypeRole;
use glint::desktop_widgets::text_width;

use super::{Palette, Rect, Scene, SettingsAnim, SettingsHit, SettingsLayout, SettingsModel};
use crate::render::{icon_vcenter, slider::Slider, text_vcenter, with_alpha, FontFamily, TextAnchor};

fn ellipsize(s: &str, size: f32, weight: u16, max_w: f32) -> String {
    if text_width(s, size, weight) <= max_w {
        return s.to_owned();
    }
    let mut out = String::new();
    for ch in s.chars() {
        let mut next = out.clone();
        next.push(ch);
        next.push('…');
        if text_width(&next, size, weight) > max_w {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

pub fn hit(model: &SettingsModel, layout: &SettingsLayout, x: f32, y: f32) -> Option<SettingsHit> {
    let top = layout.pane.y + 104.0;
    let cx = layout.content_x;
    let cw = layout.content_w;

    // Card 1: Templates & live palette
    let card1_h = 166.0;
    let btn_y = top + card1_h - 54.0;
    let btn_h = 38.0;
    let install_w = 196.0_f32.min((cw - 56.0) * 0.5);
    let regen_w = 152.0_f32.min((cw - 56.0) * 0.42);
    let install_rect = Rect::new(cx + 22.0, btn_y, install_w, btn_h);
    if install_rect.contains(x, y) {
        return Some(SettingsHit::MatugenInstall);
    }
    let regen_rect = Rect::new(install_rect.right() + 10.0, btn_y, regen_w, btn_h);
    if regen_rect.contains(x, y) {
        return Some(SettingsHit::MatugenRegenerate);
    }

    // Card 2: Scheme + Mode + Source + Contrast slider
    let card2_top = top + card1_h + 14.0;
    let cols = if cw >= 560.0 { 3 } else { 2 };
    let gap = 8.0;
    let chip_w = ((cw - 44.0) - gap * (cols as f32 - 1.0)) / cols as f32;
    let chip_h = 36.0;
    for (idx, &(value, _label)) in MATUGEN_SCHEMES.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let rect = Rect::new(
            cx + 22.0 + col as f32 * (chip_w + gap),
            card2_top + 48.0 + row as f32 * (chip_h + gap),
            chip_w,
            chip_h,
        );
        if rect.contains(x, y) {
            return Some(SettingsHit::PrefChoice("matugenScheme", value));
        }
    }

    let rows = MATUGEN_SCHEMES.len().div_ceil(cols);
    let opts_y = card2_top + 56.0 + rows as f32 * (chip_h + gap) + 8.0;

    // Mode pills
    let mode_w = 78.0;
    for (idx, value) in ["dark", "light", "auto"].into_iter().enumerate() {
        let r = Rect::new(
            cx + cw - 22.0 - (3 - idx) as f32 * (mode_w + 6.0) + 6.0,
            opts_y,
            mode_w,
            32.0,
        );
        if r.contains(x, y) {
            return Some(SettingsHit::PrefChoice("colorMode", value));
        }
    }

    // Source color index pills
    let src_y = opts_y + 48.0;
    let idx_w = 42.0;
    for i in 0..4 {
        let r = Rect::new(
            cx + cw - 22.0 - (4 - i) as f32 * (idx_w + 6.0) + 6.0,
            src_y,
            idx_w,
            32.0,
        );
        if r.contains(x, y) {
            return Some(SettingsHit::PrefValue("matugenSourceIndex", i as f32));
        }
    }

    // Contrast M3E slider
    let con_y = src_y + 52.0;
    let track_x = cx + 150.0;
    let track_w = (cw - 22.0 - 150.0 - 54.0).max(120.0);
    let track_rect = Rect::new(track_x, con_y - 4.0, track_w, 40.0);
    if track_rect.contains(x, y) {
        let t = ((x - track_x) / track_w).clamp(0.0, 1.0);
        let snapped = (t * 20.0).round() / 20.0;
        return Some(SettingsHit::PrefValue("matugenContrast", snapped));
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

    // 1. Compact Templates & Palette Card
    let card1_h = 166.0;
    scene.round_rect(x, top, w, card1_h, 22.0, palette.container);

    let badge_col = if status.templates_ready() {
        palette.primary
    } else {
        palette.error
    };
    scene.round_rect(x + 22.0, top + 20.0, 38.0, 38.0, 12.0, with_alpha(badge_col, 0.16));
    scene.text_anchored(
        x + 41.0,
        icon_vcenter(top + 39.0, 20.0),
        if status.templates_ready() { "auto_awesome" } else { "warning" },
        20.0,
        400,
        badge_col,
        FontFamily::Icons,
        TextAnchor::Center,
    );

    let title = if status.templates_ready() {
        "Templates ready"
    } else if status.binary_path.is_some() {
        "Templates need setup"
    } else {
        "Matugen not installed"
    };
    scene.text(
        x + 72.0,
        text_vcenter(top + 30.0, palette.role_size(TypeRole::TitleMedium)),
        title,
        palette.role_size(TypeRole::TitleMedium),
        660,
        palette.on_surface,
        FontFamily::Sans,
    );
    let sub_raw = format!(
        "{} · Only Bwliss & KitWM templates are managed",
        status.version.as_deref().unwrap_or("binary missing"),
    );
    let sub = ellipsize(&sub_raw, 12.5, 430, (w - 94.0).max(120.0));
    scene.text(
        x + 72.0,
        text_vcenter(top + 50.0, 12.5),
        &sub,
        12.5,
        430,
        palette.on_surface_variant,
        FontFamily::Sans,
    );

    // Compact live palette bar
    let swatches = [
        palette.primary,
        palette.secondary,
        palette.secondary_container,
        palette.container_high,
        palette.outline,
    ];
    let sw_y = top + 74.0;
    let sw_gap = 6.0;
    let sw_w = ((w - 44.0) - sw_gap * (swatches.len() as f32 - 1.0)) / swatches.len() as f32;
    for (i, col) in swatches.into_iter().enumerate() {
        scene.round_rect(x + 22.0 + i as f32 * (sw_w + sw_gap), sw_y, sw_w, 22.0, 11.0, col);
    }

    let btn_y = top + card1_h - 54.0;
    let btn_h = 38.0;
    let install_w = 196.0_f32.min((w - 56.0) * 0.5);
    let regen_w = 152.0_f32.min((w - 56.0) * 0.42);
    let install_rect = Rect::new(x + 22.0, btn_y, install_w, btn_h);
    let install_hov = model.hover == Some(SettingsHit::MatugenInstall);
    scene.round_rect(
        install_rect.x,
        install_rect.y,
        install_rect.w,
        install_rect.h,
        btn_h * 0.5,
        if status.templates_ready() {
            palette.secondary_container
        } else {
            palette.primary
        },
    );
    if install_hov {
        scene.round_rect(
            install_rect.x,
            install_rect.y,
            install_rect.w,
            install_rect.h,
            btn_h * 0.5,
            with_alpha(
                if status.templates_ready() {
                    palette.on_secondary_container
                } else {
                    palette.on_primary
                },
                0.10,
            ),
        );
    }
    scene.text_anchored(
        install_rect.cx(),
        text_vcenter(install_rect.cy(), 13.0),
        if status.templates_ready() {
            "Reinstall templates"
        } else {
            "Install templates"
        },
        13.0,
        640,
        if status.templates_ready() {
            palette.on_secondary_container
        } else {
            palette.on_primary
        },
        FontFamily::Sans,
        TextAnchor::Center,
    );

    let regen_rect = Rect::new(install_rect.right() + 10.0, btn_y, regen_w, btn_h);
    let regen_hov = model.hover == Some(SettingsHit::MatugenRegenerate);
    scene.round_rect(
        regen_rect.x,
        regen_rect.y,
        regen_rect.w,
        regen_rect.h,
        btn_h * 0.5,
        palette.container_high,
    );
    if regen_hov {
        scene.round_rect(
            regen_rect.x,
            regen_rect.y,
            regen_rect.w,
            regen_rect.h,
            btn_h * 0.5,
            with_alpha(palette.on_surface, 0.08),
        );
    }
    scene.text_anchored(
        regen_rect.cx(),
        text_vcenter(regen_rect.cy(), 13.0),
        "Regenerate",
        13.0,
        600,
        palette.on_surface,
        FontFamily::Sans,
        TextAnchor::Center,
    );

    // 2. Compact Scheme & Options Card
    let card2_top = top + card1_h + 14.0;
    let cols = if w >= 560.0 { 3 } else { 2 };
    let gap = 8.0;
    let chip_w = ((w - 44.0) - gap * (cols as f32 - 1.0)) / cols as f32;
    let chip_h = 36.0;
    let rows = MATUGEN_SCHEMES.len().div_ceil(cols);
    let card2_h = 56.0 + rows as f32 * (chip_h + gap) + 160.0;
    scene.round_rect(x, card2_top, w, card2_h, 22.0, palette.container);
    scene.text(
        x + 22.0,
        text_vcenter(card2_top + 28.0, 14.5),
        "Palette",
        14.5,
        640,
        palette.on_surface,
        FontFamily::Sans,
    );

    for (idx, &(value, label)) in MATUGEN_SCHEMES.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let rect = Rect::new(
            x + 22.0 + col as f32 * (chip_w + gap),
            card2_top + 48.0 + row as f32 * (chip_h + gap),
            chip_w,
            chip_h,
        );
        let active = status.scheme == value;
        let hovered = model.hover == Some(SettingsHit::PrefChoice("matugenScheme", value));
        let r = if active { chip_h * 0.5 } else { 11.0 };
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            r,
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
                r,
                with_alpha(palette.on_surface, 0.08),
            );
        }
        scene.text_anchored(
            rect.cx(),
            text_vcenter(rect.cy(), 13.0),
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

    let opts_y = card2_top + 56.0 + rows as f32 * (chip_h + gap) + 8.0;

    // Mode pills
    scene.text(
        x + 22.0,
        text_vcenter(opts_y + 16.0, 13.5),
        "Mode",
        13.5,
        520,
        palette.on_surface,
        FontFamily::Sans,
    );
    let mode_w = 78.0;
    for (idx, (val, label)) in [("dark", "Dark"), ("light", "Light"), ("auto", "Auto")]
        .into_iter()
        .enumerate()
    {
        let r = Rect::new(
            x + w - 22.0 - (3 - idx) as f32 * (mode_w + 6.0) + 6.0,
            opts_y,
            mode_w,
            32.0,
        );
        let active = status.mode == val;
        scene.round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            16.0,
            if active {
                palette.secondary_container
            } else {
                palette.container_high
            },
        );
        scene.text_anchored(
            r.cx(),
            text_vcenter(r.cy(), 12.5),
            label,
            12.5,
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

    // Source color index pills
    let src_y = opts_y + 48.0;
    scene.text(
        x + 22.0,
        text_vcenter(src_y + 16.0, 13.5),
        "Source colour",
        13.5,
        520,
        palette.on_surface,
        FontFamily::Sans,
    );
    let idx_w = 42.0;
    for i in 0..4 {
        let r = Rect::new(
            x + w - 22.0 - (4 - i) as f32 * (idx_w + 6.0) + 6.0,
            src_y,
            idx_w,
            32.0,
        );
        let active = status.source_index == i as i64;
        scene.round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            16.0,
            if active {
                palette.secondary_container
            } else {
                palette.container_high
            },
        );
        scene.text_anchored(
            r.cx(),
            text_vcenter(r.cy(), 12.5),
            &i.to_string(),
            12.5,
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

    // Contrast using canonical libglint M3E Slider
    let con_y = src_y + 52.0;
    scene.text(
        x + 22.0,
        text_vcenter(con_y + 16.0, 13.5),
        "Contrast",
        13.5,
        520,
        palette.on_surface,
        FontFamily::Sans,
    );
    let track_x = x + 150.0;
    let track_w = (w - 22.0 - 150.0 - 54.0).max(120.0);
    let frac = (status.contrast.clamp(0.0, 1.0)) as f32;
    let slider = Slider {
        track: Rect::new(track_x, con_y + 8.0, track_w, 16.0),
        handle_w: 4.0,
        handle_h: 34.0,
        gap: 6.0,
        active: palette.primary,
        inactive: palette.container_high,
    };
    slider.paint(scene, frac, None);
    let end_x = slider.center(1.0).clamp(track_x + 6.0, track_x + track_w - 6.0);
    if (end_x - slider.center(frac)).abs() >= 10.0 {
        scene.circle(end_x, con_y + 16.0, 2.0, palette.on_surface_variant);
    }
    scene.text_anchored(
        x + w - 22.0,
        text_vcenter(con_y + 16.0, 12.5),
        &format!("{:.2}", status.contrast.clamp(0.0, 1.0)),
        12.5,
        620,
        palette.on_surface_variant,
        FontFamily::Mono,
        TextAnchor::End,
    );
}
