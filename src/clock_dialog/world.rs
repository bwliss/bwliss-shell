// SPDX-License-Identifier: LicenseRef-Unknown

//! The World clock page painter for the clock dialog.

use super::*;

pub fn paint_world(
    scene: &mut Scene,
    hits: &mut Vec<(Rect, ClockHit)>,
    vp: Rect,
    state: &ClockDialogState,
    now: DateTime,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let gap = look.dp(12.0);
    let cols = 3usize;
    let cw = (vp.w - gap * (cols - 1) as f32) / cols as f32;
    let ch = look.dp(128.0);
    let card_r = look.rad(28.0);
    let card_glass = look.glass_alpha.clamp(0.84, 0.96);
    let local_off = local_utc_offset_minutes(
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
    );
    let unix_now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);

    for (idx, tz) in state.zones.iter().take(6).enumerate() {
        let row = (idx / cols) as f32;
        let col = (idx % cols) as f32;
        let card = Rect {
            x: vp.x + col * (cw + gap),
            y: vp.y + row * (ch + gap),
            w: cw,
            h: ch,
        };
        let off_min = WORLD_PRESETS
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(tz))
            .map_or(0, |(_, off)| *off);
        let zt = DateTime::from_unix(unix_now, off_min);
        let is_night = zt.hour < 6 || zt.hour >= 20;
        let bg = if is_night {
            rgba(theme.surface_container_high, card_glass)
        } else {
            rgba(theme.secondary_container, card_glass)
        };
        let ink = if is_night {
            rgba(theme.on_surface, 1.0)
        } else {
            rgba(theme.on_secondary_container, 1.0)
        };
        scene.round_rect(card.x, card.y, card.w, card.h, card_r, bg);
        let (region, city) = tz.split_once('/').unwrap_or(("UTC", tz.as_str()));
        let city_pretty = city.replace('_', " ");
        scene.text(card.x + look.dp(16.0), card.y + look.dp(16.0), city_pretty, look.fs(14.0), 600, ink, FontFamily::Display);
        scene.text(card.x + look.dp(16.0), card.y + look.dp(34.0), region, look.fs(11.5), 420, with_alpha(ink, 0.7), FontFamily::Sans);

        // Mini analog clock badge.
        let cs = look.dp(42.0);
        let mcx = card.right() - look.dp(14.0) - cs * 0.5;
        let mcy = card.y + look.dp(14.0) + cs * 0.5;
        scene.material_shape(mcx - cs * 0.5, mcy - cs * 0.5, cs, cs, MaterialShape::Cookie9Sided, with_alpha(ink, 0.12));
        let h_ang = -FRAC_PI_2 + ((zt.hour % 12) as f32 + zt.minute as f32 / 60.0) / 12.0 * TAU;
        let m_ang = -FRAC_PI_2 + (zt.minute as f32 / 60.0) * TAU;
        for (len, thick, ang, col_ink) in [
            (look.dp(11.0), look.dp(2.5), h_ang, ink),
            (look.dp(15.0), look.dp(2.0), m_ang, rgba(theme.primary, 1.0)),
        ] {
            let hx = mcx + ang.cos() * len * 0.5;
            let hy = mcy + ang.sin() * len * 0.5;
            scene.round_rect(hx - thick * 0.5, hy - thick * 0.5, thick, thick, thick * 0.5, col_ink);
            scene.circle(mcx + ang.cos() * len, mcy + ang.sin() * len, thick * 0.5, col_ink);
        }
        scene.circle(mcx, mcy, look.dp(2.5), ink);

        let diff_min = off_min - local_off;
        let day_tag = if zt.day > now.day || zt.month > now.month {
            "Tomorrow"
        } else if zt.day < now.day || zt.month < now.month {
            "Yesterday"
        } else {
            "Today"
        };
        let off_str = if diff_min == 0 {
            "Same time".to_owned()
        } else {
            let sign = if diff_min > 0 { "+" } else { "−" };
            let abs = diff_min.abs();
            format!("{day_tag} · {sign}{} h", abs / 60)
        };
        scene.text(
            card.x + look.dp(16.0),
            card.bottom() - look.dp(46.0),
            format_clock_hm(zt.hour, zt.minute, look.bar.clock_24h),
            look.fs(22.0),
            620,
            ink,
            FontFamily::Mono,
        );
        scene.text(card.x + look.dp(16.0), card.bottom() - look.dp(20.0), off_str, look.fs(11.5), 480, with_alpha(ink, 0.78), FontFamily::Sans);
        let rm_r = Rect { x: card.right() - look.dp(34.0), y: card.bottom() - look.dp(34.0), w: look.dp(26.0), h: look.dp(26.0) };
        let rm_hit = ClockHit::WorldRemove(tz.clone());
        state_overlay(scene, rm_r, look.dp(13.0), theme, &rm_hit, state);
        scene.text_anchored(rm_r.cx(), text_vcenter(rm_r.cy(), look.dp(15.0)), "close", look.dp(15.0), 400, with_alpha(ink, 0.65), FontFamily::Icons, TextAnchor::Center);
        hits.push((rm_r, rm_hit));
    }

    // Quick-add row at the bottom for remaining cities.
    let add_y = vp.bottom() - look.dp(44.0);
    let mut ax = vp.x;
    for (name, _) in WORLD_PRESETS.iter().filter(|(n, _)| !state.zones.iter().any(|z| z == n)).take(5) {
        let city = name.split('/').nth(1).unwrap_or(name).replace('_', " ");
        let bw = look.dp(34.0) + city.chars().count() as f32 * look.fs(12.0) * 0.56;
        if ax + bw > vp.right() {
            break;
        }
        let br = Rect { x: ax, y: add_y, w: bw, h: look.dp(34.0) };
        let hit = ClockHit::WorldAddPreset((*name).to_owned());
        scene.round_rect(br.x, br.y, br.w, br.h, look.dp(17.0), rgba(theme.surface_container_high, card_glass));
        state_overlay(scene, br, look.dp(17.0), theme, &hit, state);
        scene.text_anchored(br.cx(), text_vcenter(br.cy(), look.fs(12.0)), format!("+ {city}"), look.fs(12.0), 560, rgba(theme.primary, 1.0), FontFamily::Sans, TextAnchor::Center);
        hits.push((br, hit));
        ax += bw + look.dp(8.0);
    }
}
