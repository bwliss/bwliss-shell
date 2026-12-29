// SPDX-License-Identifier: MPL-2.0
//! Native Account & Users settings panel replacing flat disconnected pref rows.

use bwliss_shell::typography::TypeRole;
use configure_system::users::AccountType;
use glint::auth_widgets::{draw_auth_avatar, AuthAvatarSpec};
use glint::desktop_widgets::text_width;
use glint::shapes::MaterialShape;

use super::{Palette, Rect, Scene, SettingsAnim, SettingsHit, SettingsLayout, SettingsModel};
use crate::render::{icon_vcenter, text_vcenter, with_alpha, FontFamily, TextAnchor};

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

fn selected_account(model: &SettingsModel) -> Option<&configure_system::users::UserAccount> {
    let snap = model.users_snapshot.as_ref()?;
    if let Some(uid) = model.users_selected_uid {
        if let Some(u) = snap.users.iter().find(|u| u.uid == uid) {
            return Some(u);
        }
    }
    snap.users.iter().find(|u| u.is_me).or_else(|| snap.users.first())
}

fn initials_of(display: &str, username: &str) -> String {
    let source = if display.trim().is_empty() {
        username
    } else {
        display
    };
    let mut out = String::new();
    for part in source.split_whitespace().take(2) {
        if let Some(ch) = part.chars().next() {
            out.extend(ch.to_uppercase());
        }
    }
    if out.is_empty() {
        out.push('U');
    }
    out
}

