//! Configure System — KitWM compositor page head: hero card and the
//! KitWM/Hyprland segment toggle. The declarative Compositor rows
//! (effects, backdrop blur) are painted below this head by the
//! settings scene on the KitWM tab; the Hyprland tab shows the
//! compatibility notes instead. This paint must end at the segments
//! so the rows below never overlap it.
// SPDX-License-Identifier: MPL-2.0

use super::{
    overlay_for, paint_hit_ripple, paint_section, text_vcenter, with_alpha, FontFamily, Palette,
    Rect, RippleSurface, Scene, SettingsAnim, SettingsHit, SettingsLayout, SettingsModel,
    TextAnchor, TypeRole, SHAPE_L_INC, TEXT_CHAR_WIDTH,
};
use crate::render::icon_vcenter;

pub fn paint(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    let top = layout.pane.y + 108.0;
    let x = layout.content_x;
    let w = layout.content_w;
    let hero_h = 118.0;
    scene.round_rect(
        x,
        top,
        w,
        hero_h,
        SHAPE_L_INC,
        palette.with_blur(palette.container_high),
    );
    scene.mark(
        x + 24.0,
        top + hero_h * 0.5 - 26.0,
        52.0,
        model.mark_tint,
        1.0,
    );
    scene.text(
        x + 96.0,
        top + 18.0,
        "KitWM",
        palette.role_size(TypeRole::HeadlineSmall),
        TypeRole::HeadlineSmall.weight(),
        palette.on_surface,
        FontFamily::Sans,
    );
    scene.paragraph(
        x + 96.0,
        top + 54.0,
        if model.hyprland_tab {
            "KitWM speaks Hyprland-style IPC and dispatch names. Hyprland config files and plugins are not read — settings here apply to KitWM."
        } else {
            "The compositor Bwliss runs on — window rules, tags, layer shell and live blur. Changes below apply immediately."
        },
        palette.role_size(TypeRole::BodyMedium),
        TypeRole::BodyMedium.weight(),
        palette.on_surface_variant,
        (w - 120.0).max(120.0),
    );

    let segments_top = top + hero_h + 16.0;
    let seg_w = 172.0;
    let track = Rect {
        x,
        y: segments_top,
        w: seg_w * 2.0 + 8.0,
        h: 36.0,
    };
    scene.outlined_round_rect(
        track.x,
        track.y,
        track.w,
        track.h,
        track.h * 0.5,
        1.0,
        palette.with_blur(palette.container_low),
        with_alpha(palette.outline_variant, 0.7),
    );
    // Sliding active tab indicator (spring animated via SettingsAnim choice_sel).
    if let (Some((_, r_kit)), Some((_, r_hyp))) = (
        layout.compositor_segments.iter().find(|(k, _)| !*k),
        layout.compositor_segments.iter().find(|(k, _)| *k),
    ) {
        let slide = anim
            .choice_sel("compositorTab", "hyprland")
            .unwrap_or(if model.hyprland_tab { 1.0 } else { 0.0 })
            .clamp(0.0, 1.0);
        let pill_x = r_kit.x + (r_hyp.x - r_kit.x) * slide + 2.0;
        let pill_y = r_kit.y + 2.0;
        let pill_w = r_kit.w + (r_hyp.w - r_kit.w) * slide - 4.0;
        let pill_h = r_kit.h - 4.0;
        scene.round_rect(pill_x, pill_y, pill_w, pill_h, pill_h * 0.5, palette.primary);
    }
    for &(hyprland, label, icon) in &[(false, "KitWM", "computer"), (true, "Hyprland", "terminal")]
    {
        let Some(rect) = layout
            .compositor_segments
            .iter()
            .find(|(kind, _)| *kind == hyprland)
            .map(|(_, rect)| *rect)
        else {
            continue;
        };
        let selected = model.hyprland_tab == hyprland;
        let sel_t = anim
            .choice_sel("compositorTab", if hyprland { "hyprland" } else { "kitwm" })
            .unwrap_or(if selected { 1.0 } else { 0.0 })
            .clamp(0.0, 1.0);
        let hit = SettingsHit::CompositorKind(hyprland);
        if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
            scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, overlay);
        }
        paint_hit_ripple(
            scene,
            anim,
            palette,
            &hit,
            RippleSurface::Content,
            rect,
            [rect.h * 0.5; 4],
        );
        let ink = glint::controls::lerp_rgba(palette.on_surface_variant, palette.fg_on_fill, sel_t);
        let glyph = if sel_t > 0.5 { 15.0 } else { 17.0 };
        let label_w = label.chars().count() as f32 * 13.0 * TEXT_CHAR_WIDTH;
        let check_w = 21.0 * sel_t;
        let total = glyph + 6.0 + label_w + check_w;
        let start_x = rect.cx() - total * 0.5;
        let mut cursor = start_x;
        if sel_t > 0.04 {
            scene.text_anchored(
                cursor + 7.5 * sel_t,
                icon_vcenter(rect.cy(), 15.0 * sel_t.max(0.5)),
                "check",
                15.0 * sel_t.max(0.5),
                400,
                with_alpha(ink, sel_t),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            cursor += check_w;
        }
        scene.text_anchored(
            cursor + glyph * 0.5,
            icon_vcenter(rect.cy(), glyph),
            icon,
            glyph,
            400,
            ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.text(
            cursor + glyph + 6.0,
            text_vcenter(rect.cy(), palette.role_size(TypeRole::LabelLarge)),
            label,
            palette.role_size(TypeRole::LabelLarge),
            TypeRole::LabelLarge.weight(),
            ink,
            FontFamily::Sans,
        );
    }

    // KitWM tab: nothing below the segments — the declarative
    // Compositor rows (effects, backdrop blur) paint from there.
    // Hyprland tab: compatibility notes take that place instead.
    if model.hyprland_tab {
        let _ = paint_section(
            scene,
            palette,
            x,
            segments_top + 36.0 + 28.0,
            w,
            "HYPRLAND STYLE",
            &[
                (
                    "IPC & dispatch".to_owned(),
                    "KitWM speaks Hyprland-style IPC — tags, dispatch view/closewindow and layer-shell namespaces. bwlissctl maps onto the same names.".to_owned(),
                ),
                (
                    "Keybinds".to_owned(),
                    "KitWM keybinds drive the session; the Keybinds page owns the tap-Super launcher binding. Hyprland plugin settings do not apply here.".to_owned(),
                ),
                (
                    "Compatibility".to_owned(),
                    "Bwliss is built for KitWM first. Hyprland-only configuration such as hyprland.conf and plugins is read for reference only.".to_owned(),
                ),
            ],
        );
    }
}
