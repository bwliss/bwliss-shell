//! Configure System — KitWM compositor page.
// SPDX-License-Identifier: LicenseRef-Unknown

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
        "The compositor Bwliss runs on — window rules, tags, layer shell and live blur. Hyprland-style IPC keeps the familiar dispatch names.",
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
        if selected {
            scene.round_rect(
                rect.x + 2.0,
                rect.y + 2.0,
                rect.w - 4.0,
                rect.h - 4.0,
                (rect.h - 4.0) * 0.5,
                palette.primary,
            );
        }
        let ink = if selected {
            palette.fg_on_fill
        } else {
            palette.on_surface_variant
        };
        let glyph = if selected { 15.0 } else { 17.0 };
        let label_w = label.chars().count() as f32 * 13.0 * TEXT_CHAR_WIDTH;
        let total = glyph + 6.0 + label_w + if selected { 21.0 } else { 0.0 };
        let start_x = rect.cx() - total * 0.5;
        let mut cursor = start_x;
        if selected {
            scene.text_anchored(
                cursor + 7.5,
                icon_vcenter(rect.cy(), 15.0),
                "check",
                15.0,
                400,
                ink,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            cursor += 21.0;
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

    let mut cursor_y = segments_top + 36.0 + 28.0;
    if model.hyprland_tab {
        cursor_y = paint_section(
            scene,
            palette,
            x,
            cursor_y,
            w,
            "HYPRLAND STYLE",
            &[
                (
                    "IPC & dispatch".to_owned(),
                    "KitWM speaks Hyprland-style IPC — tags, dispatch view/closewindow and layer-shell namespaces. bwlissctl maps onto the same names.".to_owned(),
                ),
                (
                    "Keybinds".to_owned(),
                    "KitWM keybinds drive the session and the launcher follows the same verbs. Hyprland plugin settings do not apply here.".to_owned(),
                ),
                (
                    "Compatibility".to_owned(),
                    "Bwliss is built for KitWM first. Hyprland-only configuration such as hyprland.conf and plugins is read for reference only.".to_owned(),
                ),
            ],
        );
    } else {
        cursor_y = paint_section(
            scene,
            palette,
            x,
            cursor_y,
            w,
            "TITLEBARS",
            &[
                (
                    "Window titlebars".to_owned(),
                    "KitWM owns window decorations. Lucid's traffic-light titlebar settings live here; Bwliss does not draw titlebars yet, so KitWM decorations stay in charge.".to_owned(),
                ),
                (
                    "Glass & blur".to_owned(),
                    "Bar, dock, launcher and widgets share KitWM's live layer blur region with Lucid's 1 - blur * 0.85 glass alpha.".to_owned(),
                ),
            ],
        );
        let shown = if model.workspaces_shown > 0 {
            format!("{} shown on this display", model.workspaces_shown)
        } else {
            "Shown on this display".to_owned()
        };
        cursor_y = paint_section(
            scene,
            palette,
            x,
            cursor_y + 26.0,
            w,
            "SESSION",
            &[
                ("Workspaces".to_owned(), shown),
                (
                    "Renderer".to_owned(),
                    format!("Hardware Vulkan — {}", model.adapter),
                ),
            ],
        );
    }
    let _ = cursor_y;
}
