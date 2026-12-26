// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::render::icon_vcenter;

fn overlaps(r: Rect, vp: Rect) -> bool {
    r.right() > vp.x && r.bottom() > vp.y && r.x < vp.right() && r.y < vp.bottom()
}

fn fit_paint_text(text: &str, max_w: f32, fs: f32) -> String {
    let char_w = fs * 0.62;
    if max_w <= 0.0 || text.chars().count() as f32 * char_w <= max_w {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut width = char_w;
    for ch in text.chars() {
        if width + char_w > max_w {
            break;
        }
        out.push(ch);
        width += char_w;
    }
    out.push('…');
    out
}

fn draw_hand(scene: &mut Scene, cx: f32, cy: f32, angle: f32, len: f32, thick: f32, color: Rgba) {
    let dir = (angle.sin(), -angle.cos());
    let perp = (-dir.1, dir.0);
    let half = thick * 0.5;
    let base = (cx - dir.0 * half, cy - dir.1 * half);
    let tip = (cx + dir.0 * len, cy + dir.1 * len);

    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(24);
    pts.push((base.0 - perp.0 * half, base.1 - perp.1 * half));
    pts.push((tip.0 - perp.0 * half, tip.1 - perp.1 * half));
    const CAP_STEPS: usize = 16;

    for i in 1..CAP_STEPS {
        let phi = angle - std::f32::consts::FRAC_PI_2
            + (i as f32 / CAP_STEPS as f32) * std::f32::consts::PI;
        pts.push((tip.0 + phi.sin() * half, tip.1 - phi.cos() * half));
    }
    pts.push((tip.0 + perp.0 * half, tip.1 + perp.1 * half));
    pts.push((base.0 + perp.0 * half, base.1 + perp.1 * half));

    for i in 1..CAP_STEPS {
        let phi = angle
            + std::f32::consts::FRAC_PI_2
            + (i as f32 / CAP_STEPS as f32) * std::f32::consts::PI;
        pts.push((base.0 + phi.sin() * half, base.1 - phi.cos() * half));
    }
    let min_x = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
    let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let max_x = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
    let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
    let (w, h) = ((max_x - min_x).max(0.01), (max_y - min_y).max(0.01));
    let mut cubics = Vec::with_capacity(pts.len());
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        cubics.push(Cubic::straight_line(
            (a.0 - min_x) / w,
            (a.1 - min_y) / h,
            (b.0 - min_x) / w,
            (b.1 - min_y) / h,
        ));
    }
    scene.shape_outline(
        min_x,
        min_y,
        w,
        h,
        Arc::new(ShapeGeometry::new(cubics, [0.5, 0.5])),
        color,
    );
}

