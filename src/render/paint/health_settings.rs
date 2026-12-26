// SPDX-License-Identifier: MPL-2.0
//! Health / Doctor tab directly above About in Settings. Uses cached checks
//! populated asynchronously so painting and clicking fixes never block the shell.

use bwliss_shell::health::{self, HealthFix, HealthStatus};
use bwliss_shell::typography::TypeRole;

use super::{Palette, Rect, Scene, SettingsAnim, SettingsHit, SettingsLayout, SettingsModel};
use crate::render::{icon_vcenter, text_vcenter, with_alpha, FontFamily, TextAnchor};

fn fix_label(fix: HealthFix) -> &'static str {
    match fix {
        HealthFix::InstallDefaults => "Install defaults",
        HealthFix::InstallMatugenTemplates => "Install templates",
        HealthFix::RegisterPortal => "Register portal",
        HealthFix::RefreshFontCache => "Refresh fonts",
    }
}

pub fn hit(model: &SettingsModel, layout: &SettingsLayout, x: f32, y: f32) -> Option<SettingsHit> {
    let top = layout.pane.y + 104.0;
    let cx = layout.content_x;
    let cw = layout.content_w;
    let rerun = Rect::new(cx + cw - 156.0, top + 38.0, 134.0, 40.0);
    if rerun.contains(x, y) && !model.health_loading && model.health_fixing.is_none() {
        return Some(SettingsHit::HealthRerun);
    }
    let mut row_y = top + 136.0;
    for check in &model.health_checks {
        if let Some(fix) = check.fix {
            let btn = Rect::new(cx + cw - 158.0, row_y + 15.0, 138.0, 34.0);
            if btn.contains(x, y) && model.health_fixing.is_none() {
                return Some(SettingsHit::HealthFix(fix));
            }
        }
        row_y += 72.0;
    }
    None
}

pub fn paint(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    _anim: &SettingsAnim,
) {
    let checks = &model.health_checks;
    let (ok, warn, fail) = health::summarize(checks);
    let top = layout.pane.y + 104.0;
    let x = layout.content_x;
    let w = layout.content_w;

    // Summary hero card
    scene.round_rect(x, top, w, 116.0, 24.0, palette.container_high);
    let busy = model.health_loading || model.health_fixing.is_some();
    let hero_col = if busy {
        palette.primary
    } else if fail > 0 {
        palette.error
    } else if warn > 0 {
        palette.secondary
    } else {
        palette.primary
    };
    scene.round_rect(x + 22.0, top + 34.0, 48.0, 48.0, 16.0, with_alpha(hero_col, 0.16));
    scene.text_anchored(
        x + 46.0,
        icon_vcenter(top + 58.0, 24.0),
        if busy {
            "sync"
        } else if fail > 0 {
            "error"
        } else if warn > 0 {
            "health_and_safety"
        } else {
            "verified"
        },
        24.0,
        400,
        hero_col,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let headline = if model.health_loading && checks.is_empty() {
        "Checking system health…".to_owned()
    } else if model.health_fixing.is_some() {
        "Applying fix…".to_owned()
    } else if fail > 0 {
        format!("{fail} check(s) need attention")
    } else if warn > 0 {
        format!("Ready with {warn} warning(s)")
    } else {
        "Everything looks healthy".to_owned()
    };
    scene.text(
        x + 84.0,
        text_vcenter(top + 44.0, palette.role_size(TypeRole::TitleLarge)),
        headline,
        palette.role_size(TypeRole::TitleLarge),
        TypeRole::TitleLarge.weight(),
        palette.on_surface,
        FontFamily::Sans,
    );
    let sub = if checks.is_empty() && model.health_loading {
        "Scanning binaries, fonts, portals, and compositor IPC…".to_owned()
    } else {
        format!("{ok} passing · {warn} warnings · {fail} failing")
    };
    scene.text(
        x + 84.0,
        text_vcenter(top + 74.0, 13.5),
        sub,
        13.5,
        450,
        palette.on_surface_variant,
        FontFamily::Sans,
    );

    let rerun = Rect::new(x + w - 156.0, top + 38.0, 134.0, 40.0);
    let rerun_hov = model.hover == Some(SettingsHit::HealthRerun);
    scene.round_rect(
        rerun.x,
        rerun.y,
        rerun.w,
        rerun.h,
        20.0,
        if busy {
            palette.secondary_container
        } else {
            palette.primary
        },
    );
    if rerun_hov && !busy {
        scene.round_rect(
            rerun.x,
            rerun.y,
            rerun.w,
            rerun.h,
            20.0,
            with_alpha(palette.on_primary, 0.1),
        );
    }
    scene.text_anchored(
        rerun.cx(),
        text_vcenter(rerun.cy(), 13.0),
        if model.health_loading {
            "Checking…"
        } else {
            "Re-run checks"
        },
        13.0,
        650,
        if busy {
            palette.on_secondary_container
        } else {
            palette.on_primary
        },
        FontFamily::Sans,
        TextAnchor::Center,
    );

    // Check list
    let mut row_y = top + 136.0;
    for (idx, check) in checks.iter().enumerate() {
        let is_first = idx == 0;
        let is_last = idx + 1 == checks.len();
        let top_r = if is_first { 20.0 } else { 6.0 };
        let bot_r = if is_last { 20.0 } else { 6.0 };
        scene.round_rect_radii(
            x,
            row_y,
            w,
            64.0,
            [top_r, top_r, bot_r, bot_r],
            palette.container,
        );
        let (glyph_name, col) = match check.status {
            HealthStatus::Ok => ("check_circle", palette.primary),
            HealthStatus::Warn => ("warning", palette.secondary),
            HealthStatus::Fail => ("error", palette.error),
        };
        scene.text_anchored(
            x + 28.0,
            icon_vcenter(row_y + 32.0, 20.0),
            glyph_name,
            20.0,
            400,
            col,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.text(
            x + 54.0,
            text_vcenter(row_y + 22.0, 14.5),
            check.title,
            14.5,
            620,
            palette.on_surface,
            FontFamily::Sans,
        );
        scene.text(
            x + 54.0,
            text_vcenter(row_y + 44.0, 12.5),
            &check.detail,
            12.5,
            420,
            palette.on_surface_variant,
            FontFamily::Sans,
        );
        if let Some(fix) = check.fix {
            let is_fixing = model.health_fixing == Some(fix);
            let btn = Rect::new(x + w - 158.0, row_y + 15.0, 138.0, 34.0);
            let hov = model.hover == Some(SettingsHit::HealthFix(fix));
            scene.round_rect(
                btn.x,
                btn.y,
                btn.w,
                btn.h,
                17.0,
                if is_fixing {
                    palette.container_high
                } else {
                    palette.secondary_container
                },
            );
            if hov && !is_fixing {
                scene.round_rect(
                    btn.x,
                    btn.y,
                    btn.w,
                    btn.h,
                    17.0,
                    with_alpha(palette.on_secondary_container, 0.1),
                );
            }
            scene.text_anchored(
                btn.cx(),
                text_vcenter(btn.cy(), 12.5),
                if is_fixing {
                    "Working…"
                } else {
                    fix_label(fix)
                },
                12.5,
                620,
                if is_fixing {
                    palette.on_surface_variant
                } else {
                    palette.on_secondary_container
                },
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        row_y += 72.0;
    }
}