fn shell_label(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn switcher_rect_h(model: &SettingsModel) -> f32 {
    let count = model
        .users_snapshot
        .as_ref()
        .map_or(0, |s| s.users.len());
    if count > 1 {
        48.0
    } else {
        0.0
    }
}

pub fn hit(model: &SettingsModel, layout: &SettingsLayout, x: f32, y: f32) -> Option<SettingsHit> {
    let cx = layout.content_x;
    let cw = layout.content_w;
    let mut cur_y = layout.pane.y + 104.0;

    if let Some(snap) = model.users_snapshot.as_ref() {
        if snap.users.len() > 1 {
            let mut sx = cx;
            for u in &snap.users {
                let w = (text_width(&u.name, 13.0, 560) + 34.0).max(86.0);
                let r = Rect::new(sx, cur_y, w, 34.0);
                if r.contains(x, y) {
                    return Some(SettingsHit::UserSelect(u.uid));
                }
                sx += w + 8.0;
            }
            cur_y += switcher_rect_h(model);
        }
    }

    let hero_h = 128.0;
    let btn_y = cur_y + hero_h - 48.0;
    let change_rect = Rect::new(cx + 104.0, btn_y, 136.0, 34.0);
    if change_rect.contains(x, y) {
        return Some(SettingsHit::UserChangePhoto);
    }
    let has_avatar = selected_account(model)
        .map_or(model.user_avatar.is_some(), |u| u.avatar.is_some() || (u.is_me && model.user_avatar.is_some()));
    if has_avatar {
        let remove_rect = Rect::new(change_rect.right() + 8.0, btn_y, 92.0, 34.0);
        if remove_rect.contains(x, y) {
            return Some(SettingsHit::UserRemovePhoto);
        }
    }
    cur_y += hero_h + 16.0;

    // Account details card: role + shell.
    let role_row_y = cur_y + 44.0;
    let role_w = 108.0;
    let std_r = Rect::new(cx + cw - 20.0 - role_w * 2.0 - 6.0, role_row_y, role_w, 32.0);
    let adm_r = Rect::new(cx + cw - 20.0 - role_w, role_row_y, role_w, 32.0);
    if std_r.contains(x, y) {
        return Some(SettingsHit::UserSetAdmin(false));
    }
    if adm_r.contains(x, y) {
        return Some(SettingsHit::UserSetAdmin(true));
    }

    let shells: &[String] = model
        .users_snapshot
        .as_ref()
        .map_or(&[], |s| s.shells.as_slice());
    let shell_y = role_row_y + 52.0;
    let mut sx = cx + cw - 20.0;
    for (idx, sh) in shells.iter().enumerate().rev().take(5) {
        let lbl = shell_label(sh);
        let w = (text_width(lbl, 12.5, 560) + 28.0).max(58.0);
        sx -= w;
        let r = Rect::new(sx, shell_y, w, 32.0);
        if r.contains(x, y) {
            return Some(SettingsHit::UserSetShell(idx));
        }
        sx -= 6.0;
    }

    let has_status = model.users_status.is_some();
    let details_h = 44.0 + 52.0 + 52.0 + if has_status { 28.0 } else { 0.0 };
    cur_y += details_h + 16.0;

    // Login options card (4 toggles).
    let opts: [&'static str; 4] = [
        "usersShowFullName",
        "usersAvatars",
        "usersAutoLogin",
        "usersGuest",
    ];
    for (i, key) in opts.iter().enumerate() {
        let ry = cur_y + 42.0 + i as f32 * 48.0;
        let row = Rect::new(cx + 8.0, ry, cw - 16.0, 44.0);
        if row.contains(x, y) {
            return Some(SettingsHit::PrefToggle(key));
        }
    }

    None
}

pub fn paint(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    _layout: &SettingsLayout,
    _anim: &SettingsAnim,
) -> f32 {
    let layout = super::settings_layout_for(model, model.height, model.page);
    let cx = layout.content_x;
    let cw = layout.content_w;
    let mut cur_y = layout.pane.y + 104.0;

    let acct = selected_account(model);
    let display = acct
        .map(|u| {
            if u.real_name.trim().is_empty() {
                u.name.as_str()
            } else {
                u.real_name.as_str()
            }
        })
        .filter(|s| !s.is_empty())
        .unwrap_or(&model.user_display);
    let username = acct.map(|u| u.name.as_str()).unwrap_or(&model.user_subtitle);
    let is_admin = acct.is_some_and(|u| u.account_type == AccountType::Admin);
    let current_shell = acct.map(|u| u.shell.as_str()).unwrap_or("");
    let is_me = acct.map_or(true, |u| u.is_me);
    let avatar_img = if is_me {
        model.user_avatar.as_ref()
    } else {
        None
    };
    let has_avatar = acct
        .map_or(model.user_avatar.is_some(), |u| u.avatar.is_some() || (u.is_me && model.user_avatar.is_some()));

    if let Some(snap) = model.users_snapshot.as_ref() {
        if snap.users.len() > 1 {
            let mut sx = cx;
            for u in &snap.users {
                let active = acct.is_some_and(|a| a.uid == u.uid);
                let w = (text_width(&u.name, 13.0, 560) + 34.0).max(86.0);
                let r = Rect::new(sx, cur_y, w, 34.0);
                let hov = model.hover == Some(SettingsHit::UserSelect(u.uid));
                let bg = if active {
                palette.secondary_container
            } else if hov {
                with_alpha(palette.on_surface, 0.08)
            } else {
                palette.container
            };
            scene.round_rect(r.x, r.y, r.w, r.h, 17.0, bg);
            scene.text_anchored(
                r.cx(),
                text_vcenter(r.cy(), 13.0),
                u.name.clone(),
                13.0,
                if active { 620 } else { 520 },
                if active {
                    palette.on_secondary_container
                } else {
                    palette.on_surface
                },
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
                sx += w + 8.0;
            }
            cur_y += switcher_rect_h(model);
        }
    }

    // Hero profile card.
    let hero_h = 128.0;
    scene.outlined_round_rect(
        cx,
        cur_y,
        cw,
        hero_h,
        24.0,
        1.0,
        palette.container,
        with_alpha(palette.outline_variant, 0.45),
    );
    let av_size = 72.0;
    draw_auth_avatar(
        scene,
        &AuthAvatarSpec {
            cx: (cx + 20.0 + av_size * 0.5).round(),
            cy: (cur_y + hero_h * 0.5).round(),
            size: av_size,
            initials: &initials_of(display, username),
            image: avatar_img,
            font_size: 24.0,
            rotation_deg: 0.0,
            ring_alpha: 0.72,
            ring_color: palette.primary,
            fill_color: palette.secondary_container,
            text_color: palette.on_secondary_container,
            shape: MaterialShape::Cookie12Sided,
            pulse: 0.0,
        },
    );

    let text_x = cx + 104.0;
    let max_title_w = (cw - 130.0).max(120.0);
    scene.text(
        text_x,
        cur_y + 22.0,
        ellipsize(display, 20.0, 620, max_title_w),
        20.0,
        620,
        palette.on_surface,
        FontFamily::Sans,
    );
    let meta = format!(
        "@{}  ·  {}  ·  {}",
        username,
        if is_admin { "Administrator" } else { "Standard" },
        if current_shell.is_empty() {
            "bash"
        } else {
            shell_label(current_shell)
        }
    );
    scene.text(
        text_x,
        cur_y + 50.0,
        ellipsize(&meta, 12.5, 450, max_title_w),
        12.5,
        450,
        palette.on_surface_variant,
        FontFamily::Sans,
    );

    let btn_y = cur_y + hero_h - 48.0;
    let change_rect = Rect::new(text_x, btn_y, 136.0, 34.0);
    let change_hov = model.hover == Some(SettingsHit::UserChangePhoto);
    scene.round_rect(
        change_rect.x,
        change_rect.y,
        change_rect.w,
        change_rect.h,
        17.0,
        if change_hov {
            palette.secondary_container
        } else {
            palette.primary
        },
    );
    scene.text_anchored(
        change_rect.cx(),
        text_vcenter(change_rect.cy(), 13.0),
        "Change photo",
        13.0,
        580,
        if change_hov {
            palette.on_secondary_container
        } else {
            palette.on_primary
        },
        FontFamily::Sans,
        TextAnchor::Center,
    );

    if has_avatar {
        let rem_rect = Rect::new(change_rect.right() + 8.0, btn_y, 92.0, 34.0);
        let rem_hov = model.hover == Some(SettingsHit::UserRemovePhoto);
        scene.outlined_round_rect(
            rem_rect.x,
            rem_rect.y,
            rem_rect.w,
            rem_rect.h,
            17.0,
            1.0,
            if rem_hov {
                with_alpha(palette.on_surface, 0.08)
            } else {
                [0.0; 4]
            },
            with_alpha(palette.outline, 0.6),
        );
        scene.text_anchored(
            rem_rect.cx(),
            text_vcenter(rem_rect.cy(), 13.0),
            "Remove",
            13.0,
            540,
            palette.on_surface,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    cur_y += hero_h + 16.0;

    // Account details card.
    let has_status = model.users_status.is_some();
    let details_h = 44.0 + 52.0 + 52.0 + if has_status { 28.0 } else { 0.0 };
    scene.outlined_round_rect(
        cx,
        cur_y,
        cw,
        details_h,
        24.0,
        1.0,
        palette.container,
        with_alpha(palette.outline_variant, 0.45),
    );
    scene.text(
        cx + 20.0,
        cur_y + 14.0,
        "Account details",
        TypeRole::LabelLarge.authored_px(),
        600,
        palette.on_surface_variant,
        FontFamily::Sans,
    );

    let role_row_y = cur_y + 44.0;
    scene.text(
        cx + 20.0,
        text_vcenter(role_row_y + 16.0, 14.0),
        "Account type",
        14.0,
        520,
        palette.on_surface,
        FontFamily::Sans,
    );
    let role_w = 108.0;
    for (idx, (lbl, target_admin)) in [("Standard", false), ("Administrator", true)]
        .into_iter()
        .enumerate()
    {
        let r = Rect::new(
            cx + cw - 20.0 - (2 - idx) as f32 * (role_w + 6.0) + 6.0,
            role_row_y,
            role_w,
            32.0,
        );
        let active = is_admin == target_admin;
        let hov = model.hover == Some(SettingsHit::UserSetAdmin(target_admin));
        scene.round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            16.0,
            if active {
                palette.primary
            } else if hov {
                with_alpha(palette.on_surface, 0.10)
            } else {
                palette.container_high
            },
        );
        scene.text_anchored(
            r.cx(),
            text_vcenter(r.cy(), 12.5),
            lbl,
            12.5,
            if active { 600 } else { 520 },
            if active {
                palette.on_primary
            } else {
                palette.on_surface
            },
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    let shell_y = role_row_y + 52.0;
    scene.text(
        cx + 20.0,
        text_vcenter(shell_y + 16.0, 14.0),
        "Login shell",
        14.0,
        520,
        palette.on_surface,
        FontFamily::Sans,
    );
    let shells: &[String] = model
        .users_snapshot
        .as_ref()
        .map_or(&[], |s| s.shells.as_slice());
    let mut sx = cx + cw - 20.0;
    for (idx, sh) in shells.iter().enumerate().rev().take(5) {
        let lbl = shell_label(sh);
        let w = (text_width(lbl, 12.5, 560) + 28.0).max(58.0);
        sx -= w;
        let r = Rect::new(sx, shell_y, w, 32.0);
        let active = sh == current_shell;
        let hov = model.hover == Some(SettingsHit::UserSetShell(idx));
        scene.round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            16.0,
            if active {
                palette.primary
            } else if hov {
                with_alpha(palette.on_surface, 0.10)
            } else {
                palette.container_high
            },
        );
        scene.text_anchored(
            r.cx(),
            text_vcenter(r.cy(), 12.5),
            lbl,
            12.5,
            if active { 600 } else { 520 },
            if active {
                palette.on_primary
            } else {
                palette.on_surface
            },
            FontFamily::Sans,
            TextAnchor::Center,
        );
        sx -= 6.0;
    }

    if let Some((msg, is_err)) = model.users_status.as_ref() {
        scene.text(
            cx + 20.0,
            shell_y + 42.0,
            ellipsize(msg, 12.0, 500, cw - 40.0),
            12.0,
            500,
            if *is_err {
                palette.error
            } else {
                palette.primary
            },
            FontFamily::Sans,
        );
    }

    cur_y += details_h + 16.0;

    // Login options card (global prefs).
    let opts: [(&'static str, &'static str, bool); 4] = [
        ("Show full names", "usersShowFullName", true),
        ("Profile pictures", "usersAvatars", true),
        ("Automatic login", "usersAutoLogin", false),
        ("Guest session", "usersGuest", false),
    ];
    let opt_h = 42.0 + opts.len() as f32 * 48.0 + 6.0;
    scene.outlined_round_rect(
        cx,
        cur_y,
        cw,
        opt_h,
        24.0,
        1.0,
        palette.container,
        with_alpha(palette.outline_variant, 0.45),
    );
    scene.text(
        cx + 20.0,
        cur_y + 14.0,
        "Login options",
        TypeRole::LabelLarge.authored_px(),
        600,
        palette.on_surface_variant,
        FontFamily::Sans,
    );
    for (i, (label, key, default_val)) in opts.into_iter().enumerate() {
        let ry = cur_y + 42.0 + i as f32 * 48.0;
        let hit = SettingsHit::PrefToggle(key);
        let hov = model.hover == Some(hit);
        if hov {
            scene.round_rect(cx + 8.0, ry, cw - 16.0, 44.0, 12.0, with_alpha(palette.on_surface, 0.06));
        }
        let on = model
            .pref_extra
            .get(key)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(default_val);
        scene.text(
            cx + 20.0,
            text_vcenter(ry + 22.0, 14.0),
            label,
            14.0,
            520,
            palette.on_surface,
            FontFamily::Sans,
        );
        let tw = 44.0;
        let th = 24.0;
        let tx = cx + cw - 20.0 - tw;
        let ty = ry + (44.0 - th) * 0.5;
        scene.round_rect(
            tx,
            ty,
            tw,
            th,
            12.0,
            if on {
                palette.primary
            } else {
                palette.container_highest
            },
        );
        let knob_d = if on { 18.0 } else { 14.0 };
        let knob_x = if on { tx + tw - 3.0 - knob_d } else { tx + 5.0 };
        let knob_y = ty + (th - knob_d) * 0.5;
        scene.round_rect(
            knob_x,
            knob_y,
            knob_d,
            knob_d,
            knob_d * 0.5,
            if on {
                palette.on_primary
            } else {
                palette.outline
            },
        );
        let _ = icon_vcenter;
    }

    cur_y + opt_h + 24.0
}
