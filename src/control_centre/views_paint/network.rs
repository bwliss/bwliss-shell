// SPDX-License-Identifier: MPL-2.0
//! Wi-Fi, Bluetooth and password subview painting.

use super::super::capped_text;
use super::controls::{paint_icon_button, paint_text_button};
use super::*;
use crate::render::paint::paint_inline_text_edit;

pub fn paint_wifi(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
    anim: &ControlCentreAnim,
) {
    let sub = &layout.subview;
    let content_x = sub.header.x;
    let content_w = sub.header.w;
    if let Some(scan) = sub.scan {
        let target = ControlCentreTarget::WifiScan;
        let scanning = model.wifi_scanning;
        let busy = scanning || model.wifi_loading;
        let radius = scan.h * 0.5;
        scene.round_rect(
            scan.x,
            scan.y,
            scan.w,
            scan.h,
            radius,
            if busy {
                color_alpha(rgba(theme.secondary_container, 1.0), 0.9)
            } else {
                color_alpha(rgba(theme.surface_container_high, 1.0), 0.88)
            },
        );
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(
                scan.x,
                scan.y,
                scan.w,
                scan.h,
                radius,
                rgba(theme.on_surface, alpha),
            );
        }
        focus_outline(scene, scan, &target, model, theme, radius);
        if busy {
            scene.loading_indicator(
                scan.x + look.dp(19.0),
                scan.cy(),
                look.dp(24.0),
                anim.loading_t(),
                rgba(theme.on_secondary_container, 1.0),
                None,
            );
        } else {
            draw_icon(
                scene,
                rect(
                    scan.x + look.dp(10.0),
                    scan.cy() - look.dp(9.0),
                    look.dp(18.0),
                    look.dp(18.0),
                ),
                "wifi",
                look.dp(16.0),
                rgba(theme.on_surface, 1.0),
            );
        }
        scene.text(
            scan.x + look.dp(36.0),
            text_vcenter(scan.cy(), look.fs(11.5).max(9.5)),
            if scanning {
                "Scanning…"
            } else if model.wifi_loading {
                "Loading networks…"
            } else {
                "Scan for networks"
            },
            look.fs(11.5).max(9.5),
            550,
            if busy {
                rgba(theme.on_secondary_container, 1.0)
            } else {
                rgba(theme.on_surface, 1.0)
            },
            FontFamily::Sans,
        );
    }
    if let Some(password) = sub.password.as_ref() {
        let reveal_t = anim.password_reveal().clamp(0.0, 1.0);
        if reveal_t >= 0.995 {
            paint_password(scene, model, theme, look, password);
        } else {
            let mut pw_scene = Scene::new([0.0; 4]);
            paint_password(&mut pw_scene, model, theme, look, password);
            scene.append_transformed(&pw_scene, (0.0, (1.0 - reveal_t) * -look.dp(10.0)), reveal_t);
        }
    }
    let label_size = look.fs(10.0).max(8.0);
    if let Some(err) = model.wifi_error.as_ref() {
        let y = sub
            .password
            .map(|p| p.card.bottom() + 2.0)
            .or_else(|| sub.scan.map(|s| s.bottom() + 2.0))
            .unwrap_or(sub.header.bottom() + 4.0);
        scene.text(
            content_x + look.dp(4.0),
            y,
            capped_text(err, content_w, label_size),
            label_size,
            500,
            rgba(theme.error, 1.0),
            FontFamily::Sans,
        );
    }
    if !model.wifi_checked() || model.wifi_networks.is_empty() {
        let top_y = sub
            .password
            .map(|p| p.card.bottom() + look.dp(14.0))
            .or_else(|| sub.scan.map(|s| s.bottom() + look.dp(14.0)))
            .unwrap_or(sub.header.bottom() + look.dp(18.0));
        let cx = content_x + content_w * 0.5;
        let label_text = if !model.wifi_checked() {
            "Wi-Fi is off"
        } else if model.wifi_scanning {
            "Scanning for networks…"
        } else if model.wifi_loading {
            "Loading networks…"
        } else {
            "No networks found"
        };
        scene.text_anchored(
            cx,
            top_y + look.dp(10.0),
            label_text,
            look.fs(12.5).max(10.5),
            600,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        let icon_y = top_y + look.dp(46.0);
        if model.wifi_checked() && (model.wifi_scanning || model.wifi_loading) {
            scene.loading_indicator(
                cx,
                icon_y,
                look.dp(32.0),
                anim.loading_t(),
                rgba(theme.primary, 1.0),
                None,
            );
        } else {
            let icon_size = look.dp(34.0).max(26.0);
            draw_icon(
                scene,
                rect(
                    cx - icon_size * 0.5,
                    icon_y - icon_size * 0.5,
                    icon_size,
                    icon_size,
                ),
                if !model.wifi_checked() {
                    "wifi_off"
                } else {
                    "wifi_find"
                },
                look.dp(28.0).max(22.0),
                color_alpha(rgba(theme.on_surface_variant, 1.0), 0.7),
            );
        }
        return;
    }
    for row in &sub.rows {
        // Cull rows far outside the panel: shaping/rasterizing every
        // discovered network on first paint froze the panel for
        // seconds in busy RF environments (once per session).
        if row.rect.bottom() < layout.panel.y - 80.0 || row.rect.y > layout.panel.bottom() + 80.0 {
            continue;
        }
        let Some(network) = model.wifi_networks.get(row.index) else {
            continue;
        };
        let primary_target = ControlCentreTarget::WifiNetwork(row.index);
        let is_pressed = model.pressed_target.as_ref() == Some(&primary_target);
        let is_hovered = model.hover_target.as_ref() == Some(&primary_target);
        let press_t = if is_pressed {
            anim.network_row_press().clamp(0.0, 1.2)
        } else {
            0.0
        };
        let base_r = look.rad(14.0).max(10.0);
        let press_r = look.rad(8.0).max(5.0);
        let radius = (base_r + (press_r - base_r) * press_t).clamp(press_r, base_r);
        if network.connected || network.connecting {
            scene.round_rect(
                row.rect.x,
                row.rect.y,
                row.rect.w,
                row.rect.h,
                radius,
                color_alpha(
                    rgba(theme.secondary_container, 1.0),
                    if network.connecting { 0.44 } else { 0.36 },
                ),
            );
        }
        if let Some(alpha) = target_state(model, &primary_target) {
            scene.round_rect(
                row.rect.x,
                row.rect.y,
                row.rect.w,
                row.rect.h,
                radius,
                rgba(theme.on_surface, alpha * if is_pressed { 1.15 } else { 0.75 }),
            );
        }
        focus_outline(scene, row.rect, &primary_target, model, theme, radius);
        let icon_scale = if is_pressed {
            0.9
        } else if is_hovered {
            1.06
        } else {
            1.0
        };
        let icon_size = look.dp(30.0).max(24.0) * icon_scale;
        let icon_rect = rect(
            row.rect.x + look.dp(10.0) + (look.dp(30.0).max(24.0) - icon_size) * 0.5,
            row.rect.cy() - icon_size * 0.5,
            icon_size,
            icon_size,
        );
        scene.circle(
            icon_rect.cx(),
            icon_rect.cy(),
            icon_size * 0.5,
            if network.connected || network.connecting {
                color_alpha(rgba(theme.primary, 1.0), 0.22)
            } else {
                color_alpha(rgba(theme.on_surface, 1.0), 0.08)
            },
        );
        if network.connecting {
            scene.loading_indicator(
                icon_rect.cx(),
                icon_rect.cy(),
                (icon_size * 0.8).max(16.0),
                anim.loading_t(),
                rgba(theme.primary, 1.0),
                None,
            );
        } else {
            draw_icon(
                scene,
                icon_rect,
                network.signal_glyph(),
                look.dp(17.0).max(13.0) * icon_scale,
                if network.connected {
                    rgba(theme.primary, 1.0)
                } else {
                    rgba(theme.on_surface_variant, 1.0)
                },
            );
        }
        let name_x = icon_rect.right() + look.dp(10.0);
        let right_limit = row
            .secondary
            .map(|s| s.x)
            .unwrap_or(row.rect.right() - look.dp(8.0));
        let name_w = (right_limit - name_x - look.dp(6.0)).max(30.0);
        let name_size = look.fs(12.5).max(10.0);
        // Inside the Wi-Fi tab the network name is always shown (the
        // hide-name preference only applies outside this tab: home
        // tile, widgets, lockscreen).
        let row_name = network.ssid.clone();
        scene.text(
            name_x,
            row.rect.cy() - line_height(name_size) * 0.75,
            capped_text(&row_name, name_w, name_size),
            name_size,
            600,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        let subtitle = if network.connecting {
            "Connecting…".to_owned()
        } else if network.connected {
            format!(
                "Connected · {} · {}%",
                network.strength_label(),
                network.signal_percent()
            )
        } else if network.known {
            format!("Saved · {}", network.strength_label())
        } else if network.secured {
            format!("{} · Secured", network.strength_label())
        } else {
            format!("{} · Open", network.strength_label())
        };
        let sub_size = look.fs(9.5).max(8.0);
        scene.text(
            name_x,
            row.rect.cy() + look.dp(2.0),
            capped_text(&subtitle, name_w, sub_size),
            sub_size,
            450,
            if network.connected {
                rgba(theme.primary, 1.0)
            } else {
                rgba(theme.on_surface_variant, 1.0)
            },
            FontFamily::Sans,
        );
        if let Some(secondary) = row.secondary {
            let forget_target = ControlCentreTarget::WifiForget(row.index);
            paint_icon_button(
                scene,
                secondary,
                "Forget",
                None,
                model,
                &forget_target,
                theme,
                look,
            );
        }
    }
}

pub fn paint_password(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    password: &PasswordLayout,
) {
    let prompt = model.wifi_password.as_ref();
    scene.round_rect(
        password.card.x,
        password.card.y,
        password.card.w,
        password.card.h,
        look.rad(16.0).max(10.0),
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.92),
    );
    scene.text(
        password.label_x,
        password.label_y,
        format!(
            "Password for {}",
            capped_text(
                prompt.map(|p| p.ssid.as_str()).unwrap_or("network"),
                password.card.w - look.dp(20.0),
                look.fs(11.0).max(9.0)
            )
        ),
        look.fs(11.0).max(9.0),
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    let field_target = ControlCentreTarget::WifiPasswordField;
    let is_focused = focused(model, &field_target);
    let field_radius = password.input.h * 0.5;
    if is_focused {
        scene.round_rect(
            password.input.x - look.dp(2.0),
            password.input.y - look.dp(2.0),
            password.input.w + look.dp(4.0),
            password.input.h + look.dp(4.0),
            field_radius + look.dp(2.0),
            color_alpha(rgba(theme.primary, 1.0), 0.16),
        );
    }
    scene.outlined_round_rect(
        password.input.x,
        password.input.y,
        password.input.w,
        password.input.h,
        field_radius,
        if is_focused { 1.75 } else { 1.25 },
        rgba(theme.surface_container_highest, 0.94),
        if is_focused {
            rgba(theme.primary, 1.0)
        } else {
            color_alpha(rgba(theme.outline_variant, 1.0), 0.75)
        },
    );
    let field_size = look.fs(11.5).max(9.5);
    let inner_x = password.input.x + look.dp(12.0);
    let inner_w = (password.input.w - look.dp(24.0)).max(20.0);
    match prompt {
        Some(p) if !p.reveal && !p.input.is_empty() => {
            // Match the lockscreen's shared geometric password beads.
            let count = p.input.chars().count().min(32);
            let bead_size = (password.input.h * 0.28).clamp(6.0, 9.0);
            let gap = (bead_size * 0.65).max(4.0);
            let step = bead_size + gap;
            let max_visible = (inner_w / step).floor().max(1.0) as usize;
            let start = count.saturating_sub(max_visible);
            let visible = count - start;
            for i in 0..visible {
                let bx = inner_x + i as f32 * step;
                let by = password.input.cy() - bead_size * 0.5;
                let r = match (start + i) % 3 {
                    0 => bead_size * 0.5,
                    1 => bead_size * 0.28,
                    _ => bead_size * 0.38,
                };
                scene.round_rect(
                    bx,
                    by,
                    bead_size,
                    bead_size,
                    r,
                    rgba(theme.primary, 1.0),
                );
            }
            if model.caret_visible && is_focused {
                let caret_x =
                    (inner_x + visible as f32 * step + 1.0).min(inner_x + inner_w - 1.5);
                let caret_h = (password.input.h * 0.5).max(12.0);
                scene.round_rect(
                    caret_x,
                    password.input.cy() - caret_h * 0.5,
                    1.6,
                    caret_h,
                    0.8,
                    rgba(theme.primary, 1.0),
                );
            }
        }
        Some(p) => {
            paint_inline_text_edit(
                scene,
                &p.input,
                p.input_cursor,
                p.input_anchor,
                inner_x,
                password.input.cy(),
                field_size,
                500,
                inner_w,
                "Enter password",
                rgba(theme.on_surface, 1.0),
                rgba(theme.on_surface_variant, 0.7),
                color_alpha(rgba(theme.primary, 1.0), 0.35),
                rgba(theme.primary, 1.0),
                model.caret_visible && is_focused,
            );
        }
        None => {
            paint_inline_text_edit(
                scene,
                "",
                0,
                0,
                inner_x,
                password.input.cy(),
                field_size,
                500,
                inner_w,
                "Enter password",
                rgba(theme.on_surface, 1.0),
                rgba(theme.on_surface_variant, 0.7),
                color_alpha(rgba(theme.primary, 1.0), 0.35),
                rgba(theme.primary, 1.0),
                model.caret_visible && is_focused,
            );
        }
    }
    let reveal_target = ControlCentreTarget::WifiPasswordReveal;
    if let Some(alpha) = target_state(model, &reveal_target) {
        scene.circle(
            password.reveal.cx(),
            password.reveal.cy(),
            password.reveal.w * 0.42,
            rgba(theme.on_surface, alpha),
        );
    }
    draw_icon(
        scene,
        password.reveal,
        match prompt {
            Some(p) if p.reveal => "visibility_off",
            _ => "visibility",
        },
        look.dp(17.0).max(13.0),
        rgba(theme.on_surface_variant, 1.0),
    );
    if let Some(prompt) = prompt {
        if let Some(error) = prompt.error.as_ref() {
            scene.text(
                password.card.x + look.dp(10.0),
                password.error_y,
                capped_text(
                    error,
                    password.card.w - look.dp(20.0),
                    look.fs(9.5).max(8.0),
                ),
                look.fs(9.5).max(8.0),
                500,
                rgba(theme.error, 1.0),
                FontFamily::Sans,
            );
        }
    }
    let cancel_target = ControlCentreTarget::WifiPasswordCancel;
    let submit_target = ControlCentreTarget::WifiPasswordSubmit;
    paint_text_button(
        scene,
        password.cancel,
        "Cancel",
        model,
        &cancel_target,
        theme,
        look,
        false,
    );
    paint_text_button(
        scene,
        password.submit,
        "Connect",
        model,
        &submit_target,
        theme,
        look,
        true,
    );
}

pub fn paint_bluetooth(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
    anim: &ControlCentreAnim,
) {
    let sub = &layout.subview;
    let content_x = sub.header.x;
    let content_w = sub.header.w;
    if let Some(scan) = sub.scan {
        let target = ControlCentreTarget::BluetoothScan;
        let scanning = model.bluetooth_discovering;
        let busy = scanning || model.bluetooth_loading;
        let radius = scan.h * 0.5;
        scene.round_rect(
            scan.x,
            scan.y,
            scan.w,
            scan.h,
            radius,
            if busy {
                color_alpha(rgba(theme.secondary_container, 1.0), 0.9)
            } else {
                color_alpha(rgba(theme.surface_container_high, 1.0), 0.88)
            },
        );
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(
                scan.x,
                scan.y,
                scan.w,
                scan.h,
                radius,
                rgba(theme.on_surface, alpha),
            );
        }
        focus_outline(scene, scan, &target, model, theme, radius);
        if busy {
            scene.loading_indicator(
                scan.x + look.dp(19.0),
                scan.cy(),
                look.dp(24.0),
                anim.loading_t(),
                rgba(theme.on_secondary_container, 1.0),
                None,
            );
        } else {
            draw_icon(
                scene,
                rect(
                    scan.x + look.dp(10.0),
                    scan.cy() - look.dp(9.0),
                    look.dp(18.0),
                    look.dp(18.0),
                ),
                "bluetooth_searching",
                look.dp(16.0),
                rgba(theme.on_surface, 1.0),
            );
        }
        scene.text(
            scan.x + look.dp(36.0),
            text_vcenter(scan.cy(), look.fs(11.5).max(9.5)),
            if scanning {
                "Scanning…"
            } else if model.bluetooth_loading {
                "Loading devices…"
            } else {
                "Scan for devices"
            },
            look.fs(11.5).max(9.5),
            550,
            if busy {
                rgba(theme.on_secondary_container, 1.0)
            } else {
                rgba(theme.on_surface, 1.0)
            },
            FontFamily::Sans,
        );
    }
    if !model.bluetooth_checked() || model.bluetooth_devices.is_empty() {
        let top_y = sub
            .scan
            .map(|s| s.bottom() + look.dp(14.0))
            .unwrap_or(sub.header.bottom() + look.dp(18.0));
        let cx = content_x + content_w * 0.5;
        let label_text = if !model.bluetooth_checked() {
            "Bluetooth is off"
        } else if model.bluetooth_discovering {
            "Scanning for devices…"
        } else if model.bluetooth_loading {
            "Loading devices…"
        } else {
            "No Bluetooth devices"
        };
        scene.text_anchored(
            cx,
            top_y + look.dp(10.0),
            label_text,
            look.fs(12.5).max(10.5),
            600,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        let icon_y = top_y + look.dp(46.0);
        if model.bluetooth_checked() && (model.bluetooth_discovering || model.bluetooth_loading) {
            scene.loading_indicator(
                cx,
                icon_y,
                look.dp(32.0),
                anim.loading_t(),
                rgba(theme.primary, 1.0),
                None,
            );
        } else {
            let icon_size = look.dp(34.0).max(26.0);
            draw_icon(
                scene,
                rect(
                    cx - icon_size * 0.5,
                    icon_y - icon_size * 0.5,
                    icon_size,
                    icon_size,
                ),
                if !model.bluetooth_checked() {
                    "bluetooth_disabled"
                } else {
                    "bluetooth_searching"
                },
                look.dp(28.0).max(22.0),
                color_alpha(rgba(theme.on_surface_variant, 1.0), 0.7),
            );
        }
        return;
    }
    for row in &sub.rows {
        // Cull rows far outside the panel (see the Wi-Fi list): first
        // Bluetooth paint shaped/rasterized every discovered device.
        if row.rect.bottom() < layout.panel.y - 80.0 || row.rect.y > layout.panel.bottom() + 80.0 {
            continue;
        }
        let Some(device) = model.bluetooth_devices.get(row.index) else {
            continue;
        };
        let target = ControlCentreTarget::BluetoothDevice(row.index);
        let is_pressed = model.pressed_target.as_ref() == Some(&target);
        let is_hovered = model.hover_target.as_ref() == Some(&target);
        let busy = device.connecting || device.pairing;
        let press_t = if is_pressed {
            anim.network_row_press().clamp(0.0, 1.2)
        } else {
            0.0
        };
        let base_r = look.rad(14.0).max(10.0);
        let press_r = look.rad(8.0).max(5.0);
        let radius = (base_r + (press_r - base_r) * press_t).clamp(press_r, base_r);
        if device.connected || busy {
            scene.round_rect(
                row.rect.x,
                row.rect.y,
                row.rect.w,
                row.rect.h,
                radius,
                color_alpha(
                    rgba(theme.secondary_container, 1.0),
                    if busy { 0.44 } else { 0.36 },
                ),
            );
        }
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(
                row.rect.x,
                row.rect.y,
                row.rect.w,
                row.rect.h,
                radius,
                rgba(theme.on_surface, alpha * if is_pressed { 1.1 } else { 0.65 }),
            );
        }
        focus_outline(scene, row.rect, &target, model, theme, radius);
        let icon_scale = if is_pressed {
            0.9
        } else if is_hovered {
            1.06
        } else {
            1.0
        };
        let icon_size = look.dp(30.0).max(24.0) * icon_scale;
        let icon_rect = rect(
            row.rect.x + look.dp(10.0) + (look.dp(30.0).max(24.0) - icon_size) * 0.5,
            row.rect.cy() - icon_size * 0.5,
            icon_size,
            icon_size,
        );
        scene.circle(
            icon_rect.cx(),
            icon_rect.cy(),
            icon_size * 0.5,
            if device.connected || busy {
                color_alpha(rgba(theme.primary, 1.0), 0.22)
            } else {
                color_alpha(rgba(theme.on_surface, 1.0), 0.08)
            },
        );
        if busy {
            scene.loading_indicator(
                icon_rect.cx(),
                icon_rect.cy(),
                (icon_size * 0.8).max(16.0),
                anim.loading_t(),
                rgba(theme.primary, 1.0),
                None,
            );
        } else {
            draw_icon(
                scene,
                icon_rect,
                device.glyph(),
                look.dp(17.0).max(13.0) * icon_scale,
                if device.connected {
                    rgba(theme.primary, 1.0)
                } else {
                    rgba(theme.on_surface_variant, 1.0)
                },
            );
        }
        let name_x = icon_rect.right() + look.dp(10.0);
        let right_limit = row
            .tertiary
            .or(row.secondary)
            .map(|r| r.x)
            .unwrap_or(row.rect.right() - look.dp(8.0));
        let name_w = (right_limit - name_x - look.dp(6.0)).max(30.0);
        let name_size = look.fs(12.5).max(10.0);
        scene.text(
            name_x,
            row.rect.cy() - line_height(name_size) * 0.75,
            capped_text(device.display_name(), name_w, name_size),
            name_size,
            600,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        let sub_size = look.fs(9.5).max(8.0);
        scene.text(
            name_x,
            row.rect.cy() + look.dp(2.0),
            capped_text(&device.status_text(), name_w, sub_size),
            sub_size,
            450,
            if device.connected {
                rgba(theme.primary, 1.0)
            } else {
                rgba(theme.on_surface_variant, 1.0)
            },
            FontFamily::Sans,
        );
        if let Some(secondary) = row.secondary {
            let action_target = if !device.paired {
                ControlCentreTarget::BluetoothPair(row.index)
            } else if device.connected {
                ControlCentreTarget::BluetoothDisconnect(row.index)
            } else {
                ControlCentreTarget::BluetoothConnect(row.index)
            };
            let label = if !device.paired {
                "Pair"
            } else if device.connected {
                "Disconnect"
            } else {
                "Connect"
            };
            paint_icon_button(
                scene,
                secondary,
                label,
                None,
                model,
                &action_target,
                theme,
                look,
            );
        }
        if let Some(tertiary) = row.tertiary {
            let forget_target = ControlCentreTarget::BluetoothForget(row.index);
            paint_icon_button(
                scene,
                tertiary,
                "",
                Some("delete"),
                model,
                &forget_target,
                theme,
                look,
            );
        }
    }
}