fn saved_card(
    scene: &mut Scene,
    hits: &mut Vec<(Rect, ClockHit)>,
    card: Rect,
    tz: &str,
    offset: Option<i32>,
    local_off: i32,
    unix_now: i64,
    now: DateTime,
    theme: &ThemePalette,
    look: &LookConfig,
    state: &ClockDialogState,
    push_hits: bool,
) {

    let card_r = look.rad(20.0);
    let card_glass = look.glass_alpha.clamp(0.84, 0.94);

    let region = tz.split('/').next().unwrap_or("UTC");
    let city = tz.rsplit('/').next().unwrap_or(tz);
    let city_pretty = city.replace('_', " ");
    let zt = offset.map(|off| DateTime::from_unix(unix_now, off));
    let is_night = zt.is_some_and(|zt| zt.hour < 6 || zt.hour >= 20);
    let (bg_rgb, ink_rgb) = if is_night || zt.is_none() {
        (theme.surface_container_high, theme.on_surface)
    } else {
        (theme.secondary_container, theme.on_secondary_container)
    };
    let bg = rgba(bg_rgb, card_glass);
    let ink = rgba(ink_rgb, 1.0);
    scene.round_rect(card.x, card.y, card.w, card.h, card_r, bg);
    let inset_x = look.dp(20.0);

    let cs = look.dp(52.0);
    let dial_x = card.right() - look.dp(16.0) - cs;
    let dial_y = card.y + look.dp(14.0);
    let mcx = dial_x + cs * 0.5;
    let mcy = dial_y + cs * 0.5;
    let text_w = (dial_x - look.dp(10.0) - (card.x + inset_x)).max(look.dp(48.0));
    let city_text = fit_paint_text(&city_pretty, text_w, look.fs(15.0));
    let region_text = fit_paint_text(region, text_w, look.fs(11.5));
    scene.text(
        card.x + inset_x,
        card.y + look.dp(18.0),
        city_text,
        look.fs(15.0),
        600,
        ink,
        FontFamily::Display,
    );
    scene.text(
        card.x + inset_x,
        card.y + look.dp(38.0),
        region_text,
        look.fs(11.5),
        420,
        with_alpha(ink, 0.7),
        FontFamily::Sans,
    );

    let dial_rgb = [
        (bg_rgb[0] as f32 + (ink_rgb[0] as f32 - bg_rgb[0] as f32) * 0.22).round() as u8,
        (bg_rgb[1] as f32 + (ink_rgb[1] as f32 - bg_rgb[1] as f32) * 0.22).round() as u8,
        (bg_rgb[2] as f32 + (ink_rgb[2] as f32 - bg_rgb[2] as f32) * 0.22).round() as u8,
    ];
    scene.material_shape(
        dial_x,
        dial_y,
        cs,
        cs,
        MaterialShape::Cookie12Sided,
        rgba(dial_rgb, 1.0),
    );
    if let Some(zt) = zt {
        let h_ang = (((zt.hour % 12) as f32 + zt.minute as f32 / 60.0) / 12.0) * TAU;

        let m_ang = (f32::from(zt.minute) * 6.0 + state.second_angle_deg() / 60.0).to_radians();
        draw_hand(scene, mcx, mcy, h_ang, cs * 0.25, cs * 0.075, ink);
        draw_hand(scene, mcx, mcy, m_ang, cs * 0.36, cs * 0.05, ink);

        let s_ang = state.second_angle_deg().to_radians();
        let sec_thick = (cs * 0.024).max(look.dp(1.0));
        let sec_color = with_alpha(ink, 0.45);
        draw_hand(scene, mcx, mcy, s_ang, cs * 0.42, sec_thick, sec_color);
        draw_hand(
            scene,
            mcx,
            mcy,
            s_ang + TAU * 0.5,
            cs * 0.08,
            sec_thick,
            sec_color,
        );
        scene.circle(mcx, mcy, cs * 0.045, ink);
    }

    let (time_text, off_str) = match (zt, offset) {
        (Some(zt), Some(off_min)) => {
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
            (
                format_clock_hm(zt.hour, zt.minute, look.bar.clock_24h),
                off_str,
            )
        }
        _ => ("–:––".to_owned(), "Looking it up…".to_owned()),
    };

    scene.text(
        card.x + inset_x,
        card.bottom() - look.dp(60.0),
        time_text,
        look.fs(23.0),
        620,
        ink,
        FontFamily::Mono,
    );
    scene.text(
        card.x + inset_x,
        card.bottom() - look.dp(32.0),
        off_str,
        look.fs(11.5),
        480,
        with_alpha(ink, 0.78),
        FontFamily::Sans,
    );

    let rm_size = look.dp(32.0);
    let rm_r = Rect {
        x: card.right() - look.dp(12.0) - rm_size,
        y: card.bottom() - look.dp(12.0) - rm_size,
        w: rm_size,
        h: rm_size,
    };
    let rm_hit = ClockHit::WorldRemove(tz.to_owned());

    if push_hits {
        state_overlay(scene, rm_r, look.dp(16.0), theme, &rm_hit, state);
    }
    scene.text_anchored(
        rm_r.cx(),
        icon_vcenter(rm_r.cy(), look.dp(17.0)),
        "close",
        look.dp(17.0),
        400,
        with_alpha(ink, 0.7),
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if push_hits {
        hits.push((rm_r, rm_hit));
    }
}

pub fn paint_world(
    scene: &mut Scene,
    under: Option<&mut Scene>,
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
    let card_glass = look.glass_alpha.clamp(0.84, 0.94);
    let unix_now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let local_off = local_utc_offset_minutes(unix_now);
    let ink = rgba(theme.on_surface, 1.0);
    let sub_ink = with_alpha(ink, 0.68);

    let slide = state.world_slide().clamp(0.0, 1.0);
    let chooser_visible = state.world_searching && (state.world_open || slide > 0.001);

    let chooser_vp = Rect {
        y: vp.y + state.world_sheet.offset(1, vp.h),
        ..vp
    };
    let settled_open = state.world_open && slide >= 0.999;
    let interactive = settled_open;
    let saved_visible = slide < 0.999;
    let uncovered = |r: Rect| !chooser_visible || r.bottom() <= chooser_vp.y;

    let header_h = look.dp(40.0);

    let edge_pad = look.dp(18.0);
    let top_pad = look.dp(12.0);
    let content_y = chooser_vp.y + top_pad + header_h + gap;
    let saved_y = vp.y + header_h + gap;

    if saved_visible {
        let saved_scene: &mut Scene = match under {
            Some(u) => u,
            None => &mut *scene,
        };
        let label = "Add a city";
        let bw = look.dp(52.0) + label.chars().count() as f32 * look.fs(13.0) * 0.56;
        let add_r = Rect {
            x: vp.x,
            y: vp.y,
            w: bw,
            h: header_h,
        };
        let add_hit = ClockHit::WorldToggleSearch;
        let add_live = uncovered(add_r);
        saved_scene.round_rect(
            add_r.x,
            add_r.y,
            add_r.w,
            add_r.h,
            look.rad(20.0),
            rgba(theme.surface_container_high, card_glass),
        );
        if add_live {
            state_overlay(saved_scene, add_r, look.rad(20.0), theme, &add_hit, state);
        }
        saved_scene.text_anchored(
            add_r.x + look.dp(20.0),
            icon_vcenter(add_r.cy(), look.dp(18.0)),
            "add",
            look.dp(18.0),
            500,
            rgba(theme.primary, 1.0),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        saved_scene.text(
            add_r.x + look.dp(36.0),
            text_vcenter(add_r.cy(), look.fs(13.0)),
            label,
            look.fs(13.0),
            580,
            rgba(theme.primary, 1.0),
            FontFamily::Sans,
        );
        if add_live {
            hits.push((add_r, add_hit));
        }

        if state.zones.is_empty() {
            saved_scene.text_anchored(
                vp.cx(),
                saved_y + look.dp(48.0),
                "No cities yet",
                look.fs(16.0),
                600,
                ink,
                FontFamily::Display,
                TextAnchor::Center,
            );
            saved_scene.text_anchored(
                vp.cx(),
                saved_y + look.dp(74.0),
                "Add a city to keep its time here",
                look.fs(12.5),
                500,
                sub_ink,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        } else {
            let ch = look.dp(140.0);
            for (idx, tz) in state.zones.iter().take(6).enumerate() {
                let row = (idx / cols) as f32;
                let col = (idx % cols) as f32;
                let card = Rect {
                    x: vp.x + col * (cw + gap),
                    y: saved_y + row * (ch + gap),
                    w: cw,
                    h: ch,
                };
                saved_card(
                    saved_scene,
                    hits,
                    card,
                    tz,
                    state.zone_offset(tz),
                    local_off,
                    unix_now,
                    now,
                    theme,
                    look,
                    state,
                    uncovered(card),
                );
            }
            if state.zones.len() > 6 {
                saved_scene.text(
                    vp.x,
                    saved_y + 2.0 * (ch + gap) + look.dp(6.0),
                    format!(
                        "+{} more saved — remove one to see it here",
                        state.zones.len() - 6
                    ),
                    look.fs(11.5),
                    480,
                    sub_ink,
                    FontFamily::Sans,
                );
            }
        }
    }

    if chooser_visible {

        let sheet_r = look.rad(20.0);
        scene.round_rect_radii(
            vp.x,
            chooser_vp.y,
            vp.w,
            vp.h,
            [sheet_r, sheet_r, 0.0, 0.0],
            rgba(theme.surface_container, 1.0),
        );

        let close_w = look.dp(40.0);
        let header_gap = look.dp(8.0);
        let close_r = Rect {
            x: chooser_vp.x + edge_pad,
            y: chooser_vp.y + top_pad,
            w: close_w,
            h: header_h,
        };
        let field = Rect {
            x: close_r.right() + header_gap,
            y: chooser_vp.y + top_pad,
            w: (chooser_vp.right() - edge_pad - close_r.right() - header_gap).max(look.dp(48.0)),
            h: header_h,
        };
        if overlaps(field, vp) {
            scene.round_rect(
                close_r.x,
                close_r.y,
                close_r.w,
                close_r.h,
                close_r.w * 0.5,
                rgba(theme.surface_container_high, card_glass),
            );
            let close_hit = ClockHit::WorldCloseSearch;
            if interactive {
                state_overlay(scene, close_r, close_r.w * 0.5, theme, &close_hit, state);
            }
            scene.round_rect(
                field.x,
                field.y,
                field.w,
                field.h,
                look.rad(20.0),
                rgba(theme.surface_container_high, card_glass),
            );
            let field_hit = ClockHit::WorldSearchField;
            state_overlay(scene, field, look.rad(20.0), theme, &field_hit, state);
            if interactive {
                hits.push((field, field_hit));
            }
            scene.text_anchored(
                field.x + look.dp(14.0),
                icon_vcenter(field.cy(), look.dp(18.0)),
                "search",
                look.dp(18.0),
                400,
                sub_ink,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            let field_text_x = field.x + look.dp(38.0);
            let field_text_w = (field.w - look.dp(48.0)).max(20.0);
            paint_inline_text_edit(
                scene,
                &state.world_query,
                state.world_cursor,
                state.world_anchor,
                field_text_x,
                field.cy(),
                look.fs(13.5),
                540,
                field_text_w,
                "Search for a city",
                ink,
                with_alpha(ink, 0.55),
                with_alpha(rgba(theme.primary, 1.0), 0.35),
                ink,
                state.caret_visible() && state.world_searching,
            );
            scene.text_anchored(
                close_r.cx(),
                icon_vcenter(close_r.cy(), look.dp(18.0)),
                "close",
                look.dp(18.0),
                400,
                sub_ink,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            if interactive {
                hits.push((close_r, close_hit));
            }
        }
    }

    if chooser_visible {

        let all = state.world_results(usize::MAX);
        let total = all.len();
        let pages = state.world_page_count().max(1);
        let page = state.world_pager.page().min(pages - 1);
        let chip_gap = look.dp(8.0);
        let city_size = look.fs(13.0);
        let sub_size = look.fs(11.0);
        let line_gap = look.dp(2.0);
        let text_block_h = line_height(city_size) + line_gap + line_height(sub_size);
        let footer_h = look.dp(18.0);
        let footer_gap = look.dp(8.0);
        let bottom_pad = edge_pad;

        let grid_avail =
            (chooser_vp.h - top_pad - header_h - gap - footer_gap - footer_h - bottom_pad).max(0.0);
        let min_chip_h = (text_block_h + look.dp(16.0)).max(look.dp(56.0));
        let max_chip_h = look.dp(72.0).max(min_chip_h);
        let chip_h = ((grid_avail - chip_gap * 3.0) / 4.0).clamp(min_chip_h, max_chip_h);
        let grid_h = 4.0 * chip_h + 3.0 * chip_gap;
        let grid_bottom = content_y + grid_h;
        let footer_cy = grid_bottom + footer_gap + footer_h * 0.5;

        let nav_size = look.dp(32.0);
        let nav_reserve = nav_size + look.dp(8.0);
        let grid_cw =
            ((chooser_vp.w - 2.0 * edge_pad - 2.0 * nav_reserve - gap * (cols - 1) as f32)
                / cols as f32)
                .max(look.dp(40.0));
        let grid_x0 = chooser_vp.x + edge_pad + nav_reserve;
        if all.is_empty() {
            let message = if state.world_query.trim().is_empty() {
                "Start typing to search every zone".to_owned()
            } else {
                format!("No zones match “{}”", state.world_query.trim())
            };
            let message_y = content_y + grid_h * 0.5;
            let band = Rect {
                x: chooser_vp.x + edge_pad,
                y: message_y - look.dp(12.0),
                w: chooser_vp.w - 2.0 * edge_pad,
                h: look.dp(24.0),
            };
            if overlaps(band, vp) {
                scene.text_anchored(
                    chooser_vp.cx(),
                    text_vcenter(message_y, look.fs(13.0)),
                    message,
                    look.fs(13.0),
                    520,
                    sub_ink,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }

        let grid_r = Rect {
            x: grid_x0,
            y: content_y,
            w: chooser_vp.w - 2.0 * edge_pad - 2.0 * nav_reserve,
            h: grid_h,
        };
        if interactive && overlaps(grid_r, vp) {
            hits.push((grid_r, ClockHit::WorldGrid));
        }
        for p in state.world_pager.visible_range() {
            if p >= pages {
                continue;
            }

            let page_off = state.world_pager.offset(p, vp.w);
            let start = p * ClockDialogState::WORLD_PAGE_SIZE;
            let page_results = &all[start..(start + ClockDialogState::WORLD_PAGE_SIZE).min(total)];
            for (idx, tz) in page_results.iter().enumerate() {
                let row = (idx / cols) as f32;
                let col = (idx % cols) as f32;
                let chip = Rect {
                    x: grid_x0 + col * (grid_cw + chip_gap) + page_off,
                    y: content_y + row * (chip_h + chip_gap),
                    w: grid_cw,
                    h: chip_h,
                };

                if !overlaps(chip, vp) {
                    continue;
                }
                let hit = ClockHit::WorldAddZone(tz.clone());
                let chip_r = look.rad(16.0);
                scene.round_rect(
                    chip.x,
                    chip.y,
                    chip.w,
                    chip.h,
                    chip_r,
                    rgba(theme.surface_container_high, card_glass),
                );
                if interactive && p == page {
                    state_overlay(scene, chip, chip_r, theme, &hit, state);
                }
                let chip_text_w = (chip.w - look.dp(16.0) - look.dp(40.0)).max(look.dp(40.0));
                let city = fit_paint_text(&city_of(tz), chip_text_w, city_size);
                let city_y = chip.y + (chip.h - text_block_h) * 0.5;
                scene.text(
                    chip.x + look.dp(16.0),
                    city_y,
                    city,
                    city_size,
                    600,
                    ink,
                    FontFamily::Display,
                );
                let sub_raw = match state.zone_offset(tz) {
                    Some(off) => format!("{} · {}", region_of(tz), utc_text(off)),
                    None => "Looking it up…".to_owned(),
                };
                let sub = fit_paint_text(&sub_raw, chip_text_w, sub_size);
                scene.text(
                    chip.x + look.dp(16.0),
                    city_y + line_height(city_size) + line_gap,
                    sub,
                    sub_size,
                    460,
                    sub_ink,
                    FontFamily::Sans,
                );
                scene.text_anchored(
                    chip.right() - look.dp(18.0),
                    icon_vcenter(chip.cy(), look.dp(18.0)),
                    "add",
                    look.dp(18.0),
                    500,
                    rgba(theme.primary, 1.0),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );

                if interactive && p == page {
                    hits.push((chip, hit));
                }
            }
        }

        let nav_y = content_y + (grid_h - nav_size) * 0.5;
        for (hit, x, enabled, icon) in [
            (
                ClockHit::WorldPrevPage,
                chooser_vp.x + edge_pad,
                page > 0,
                "chevron_left",
            ),
            (
                ClockHit::WorldNextPage,
                chooser_vp.right() - edge_pad - nav_size,
                page + 1 < pages,
                "chevron_right",
            ),
        ] {
            let nav_r = Rect {
                x,
                y: nav_y,
                w: nav_size,
                h: nav_size,
            };
            if !overlaps(nav_r, vp) {
                continue;
            }
            let nav_ink = if enabled {
                with_alpha(ink, 0.9)
            } else {
                with_alpha(ink, 0.3)
            };
            scene.circle(
                nav_r.cx(),
                nav_r.cy(),
                nav_size * 0.5,
                rgba(theme.surface_container_high, card_glass),
            );
            scene.text_anchored(
                nav_r.cx(),
                icon_vcenter(nav_r.cy(), look.dp(18.0)),
                icon,
                look.dp(18.0),
                500,
                nav_ink,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            if interactive {
                state_overlay(scene, nav_r, nav_size * 0.5, theme, &hit, state);
                hits.push((nav_r, hit));
            }
        }

        let page_label = format!("Page {} of {}", page + 1, pages);
        let page_r = Rect {
            x: chooser_vp.x + edge_pad,
            y: footer_cy - footer_h * 0.5,
            w: chooser_vp.w - 2.0 * edge_pad,
            h: footer_h,
        };
        if overlaps(page_r, vp) {
            scene.text_anchored(
                chooser_vp.cx(),
                text_vcenter(footer_cy, look.fs(11.0)),
                page_label,
                look.fs(11.0),
                460,
                sub_ink,
                FontFamily::Sans,
                TextAnchor::Center,
            );

            if !state.world_query.trim().is_empty() {
                let footer_label = if total == 1 {
                    "1 match".to_owned()
                } else {
                    format!("{total} matches")
                };
                scene.text_anchored(
                    chooser_vp.right() - edge_pad,
                    text_vcenter(footer_cy, look.fs(11.5)),
                    footer_label,
                    look.fs(11.5),
                    480,
                    sub_ink,
                    FontFamily::Sans,
                    TextAnchor::End,
                );
            }
        }
    }
}
