// SPDX-License-Identifier: LicenseRef-Unknown
//! Unit tests for the shared paint pipeline and the original Lucid widget faces.
//! Extracted from `widget_paint.rs` to keep both files within the size budget.

use super::*;
use crate::theme::ThemePalette;
use crate::widgets::{
    BatteryInfo, DateMark, DateTime, GithubDay, GithubReport, GithubStatus, HourMode, MediaInfo,
    SystemInfo, Tone, WeatherInfo, WidgetBoard, WidgetData,
};

const LIVE_CONFIG: &str = r#"{
      "boardFull": true, "laidScale": 0.85,
      "instances": [
        {"uid":"w3","type":"calendar","variant":"month","wx":20,"wy":199,"bw":300,"bh":306,"zOrder":135,"opts":{"showMonthName":true,"tone":"auto"}},
        {"uid":"w4","type":"system","variant":"tiles","wx":240,"wy":517,"bw":280,"bh":220,"zOrder":133,"opts":{"showCpu":true,"showRam":true,"showDisk":true,"showTemp":false,"showGpu":false,"interval":"2","tone":"auto"}},
        {"uid":"w9","type":"media","variant":"shape","wx":20,"wy":483,"bw":236,"bh":300,"zOrder":138,"opts":{"artTint":true,"showProgress":true,"scroll":true,"tone":"auto"}},
        {"uid":"w11","type":"visualiser","variant":"bars","wx":0,"wy":987,"bw":1920,"bh":88,"zOrder":139,"opts":{"density":"wide","tint":"gradient","frost":false,"rounded":true,"flip":false,"idleFade":true,"tone":"auto"}},
        {"uid":"w14","type":"glance","variant":"line","wx":20,"wy":79,"bw":460,"bh":96,"zOrder":126,"opts":{"tone":"auto"}},
        {"uid":"w15","type":"github","variant":"year","wx":20,"wy":748,"bw":448,"bh":179,"zOrder":131,"opts":{"months":true,"user":"buwryme","tone":"auto"}},
        {"uid":"w18","type":"clock","variant":"stack","wx":291,"wy":229,"bw":220,"bh":236,"zOrder":128,"opts":{"hourMode":"auto","seconds":false,"dot":true,"showDate":true,"shape":"cookie9","zones":"eu","tone":"auto"}}
      ]
    }"#;

const LIVE_WEATHER: &str = r#"{"report":{"code":0,"tempC":10,"tempF":50,"isDay":true,"pop":100,"sunrise":"2026-12-18T08:01","sunset":"2026-12-18T15:52"}}"#;

pub(super) fn board() -> WidgetBoard {
    WidgetBoard::parse(LIVE_CONFIG.as_bytes()).unwrap()
}

pub(super) fn now() -> DateTime {
    DateTime::new(2026, 12, 18, 15, 9, 0).unwrap()
}

pub(super) fn live_data() -> WidgetData {
    let mut data = WidgetData::at(now());
    data.weather = Some(WeatherInfo::parse_cache(LIVE_WEATHER.as_bytes()).unwrap());
    data.system = SystemInfo {
        cpu: 0.34,
        ram: 0.62,
        disk: 0.48,
        ram_used_gb: 9.8,
        ram_total_gb: 15.5,
        disk_free_gb: 240.0,
        disk_total_gb: 460.0,
        ..SystemInfo::default()
    };
    data
}

pub(super) fn custom_theme() -> ThemePalette {
    let mut t = ThemePalette::default();
    t.primary = [240, 80, 120];
    t.on_primary = [20, 10, 10];
    t.primary_container = [40, 20, 30];
    t.on_primary_container = [230, 220, 225];
    t.secondary = [90, 190, 240];
    t.on_secondary = [5, 15, 20];
    t.secondary_container = [20, 45, 60];
    t.on_secondary_container = [210, 235, 248];
    t.tertiary = [250, 220, 90];
    t.on_tertiary = [25, 20, 5];
    t.tertiary_container = [50, 45, 15];
    t.on_tertiary_container = [245, 240, 200];
    t.error = [255, 60, 60];
    t.surface = [8, 10, 14];
    t.surface_container = [24, 26, 34];
    t.on_surface = [245, 245, 248];
    t.on_surface_variant = [180, 184, 196];
    t
}

fn paint_one<'a>(
    board: &'a WidgetBoard,
    data: &'a WidgetData,
    theme: &'a ThemePalette,
    uid: &str,
) -> WidgetDrawList {
    let ctx = PaintContext::new(theme, data, 1920.0, 1080.0);
    let lists = paint_board(board, &ctx);
    lists
        .into_iter()
        .find(|l| l.uid == uid)
        .expect("widget painted")
}

pub(super) fn only_texts(list: &WidgetDrawList) -> Vec<(&str, f32, Rgba, TextAnchor, Option<f32>)> {
    list.items
        .iter()
        .filter_map(|item| match item {
            DrawItem::Text {
                text,
                size,
                color,
                anchor,
                max_width,
                ..
            } => Some((text.as_str(), *size, *color, *anchor, *max_width)),
            _ => None,
        })
        .collect()
}

fn main_text<'a>(list: &'a WidgetDrawList, needle: &str) -> &'a DrawItem {
    list.items
        .iter()
        .rev()
        .find(|item| matches!(item, DrawItem::Text { text, .. } if text == needle))
        .unwrap_or_else(|| panic!("missing text {needle:?}"))
}

fn text_main<'a>(
    list: &'a WidgetDrawList,
    needle: &str,
) -> (&'a str, f32, Rgba, TextAnchor, f32, f32) {
    match main_text(list, needle) {
        DrawItem::Text {
            text,
            size,
            color,
            anchor,
            x,
            y,
            ..
        } => (text.as_str(), *size, *color, *anchor, *x, *y),
        _ => unreachable!(),
    }
}

pub(super) fn text_weights(list: &WidgetDrawList, needle: &str) -> Vec<u16> {
    list.items
        .iter()
        .filter_map(|item| match item {
            DrawItem::Text { text, weight, .. } if text == needle => Some(*weight),
            _ => None,
        })
        .collect()
}

pub(super) fn has_text_containing(list: &WidgetDrawList, needle: &str) -> bool {
    list.items
        .iter()
        .any(|item| matches!(item, DrawItem::Text { text, .. } if text.contains(needle)))
}

pub(super) fn rects(
    list: &WidgetDrawList,
) -> Vec<(f32, f32, f32, f32, [f32; 4], Rgba, Option<(f32, Rgba)>)> {
    list.items
        .iter()
        .filter_map(|item| match item {
            DrawItem::Rect {
                x,
                y,
                w,
                h,
                radii,
                fill,
                border,
            } => Some((*x, *y, *w, *h, *radii, *fill, *border)),
            DrawItem::TileFill {
                bounds,
                radius,
                fraction,
                fill,
            } => Some((
                bounds.x,
                bounds.y + bounds.h * (1.0 - fraction),
                bounds.w,
                bounds.h * fraction,
                [*radius; 4],
                *fill,
                None,
            )),
            // Tile fills paint as polygons (blob top, tile-cropped
            // bottom corners); report their bounding box as a rect.
            DrawItem::Polygon { points, fill, .. } if !points.is_empty() => {
                let x0 = points.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
                let y0 = points.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
                let x1 = points.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
                let y1 = points.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
                Some((x0, y0, x1 - x0, y1 - y0, [0.0; 4], *fill, None))
            }
            _ => None,
        })
        .collect()
}

pub(super) fn icons(list: &WidgetDrawList) -> Vec<(&'static str, f32, f32, f32, Rgba, f32)> {
    list.items
        .iter()
        .filter_map(|item| match item {
            DrawItem::Icon {
                name,
                x,
                y,
                size,
                color,
                alpha,
            } => Some((*name, *x, *y, *size, *color, *alpha)),
            _ => None,
        })
        .collect()
}

pub(super) fn polygons(list: &WidgetDrawList) -> Vec<(&Vec<(f32, f32)>, Rgba)> {
    list.items
        .iter()
        .filter_map(|item| match item {
            DrawItem::Polygon { points, fill, .. } => Some((points, *fill)),
            _ => None,
        })
        .collect()
}

pub(super) fn assert_within_bounds(list: &WidgetDrawList, tolerance: f32) {
    let b = list.bounds;
    let x0 = b.x - tolerance;
    let y0 = b.y - tolerance;
    let x1 = b.x + b.w + tolerance;
    let y1 = b.y + b.h + tolerance;
    for item in &list.items {
        let check = |x: f32, y: f32, label: &str| {
            assert!(
                x >= x0 && x <= x1 && y >= y0 && y <= y1,
                "{} {} item at ({x:.1},{y:.1}) outside bounds {:?} .. {:?}",
                list.uid,
                label,
                (b.x, b.y),
                (b.x + b.w, b.y + b.h)
            );
        };
        match item {
            DrawItem::LoadingIndicator { cx, cy, size, .. } => {
                check(cx - size * 0.5, cy - size * 0.5, "loading indicator")
            }
            DrawItem::Checkbox { cx, cy, size, .. } => {
                check(cx - size * 0.5, cy - size * 0.5, "checkbox")
            }
            DrawItem::Rect { x, y, .. } => check(*x, *y, "rect"),
            DrawItem::TileFill { bounds, .. } => check(bounds.x, bounds.y, "tile fill"),
            DrawItem::Text {
                x, y, anchor, size, ..
            } => {
                let approx_w = match anchor {
                    TextAnchor::Start => 0.0,
                    TextAnchor::Center => -0.32 * *size,
                    TextAnchor::End => -0.64 * *size,
                };
                check(x + approx_w, *y, "text");
            }
            DrawItem::Icon { x, y, .. } => check(*x, *y, "icon"),
            DrawItem::Image { x, y, .. } => check(*x, *y, "image"),
            DrawItem::MorphImage { x, y, .. } => check(*x, *y, "morph image"),
            DrawItem::Polygon { points, .. } => {
                for (x, y) in points {
                    check(*x, *y, "polygon");
                }
            }
            DrawItem::Polyline { points, .. } => {
                for (x, y) in points {
                    check(*x, *y, "polyline");
                }
            }
        }
    }
}

pub(super) fn blob_fallback(list: &WidgetDrawList) -> (f32, f32, f32, f32, Rgba) {
    list.items
        .iter()
        .find_map(|item| match item {
            DrawItem::Polygon {
                fallback: Some(fallback),
                ..
            } => match fallback.as_ref() {
                DrawItem::Rect {
                    x, y, w, h, fill, ..
                } if (w - h).abs() < 0.01 && *w > 100.0 => Some((*x, *y, *w, *h, *fill)),
                _ => None,
            },
            _ => None,
        })
        .expect("blob fallback rect")
}

pub(super) fn sample_report(days: usize, level: u8) -> GithubReport {
    let start = DateTime::new(2025, 12, 1, 0, 0, 0).unwrap();
    let mut list = Vec::new();
    for index in 0..days {
        let date = start.add_days(index as i64);
        list.push(GithubDay {
            date: format!("{:04}-{:02}-{:02}", date.year, date.month, date.day),
            year: date.year,
            month: date.month,
            day: date.day,
            count: u32::from(level) * 2,
            level: if index == days - 1 { level } else { 0 },
        });
    }
    GithubReport {
        user: "buwryme".to_string(),
        total: 42,
        streak: 3,
        longest: 11,
        days: list,
        stale: false,
    }
}

#[test]
fn live_board_paints_all_seven_in_z_order_and_backgrounds() {
    let board = board();
    let data = live_data();
    let theme = ThemePalette::default();
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let lists = paint_board(&board, &ctx);
    assert_eq!(lists.len(), 7);
    let order: Vec<&str> = lists.iter().map(|l| l.uid.as_str()).collect();
    assert_eq!(order, ["w14", "w18", "w15", "w4", "w3", "w9", "w11"]);

    // Bare widgets draw no card container.
    for uid in ["w14", "w9"] {
        let list = lists.iter().find(|l| l.uid == uid).unwrap();
        assert!(list.bare);
        let r = rects(list);
        // The first rect must not be a card-sized background.
        assert!(!r.iter().any(|(x, y, w, h, ..)| {
            (*x - list.bounds.x).abs() < 0.01
                && (*y - list.bounds.y).abs() < 0.01
                && (*w - list.bounds.w).abs() < 0.01
                && (*h - list.bounds.h).abs() < 0.01
        }));
    }
    // Glass widgets begin with their rounded card.
    for uid in ["w3", "w4", "w15", "w18"] {
        let list = lists.iter().find(|l| l.uid == uid).unwrap();
        assert!(!list.bare);
        match &list.items[0] {
            DrawItem::Rect {
                x,
                y,
                w,
                h,
                radii,
                fill,
                ..
            } => {
                assert_eq!(
                    (*x, *y, *w, *h),
                    (list.bounds.x, list.bounds.y, list.bounds.w, list.bounds.h)
                );
                assert_eq!(*radii, [list.radius; 4]);
                assert!(fill[3] > 0.5);
            }
            other => panic!("first item for {uid} was {other:?}"),
        }
    }
    // Clock defaults to the primary tonal container: Lucid rebuilds it
    // from the primary-container seed (tone 30 here, the ramp floor),
    // it is not the raw matugen role.
    let clock = lists.iter().find(|l| l.uid == "w18").unwrap();
    match &clock.items[0] {
        DrawItem::Rect { fill, .. } => {
            assert_eq!(
                *fill,
                rgba(
                    lucid_container_fill(theme.primary_container, 30.0, 0.22),
                    0.86
                )
            );
        }
        _ => unreachable!(),
    }
    // Calendar uses the surface container.
    let calendar = lists.iter().find(|l| l.uid == "w3").unwrap();
    match &calendar.items[0] {
        DrawItem::Rect { fill, .. } => {
            assert_eq!(*fill, rgba(theme.surface_container, 0.86));
        }
        _ => unreachable!(),
    }
    // Idle visualiser fades out entirely (idleFade defaults true).
    let vis = lists.iter().find(|l| l.uid == "w11").unwrap();
    assert!(!vis.visible);
    assert!(vis.items.is_empty());

    for list in &lists {
        assert_within_bounds(list, 0.6);
    }
}

#[test]
fn surface_alpha_and_corner_scale_reach_commands() {
    let board = board();
    let data = live_data();
    let mut theme = custom_theme();
    theme.primary = [10, 20, 30];
    let mut ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    ctx.surface_alpha = 0.5;
    ctx.corner_scale = 0.5;
    let lists = paint_board(&board, &ctx);
    let cal = lists.iter().find(|l| l.uid == "w3").unwrap();
    assert_eq!(cal.radius, 12.0); // round(28 * .85 * .5)
    match &cal.items[0] {
        DrawItem::Rect { fill, radii, .. } => {
            assert_eq!(*fill, rgba(theme.surface_container, 0.5));
            assert_eq!(*radii, [12.0; 4]);
        }
        _ => unreachable!(),
    }
}

#[test]
fn glance_line_matches_live_screenshot_content_and_shadow() {
    let theme = custom_theme();
    let data = live_data();
    let list = paint_one(&board(), &data, &theme, "w14");
    assert!(list.bare);
    assert_eq!(
        (list.bounds.x, list.bounds.y, list.bounds.w, list.bounds.h),
        (20.0, 79.0, 391.0, 82.0)
    );

    let (_, size, color, anchor, x, y) = text_main(&list, "Friday, 18 Dec");
    assert!(size > 20.0 && size < 28.0);
    assert_eq!(color, WHITE);
    assert_eq!(anchor, TextAnchor::Start);
    assert!(x >= 20.0 + 4.0 && x < 20.0 + 10.0);
    assert!(y > 79.0 && y < 100.0);
    // Shadow copy is painted before the main text.
    let occurrences = only_texts(&list)
        .iter()
        .filter(|(text, ..)| *text == "Friday, 18 Dec")
        .count();
    assert_eq!(occurrences, 2);
    let (_, _, shadow_color, ..) = only_texts(&list)
        .iter()
        .find(|(text, ..)| *text == "Friday, 18 Dec")
        .copied()
        .unwrap();
    assert_eq!(shadow_color, [0.0, 0.0, 0.0, 0.45]);
    // Lucid ShadowText with a non-Flex family (live Allo Variable)
    // renders at Qt Normal: authored 560/480 must not be quantized
    // up to 600/500 the way LText text is.
    assert_eq!(text_weights(&list, "Friday, 18 Dec"), vec![400, 400]);
    assert_eq!(text_weights(&list, "10°"), vec![400, 400]);
    assert_eq!(text_weights(&list, "Sunset 3:52 PM"), vec![400, 400]);
    // ShadowText origin is flagged so the scene layer keeps the
    // sans family (see widget_layer), and the shadow copy sits at
    // Lucid's raw (0.5, 1.5) offset from the main text.
    assert!(matches!(
        main_text(&list, "10°"),
        DrawItem::Text {
            shadow_text: true,
            ..
        }
    ));
    let date_xy: Vec<(f32, f32)> = list
        .items
        .iter()
        .filter_map(|item| match item {
            DrawItem::Text { text, x, y, .. } if text == "Friday, 18 Dec" => Some((*x, *y)),
            _ => None,
        })
        .collect();
    assert_eq!(date_xy.len(), 2);
    let (shadow, main) = (date_xy[0], date_xy[1]);
    assert!(
        (main.0 - shadow.0 + 0.5).abs() < 0.01,
        "shadow x offset {shadow:?} -> {main:?}"
    );
    assert!(
        (main.1 - shadow.1 + 1.5).abs() < 0.01,
        "shadow y offset {shadow:?} -> {main:?}"
    );

    let (_, size_t, color_t, ..) = text_main(&list, "10°");
    assert_eq!(size_t, size);
    assert_eq!(color_t, WHITE);
    assert!(has_text_containing(&list, "Sunset 3:52 PM"));

    let icon_list = icons(&list);
    assert!(icon_list.iter().any(|(name, ..)| *name == "clear_day"));
    assert!(icon_list.iter().any(|(name, ..)| *name == "wb_twilight"));
    // The weather context pill is translucent white on the wallpaper.
    let r = rects(&list);
    assert!(r.iter().any(|(_, _, w, _, _, fill, _)| {
        (*w - 22.0).abs() < 0.6 && *fill == [1.0, 1.0, 1.0, 0.2]
    }));
    assert_within_bounds(&list, 1.0);
}

#[test]
fn glance_prefers_playing_media_and_hides_row_without_context() {
    let theme = ThemePalette::default();
    let mut data = live_data();
    data.media = Some(MediaInfo {
        title: "yes, and?".to_string(),
        artist: "Ariana Grande".to_string(),
        playing: true,
        ..MediaInfo::default()
    });
    let list = paint_one(&board(), &data, &theme, "w14");
    assert!(has_text_containing(&list, "yes, and? · Ariana Grande"));
    assert!(!has_text_containing(&list, "Sunset"));
    assert!(icons(&list).iter().any(|(name, ..)| *name == "music_note"));

    // With no weather, media, battery or rain the second line disappears and
    // only the date remains.
    let mut bare = WidgetData::at(now());
    bare.weather = None;
    let list = paint_one(&board(), &bare, &theme, "w14");
    let texts = only_texts(&list);
    // date has shadow + main = 2 text commands
    assert_eq!(texts.len(), 2);
    assert!(texts.iter().all(|(text, ..)| *text == "Friday, 18 Dec"));
    assert!(icons(&list).is_empty());
    assert_eq!(rects(&list).len(), 0);

    // Low battery fallback.
    bare.battery = Some(BatteryInfo {
        percent: 12,
        charging: false,
        present: true,
        state: crate::widgets::BatteryState::Discharging,
        ..Default::default()
    });
    let list = paint_one(&board(), &bare, &theme, "w14");
    assert!(has_text_containing(&list, "12% battery left"));
}

#[test]
fn tonal_and_surface_derivations_match_capture_palette() {
    // The paired-capture palette (matugen from the mountain wallpaper)
    // with the capture preferences: surfaceTint 0.35, punch 1.
    let mut theme = ThemePalette::default();
    theme.primary = [0xbb, 0xc8, 0xd2];
    theme.primary_container = [0x6a, 0x76, 0x7f];
    theme.secondary = [0xc1, 0xc7, 0xce];
    theme.tertiary = [0xb6, 0xc9, 0xd8];
    theme.surface = [0x13, 0x13, 0x14];
    theme.surface_container = [0x24, 0x25, 0x25];
    theme.surface_container_high = [0x2e, 0x2f, 0x30];
    theme.surface_container_lowest = [0x09, 0x0a, 0x0b];
    theme.on_surface = [0xf6, 0xf4, 0xf5];
    theme.on_surface_variant = [0xc7, 0xc6, 0xc7];

    // Hue-walked families land on the sampled tile icon colours.
    let near = |got: [u8; 3], want: [u8; 3]| {
        got.iter()
            .zip(want)
            .all(|(g, w)| (*g as i32 - w as i32).abs() <= 2)
    };
    assert!(
        near(lucid_secondary(&theme), [141, 210, 217]),
        "secondary {:?}",
        lucid_secondary(&theme)
    );
    // Within a few counts of the sampled icon colour: the f32 HSL
    // round-trips here round through 8-bit channels, Qt's do not.
    let tertiary = lucid_tertiary(&theme, false);
    assert!(
        [172, 199, 255]
            .iter()
            .zip(tertiary)
            .all(|(w, g)| (*w as i32 - g as i32).abs() <= 5),
        "tertiary {tertiary:?}"
    );

    let data = WidgetData::at(now());
    let mut ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    ctx.surface_tint = 0.35;
    let lists = paint_board(&board(), &ctx);

    // Stack clock: hour in the container ink #c9e6ff, minute primary.
    let clock = lists.iter().find(|l| l.uid == "w18").unwrap();
    let (_, _, hour_color, ..) = text_main(clock, "3");
    let hour_rgb = [
        (hour_color[0] * 255.0).round() as i32,
        (hour_color[1] * 255.0).round() as i32,
        (hour_color[2] * 255.0).round() as i32,
    ];
    assert!(
        [201, 230, 255]
            .iter()
            .zip(hour_rgb)
            .all(|(w, g)| (w - g).abs() <= 2),
        "clock hour {hour_rgb:?}"
    );

    // Media shape with no player: the blob is the tinted surface
    // container (sampled #262d32) and the fallback note is subtextDim
    // (sampled #85a1b8), not neutral greys.
    let media = lists.iter().find(|l| l.uid == "w9").unwrap();
    let blob = polygons(media)
        .iter()
        .find(|(_, fill)| *fill == polygons(media)[0].1)
        .map(|(_, fill)| *fill)
        .unwrap();
    let blob_rgb = [
        (blob[0] * 255.0).round() as i32,
        (blob[1] * 255.0).round() as i32,
        (blob[2] * 255.0).round() as i32,
    ];
    assert!(
        [38, 45, 50]
            .iter()
            .zip(blob_rgb)
            .all(|(w, g)| (w - g).abs() <= 2),
        "media blob {blob_rgb:?}"
    );
    let media_icons = icons(media);
    let note = media_icons
        .iter()
        .find(|(name, ..)| *name == "music_note")
        .expect("fallback note icon");
    let note_rgb = [
        (note.4[0] * 255.0).round() as i32,
        (note.4[1] * 255.0).round() as i32,
        (note.4[2] * 255.0).round() as i32,
    ];
    assert!(
        [133, 161, 184]
            .iter()
            .zip(note_rgb)
            .all(|(w, g)| (w - g).abs() <= 2),
        "media note {note_rgb:?}"
    );
}

#[test]
fn glance_shadow_text_snaps_weights_for_flex_family() {
    let theme = custom_theme();
    let data = live_data();
    let mut ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    ctx.shadow_text_flex = true;
    let list = paint_board(&board(), &ctx)
        .into_iter()
        .find(|l| l.uid == "w14")
        .unwrap();
    // Theme.axes: wght snapped to the nearest 25 (560 -> 550,
    // 480 -> 475), for both the shadow copy and the main text.
    assert_eq!(text_weights(&list, "Friday, 18 Dec"), vec![550, 550]);
    assert_eq!(text_weights(&list, "10°"), vec![550, 550]);
    assert_eq!(text_weights(&list, "Sunset 3:52 PM"), vec![475, 475]);
}

#[test]
fn calendar_month_draws_header_weekdays_grid_and_today_pentagon() {
    let theme = custom_theme();
    let mut data = WidgetData::at(now());
    data.agenda_marks = vec![DateMark {
        year: 2026,
        month: 12,
        day: 20,
    }];
    let list = paint_one(&board(), &data, &theme, "w3");
    let (_, hdr_size, hdr_color, ..) = text_main(&list, "December");
    assert_eq!(hdr_color, rgba(theme.primary, 1.0));
    assert_eq!(hdr_size, 14.0); // dp(16)=14
    let (_, _, year_color, ..) = text_main(&list, "2026");
    assert_eq!(year_color, rgba(theme.on_surface_variant, 1.0));

    // All weekday initials exist.
    let texts = only_texts(&list);
    assert_eq!(
        texts
            .iter()
            .filter(|(t, ..)| matches!(*t, "M" | "T" | "W" | "F" | "S"))
            .count()
            >= 7,
        true
    );
    // Every day 1..=31 appears exactly once as a day label.
    for day in 1..=31 {
        let label = day.to_string();
        assert!(
            texts.iter().any(|(text, ..)| *text == label),
            "missing day {day}"
        );
    }
    // Today 18 is on the accent pentagon and uses the on-accent ink.
    let cells = month_cells(2026, 12, now(), true, &data.agenda_marks);
    let index18 = cells.iter().position(|c| c.today).unwrap();
    let row = (index18 / 7) as f32;
    let (_, _, today_color, anchor, tx, ty) = text_main(&list, "18");
    // On-accent ink is Lucid's fgOnFill (containerFill tone 20), not the
    // raw on_primary role.
    assert_eq!(
        today_color,
        rgba(
            lucid_container_fill(theme.primary_container, 20.0, 0.22),
            1.0
        )
    );
    assert_eq!(anchor, TextAnchor::Center);
    let polys = polygons(&list);
    assert_eq!(polys.len(), 1);
    assert!(
        polys[0].0.len() >= 20,
        "expected rounded pentagon outline, got {}",
        polys[0].0.len()
    );
    assert_eq!(polys[0].1, rgba(theme.primary, 1.0));
    // The numbered day sits inside the pentagon.
    let (px_sum, py_sum): (f32, f32) = polys[0]
        .0
        .iter()
        .fold((0.0, 0.0), |acc, p| (acc.0 + p.0, acc.1 + p.1));
    let count = polys[0].0.len() as f32;
    let (pcx, pcy) = (px_sum / count, py_sum / count);
    assert!((pcx - tx).abs() < 1.0);
    assert!((pcy - (ty + line_height(11.0) * 0.5)).abs() < 2.0);
    let _ = row;
    // Weekend header letters use the accent (Saturday/Sunday).
    let weekend_accent = texts
        .iter()
        .filter(|(_, _, color, ..)| *color == rgba(theme.primary, 1.0))
        .count();
    assert!(weekend_accent >= 2);
    // Mark dot for Dec 20 is present (small circle in accent).
    assert!(rects(&list).iter().any(|(_, _, w, h, radii, fill, _)| {
        (*w - *h).abs() < 0.01
            && *radii == [w * 0.5; 4]
            && *fill == rgba(theme.primary, 1.0)
            && *w < 5.0
    }));
    assert_within_bounds(&list, 0.6);

    // showMonthName=false removes the header and grows the grid cell.
    let mut inst = board().instance("w3").unwrap().clone();
    inst.opts.show_month_name = false;
    let board2 = WidgetBoard {
        instances: vec![inst.clone()],
        ..board()
    };
    let list2 = paint_one(&board2, &data, &theme, "w3");
    assert!(!has_text_containing(&list2, "December"));
    assert!(texts.iter().any(|(t, ..)| *t == "December"));
    let size_with = text_main(&list, "18").1;
    let size_without = text_main(&list2, "18").1;
    assert_eq!(size_with, size_without);
    let (_, _, _, _, _, y_without) = text_main(&list2, "18");
    // Without the header the width-limited grid grows and re-centres.
    assert_ne!(y_without, ty);
}

#[test]
fn calendar_variants_week_today_agenda_paint() {
    let theme = ThemePalette::default();
    let mut data = WidgetData::at(now());
    data.agenda_events = vec![AgendaEvent {
        title: "Design review".to_string(),
        when: DateTime::new(2026, 12, 18, 16, 30, 0).unwrap(),
        time_label: "16:30".to_string(),
    }];
    data.agenda_marks = vec![DateMark {
        year: 2026,
        month: 12,
        day: 18,
    }];
    let mut b = board();
    let mut week = b.instance("w3").unwrap().clone();
    week.uid = "week".to_string();
    week.variant = "week".to_string();
    week.bh = 132.0;
    let mut today = week.clone();
    today.uid = "today".to_string();
    today.variant = "today".to_string();
    today.bw = 200.0;
    today.bh = 200.0;
    let mut agenda = week.clone();
    agenda.uid = "agenda".to_string();
    agenda.variant = "agenda".to_string();
    agenda.bw = 320.0;
    agenda.bh = 200.0;
    b.instances = vec![week.clone(), today, agenda];
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let lists = paint_board(&b, &ctx);
    let wk = lists.iter().find(|l| l.variant == "week").unwrap();
    assert!(has_text_containing(wk, "December 2026"));
    assert!(has_text_containing(wk, "Fr"));
    assert!(icons(wk).is_empty());
    let td = lists.iter().find(|l| l.variant == "today").unwrap();
    assert!(has_text_containing(td, "Friday"));
    assert!(has_text_containing(td, "18"));
    assert!(has_text_containing(td, "December"));
    let ag = lists.iter().find(|l| l.variant == "agenda").unwrap();
    assert!(has_text_containing(ag, "Coming up"));
    assert!(has_text_containing(ag, "Design review"));
    assert!(has_text_containing(ag, "16:30"));
    for list in &lists {
        assert_within_bounds(list, 0.6);
    }
    // Empty agenda shows the empty state.
    data.agenda_events.clear();
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let lists = paint_board(&b, &ctx);
    let ag = lists.iter().find(|l| l.variant == "agenda").unwrap();
    assert!(has_text_containing(ag, "Nothing coming up"));
}

#[test]
fn clock_stack_formats_hours_minutes_dates_and_seconds() {
    let theme = custom_theme();
    let mut data = WidgetData::at(now());
    let list = paint_one(&board(), &data, &theme, "w18");
    let (_, hour_size, hour_color, hour_anchor, hour_x, hour_y) = text_main(&list, "3");
    let (_, min_size, min_color, min_anchor, min_x, _) = text_main(&list, "09");
    assert_eq!(hour_size, min_size);
    assert!(hour_size > 60.0 && hour_size < 80.0);
    // Hour ink is the tonal container ink (tone 90 here), minute the
    // primary itself: Lucid's stack pairing, not the raw roles.
    assert_eq!(
        hour_color,
        rgba(
            lucid_container_fill(theme.primary_container, 90.0, 0.22),
            1.0
        )
    );
    assert_eq!(min_color, rgba(theme.primary, 1.0));
    assert_eq!(hour_anchor, TextAnchor::Center);
    assert_eq!(min_anchor, TextAnchor::Center);
    assert_eq!(hour_x, min_x);
    assert!((hour_x - (291.0 + 187.0 * 0.5)).abs() < 0.6);
    assert!(hour_y > 229.0);
    // Minute is below hour by ~0.82 unit.
    let min_y = text_main(&list, "09").5;
    assert!(min_y > hour_y + 30.0);
    assert!(has_text_containing(&list, "Fri 18 Dec"));
    // Primary tonal container.
    match &list.items[0] {
        DrawItem::Rect { fill, .. } => assert_eq!(
            *fill,
            rgba(
                lucid_container_fill(theme.primary_container, 30.0, 0.22),
                0.86
            )
        ),
        _ => unreachable!(),
    }
    assert_within_bounds(&list, 0.6);

    // Auto follows the world 24h preference.
    data.use_24h = true;
    let list24 = paint_one(&board(), &data, &theme, "w18");
    assert!(has_text_containing(&list24, "15"));
    // hourMode overrides world setting.
    let mut b = board();
    b.instances[6].opts.hour_mode = HourMode::Twelve;
    data.use_24h = true;
    let forced12 = paint_one(&b, &data, &theme, "w18");
    assert!(has_text_containing(&forced12, "3"));
    // Seconds and hidden date.
    b.instances[6].opts.seconds = true;
    b.instances[6].opts.show_date = false;
    let secs = paint_one(&b, &data, &theme, "w18");
    assert!(has_text_containing(&secs, "3") && has_text_containing(&secs, "09"));
    let texts = only_texts(&secs);
    let minutes = texts.iter().filter(|(t, ..)| *t == "09").count();
    // only minute digits should exist when date is hidden
    assert_eq!(minutes, 1);
    assert!(!has_text_containing(&secs, "Fri"));
    // Surface tone changes card fill.
    b.instances[6].opts.tone = Tone::Surface;
    let surf = paint_one(&b, &data, &theme, "w18");
    match &surf.items[0] {
        DrawItem::Rect { fill, .. } => assert_eq!(*fill, rgba(theme.surface_container, 0.86)),
        _ => unreachable!(),
    }
}

#[test]
fn clock_other_variants_match_lucid_faces() {
    let theme = ThemePalette::default();
    let data = WidgetData::at(now());
    let b = board();

    let paint = |variant: &str| {
        let mut inst = b.instance("w18").unwrap().clone();
        inst.variant = variant.to_string();
        let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
        paint_widget(&inst, &b, &ctx)
    };

    // digital/shape/minimal/oval/poster carry a time text; analog and
    // dial are hands-only in Lucid (analog's date window shows the
    // day number instead), world carries three city times.
    for variant in ["digital", "shape", "minimal", "oval", "poster"] {
        let list = paint(variant);
        assert!(list.visible, "{variant}");
        assert!(!list.items.is_empty(), "variant {variant} painted nothing");
        assert!(
            has_text_containing(&list, "3:09")
                || has_text_containing(&list, "3")
                || has_text_containing(&list, "09"),
            "variant {variant} missing time"
        );
        // Poster lays out by ink (tight bounds + baseline in QML),
        // so its 1.32 line box can legitimately extend past the
        // card while the figures themselves stay inside.
        if variant != "poster" {
            assert_within_bounds(&list, 1.0);
        }
    }

    let analog = paint("analog");
    // Date window stands in for the 3 tick: day number, tabular.
    assert!(has_text_containing(&analog, "18"), "analog date window");
    assert!(
        !has_text_containing(&analog, "3:09"),
        "analog must not draw digital time"
    );
    // Cookie face + two hands + centre dot + 11 ticks (3 suppressed).
    assert!(
        polygons(&analog).len() >= 3,
        "analog face/hands: {:?}",
        polygons(&analog).len()
    );
    assert!(
        rects(&analog)
            .iter()
            .any(|(_, _, w, _, _, _, _)| (*w - 14.0).abs() < 0.6 || *w > 15.0),
        "analog centre/date window"
    );
    assert_within_bounds(&analog, 1.0);

    let dial = paint("dial");
    assert!(
        !has_text_containing(&dial, "3:09"),
        "dial must not draw digital time"
    );
    // Cookie face + two hand polygons.
    assert!(
        polygons(&dial).len() >= 3,
        "dial face/hands: {:?}",
        polygons(&dial).len()
    );
    assert_within_bounds(&dial, 1.0);

    // World (eu): London/Paris/Moscow rows, first row accented.
    let world = paint("world");
    for city in ["London", "Paris", "Moscow"] {
        assert!(has_text_containing(&world, city), "world missing {city}");
    }
    // Three time texts at the row ends.
    let times: Vec<_> = only_texts(&world)
        .into_iter()
        .filter(|(t, ..)| t.contains(':'))
        .collect();
    assert_eq!(times.len(), 3, "world times: {times:?}");
    assert_within_bounds(&world, 1.0);

    // Shape clock honours the shape option.
    let mut shape_inst = b.instance("w18").unwrap().clone();
    shape_inst.variant = "shape".to_string();
    shape_inst.opts.shape = "pentagon".to_string();
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let shape_list = paint_widget(&shape_inst, &b, &ctx);
    assert!(!polygons(&shape_list).is_empty(), "shape face polygon");

    // Stack figures are tabular with the Lucid -0.03em tracking.
    let stack = paint("stack");
    for figure in ["3", "09"] {
        let item = stack
            .items
            .iter()
            .find_map(|item| match item {
                DrawItem::Text {
                    text,
                    tabular,
                    tracking_em,
                    weight,
                    ..
                } if text == figure => Some((*tabular, *tracking_em, *weight)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("stack figure {figure} missing"));
        assert!(item.0, "stack {figure} must be tabular");
        assert!(
            (item.1.unwrap_or(0.0) + 0.03).abs() < 0.01,
            "stack {figure} tracking {:?}",
            item.1
        );
        assert_eq!(item.2, 620, "stack {figure} weight");
    }
}

#[test]
fn system_tiles_layout_metrics_and_spanning_disk() {
    let theme = custom_theme();
    let data = live_data();
    let list = paint_one(&board(), &data, &theme, "w4");
    for expected in ["34%", "62%", "48%"] {
        assert!(has_text_containing(&list, expected), "missing {expected}");
    }
    for label in ["Processor", "Memory", "Disk"] {
        assert!(has_text_containing(&list, label));
    }
    let ic = icons(&list);
    assert_eq!(ic.len(), 3);
    let names: Vec<&str> = ic.iter().map(|(n, ..)| *n).collect();
    assert_eq!(names, ["memory", "memory_alt", "hard_drive"]);

    // Find the tile backgrounds (alpha 0.14) and rising fills (alpha 0.22).
    let r = rects(&list);
    let tiles: Vec<_> = r
        .iter()
        .filter(|(_, _, _, _, _, fill, _)| (fill[3] - 0.14).abs() < 1e-3)
        .collect();
    let fills: Vec<_> = r
        .iter()
        .filter(|(_, _, _, _, _, fill, _)| (fill[3] - 0.22).abs() < 1e-3)
        .collect();
    assert_eq!(tiles.len(), 3);
    assert_eq!(fills.len(), 3);
    // Body is 238 x 187 at (240, 517); margin 9, gap 5.
    // Tile 0: (249,526) 107.5 x 82; tile 1 x=361.5; tile 2 spans 220.
    assert!((tiles[0].0 - 249.0).abs() < 0.6);
    assert!((tiles[0].1 - 526.0).abs() < 0.6);
    assert!((tiles[0].2 - 107.5).abs() < 0.6);
    assert!((tiles[0].3 - 82.0).abs() < 0.6);
    assert!((tiles[1].0 - 361.5).abs() < 0.6);
    assert!((tiles[2].0 - 249.0).abs() < 0.6);
    assert!((tiles[2].2 - 220.0).abs() < 0.6);
    assert!((tiles[2].1 - 613.0).abs() < 0.6);
    // Disk is the odd last metric, so it spans the full row.
    assert!(tiles[2].2 > tiles[0].2 * 1.9);
    // Fill heights mirror readings: 0.34, 0.62, 0.48 of 82.
    assert!((fills[0].3 - 82.0 * 0.34).abs() < 0.05);
    assert!((fills[1].3 - 82.0 * 0.62).abs() < 0.05);
    assert!((fills[2].3 - 82.0 * 0.48).abs() < 0.05);
    // CPU tint = primary; RAM/Disk = the hue-walked secondary/tertiary
    // families (surface tone), not the raw matugen roles.
    assert_eq!(fills[0].5, with_alpha(rgba(theme.primary, 1.0), 0.22));
    assert_eq!(
        fills[1].5,
        with_alpha(rgba(lucid_secondary(&theme), 1.0), 0.22)
    );
    assert_eq!(
        fills[2].5,
        with_alpha(rgba(lucid_tertiary(&theme, false), 1.0), 0.22)
    );
    assert_within_bounds(&list, 0.6);

    // Enabling temp + gpu gives five tiles with two full rows + spanning GPU.
    let mut b = board();
    let inst = b.instances[1].clone();
    b.instances[1].opts.show_temp = true;
    b.instances[1].opts.show_gpu = true;
    let mut d = data.clone();
    d.system.temp_c = Some(55.0);
    d.system.gpu = Some(0.2);
    let list5 = paint_one(&b, &d, &theme, "w4");
    for expected in ["55°", "20%", "Temperature", "Graphics"] {
        assert!(has_text_containing(&list5, expected), "missing {expected}");
    }
    let tiles5: Vec<_> = rects(&list5)
        .into_iter()
        .filter(|(_, _, _, _, _, fill, _)| (fill[3] - 0.14).abs() < 1e-3)
        .collect();
    assert_eq!(tiles5.len(), 5);
    // 5 metrics: cols=2 rows=3, tile height (169 - 2*5)/3 = 53; GPU spans.
    assert!((tiles5[4].2 - 220.0).abs() < 0.6);
    assert!((tiles5[0].3 - 53.0).abs() < 0.6);
    let _ = inst;
}

#[test]
fn system_tints_go_critical_and_tonal_tone_uses_accent() {
    let theme = custom_theme();
    let mut data = live_data();
    data.system.cpu = 0.97;
    data.system.ram = 0.12;
    data.system.disk = 0.95;
    let list = paint_one(&board(), &data, &theme, "w4");
    let fills: Vec<_> = rects(&list)
        .into_iter()
        .filter(|(_, _, _, _, _, fill, _)| (fill[3] - 0.22).abs() < 1e-3)
        .collect();
    assert_eq!(fills[0].5, with_alpha(rgba(theme.error, 1.0), 0.22));
    assert_eq!(fills[2].5, with_alpha(rgba(theme.error, 1.0), 0.22));
    // RAM remains secondary below critical.
    assert_eq!(
        fills[1].5,
        with_alpha(rgba(lucid_secondary(&theme), 1.0), 0.22)
    );

    // On a tonal card RAM uses inkAccent instead of raw secondary.
    let mut b = board();
    b.instances[1].opts.tone = Tone::Secondary;
    let list = paint_one(&b, &data, &theme, "w4");
    let fills: Vec<_> = rects(&list)
        .into_iter()
        .filter(|(_, _, _, _, _, fill, _)| (fill[3] - 0.22).abs() < 1e-3)
        .collect();
    assert_eq!(
        fills[1].5,
        with_alpha(rgba(lucid_secondary(&theme), 1.0), 0.22)
    );
    // Critical readings still go red even on a tonal card.
    assert_eq!(fills[0].5, with_alpha(rgba(theme.error, 1.0), 0.22));
    // A non-critical CPU uses the tone accent (secondary here).
    let mut calm = data.clone();
    calm.system.cpu = 0.34;
    let list = paint_one(&b, &calm, &theme, "w4");
    let fills: Vec<_> = rects(&list)
        .into_iter()
        .filter(|(_, _, _, _, _, fill, _)| (fill[3] - 0.22).abs() < 1e-3)
        .collect();
    assert_eq!(
        fills[0].5,
        with_alpha(rgba(lucid_secondary(&theme), 1.0), 0.22)
    );

    // Temperature thresholds: >70 warning, >85 error; negative hidden.
    let mut b = board();
    b.instances[1].opts.show_temp = true;
    let mut d = data.clone();
    d.system.temp_c = Some(75.0);
    let list = paint_one(&b, &d, &theme, "w4");
    assert!(has_text_containing(&list, "75°"));
    let fills: Vec<_> = rects(&list)
        .into_iter()
        .filter(|(_, _, _, _, _, fill, _)| (fill[3] - 0.22).abs() < 1e-3)
        .collect();
    // >70 is Lucid's warning amber, not the tertiary family.
    assert_eq!(
        fills[3].5,
        with_alpha(rgba(lucid_warning(&theme, false), 1.0), 0.22)
    );
    d.system.temp_c = Some(88.0);
    let list = paint_one(&b, &d, &theme, "w4");
    let fills: Vec<_> = rects(&list)
        .into_iter()
        .filter(|(_, _, _, _, _, fill, _)| (fill[3] - 0.22).abs() < 1e-3)
        .collect();
    assert_eq!(fills[3].5, with_alpha(rgba(theme.error, 1.0), 0.22));
    d.system.temp_c = Some(-5.0);
    let list = paint_one(&b, &d, &theme, "w4");
    assert!(!has_text_containing(&list, "Temperature"));
}

#[test]
fn media_targets_follow_the_painted_shape() {
    let mut data = live_data();
    data.media = Some(MediaInfo {
        can_previous: true,
        can_next: true,
        duration_secs: 90.0,
        ..Default::default()
    });
    let paint = |data: &WidgetData| paint_one(&board(), data, &custom_theme(), "w9");
    let list = paint(&data);
    assert_eq!(list.targets.len(), 5);
    let bounds = |action| {
        list.targets
            .iter()
            .find(|t| t.action == action)
            .unwrap()
            .bounds
    };
    let play = bounds(MediaControl::Toggle);
    let cover = bounds(MediaControl::Raise);
    assert!(cover.contains(play.x + play.w / 2.0, play.y + play.h / 2.0));
    assert!(bounds(MediaControl::Seek).y > cover.y + cover.h);
    data.media.as_mut().unwrap().duration_secs = 0.0;
    assert!(!paint(&data)
        .targets
        .iter()
        .any(|t| t.action == MediaControl::Seek));
    data.media = None;
    assert!(paint(&data).targets.is_empty());
}

#[test]
fn media_shape_renders_blob_text_progress_and_transport() {
    let theme = custom_theme();
    let mut data = live_data();
    data.media = Some(MediaInfo {
        title: "yes, and?".to_string(),
        artist: "Ariana Grande".to_string(),
        playing: true,
        position_secs: 30.0,
        duration_secs: 120.0,
        ..MediaInfo::default()
    });
    let list = paint_one(&board(), &data, &theme, "w9");
    assert!(list.bare);
    // Blob polygon with a rounded-rect fallback.
    let polys = polygons(&list);
    assert_eq!(polys.len(), 3);
    assert!(polys[0].0.len() > 64);
    let blob_rect = blob_fallback(&list);
    assert!(blob_rect.0 >= 20.0);
    // Missing artwork keeps the surface container fallback and music note.
    assert_eq!(blob_rect.4, rgba(theme.surface_container, 1.0));
    let ic = icons(&list);
    assert!(ic.iter().any(|(name, ..)| *name == "music_note"));
    assert!(ic.iter().any(|(name, ..)| *name == "pause"));
    assert!(ic.iter().any(|(name, ..)| *name == "skip_previous"));
    assert!(ic.iter().any(|(name, ..)| *name == "skip_next"));

    // Shadowed white title and softer white artist.
    let (_, title_size, title_color, ..) = text_main(&list, "yes, and?");
    assert_eq!(title_color, WHITE);
    assert!(title_size > 11.0 && title_size < 16.0);
    let (_, artist_size, artist_color, ..) = text_main(&list, "Ariana Grande");
    assert_eq!(artist_color, with_alpha(WHITE, 0.82));
    assert!(artist_size < title_size);
    assert_eq!(
        only_texts(&list)
            .iter()
            .filter(|(t, ..)| *t == "yes, and?")
            .count(),
        2
    );

    // Progress: flowing wavy active strip, gap, then the 3dp rail and its
    // end stop dot. At 25% the active split is a quarter of the column.
    let r = rects(&list);
    let track = r
        .iter()
        .copied()
        .find(|&(_, _, _, h, _, fill, _)| {
            h <= 3.0
                && fill
                    .iter()
                    .zip(with_alpha(WHITE, 0.28))
                    .all(|(a, b)| (*a - b).abs() < 1e-4)
        })
        .expect("progress track");
    let stop = r
        .iter()
        .copied()
        .find(|&(_, _, w, h, _, fill, _)| (w - h).abs() < 0.01 && h <= 3.0 && fill == WHITE)
        .expect("progress stop indicator");
    assert!(
        stop.0 > track.0 + track.2,
        "the end stop must not overpaint the track"
    );
    let fill = &polys[2].0;
    let first = fill[0];
    let end = fill[fill.len() / 2 - 1];
    let thickness = track.3;
    let split = end.0 - first.0 + thickness;
    let col_w = stop.0 + stop.2 - first.0;
    assert!(
        (split / col_w - 0.25).abs() < 0.02,
        "split {} col_w {}",
        split,
        col_w
    );
    // The rail starts after the Luxe gap and never underlaps the wave.
    assert!(track.0 > end.0 + 2.0);
    assert!(fill[..fill.len() / 2]
        .iter()
        .any(|point| (point.1 - first.1).abs() > 0.5));
    assert_within_bounds(&list, 0.6);

    // Paused swaps the transport glyph to play_arrow and rounds the button.
    data.media.as_mut().unwrap().playing = false;
    let paused = paint_one(&board(), &data, &theme, "w9");
    assert!(icons(&paused)
        .iter()
        .any(|(name, ..)| *name == "play_arrow"));
    // Art source emits an Image command clipped to the track's shape.
    data.media.as_mut().unwrap().art_source = Some("/tmp/cover.png".to_string());
    let with_art = paint_one(&board(), &data, &theme, "w9");
    let expected_shape = media_track_shape_for(data.media.as_ref());
    assert_eq!(expected_shape, MaterialShape::Pentagon);
    assert!(with_art.items.iter().any(|item| matches!(
        item,
        DrawItem::Image { source, shape, .. } if source == "/tmp/cover.png" && shape.as_deref() == Some(expected_shape.id())
    )));
    // No fallback music note is layered over real artwork.
    assert!(!icons(&with_art)
        .iter()
        .any(|(name, ..)| *name == "music_note"));
    // Empty media has a polite empty state and no progress.
    let empty = paint_one(&board(), &WidgetData::at(now()), &theme, "w9");
    assert!(only_texts(&empty)
        .iter()
        .any(|(text, ..)| text.starts_with("Nothing")));
    assert!(only_texts(&empty)
        .iter()
        .any(|(text, ..)| text.starts_with("Start something")));
    assert!(!rects(&empty)
        .iter()
        .copied()
        .any(|(_, _, _, h, _, fill, _)| h <= 3.0 && fill == WHITE));
    assert!(icons(&empty)
        .iter()
        .any(|(name, _, _, _, _, alpha)| *name == "play_arrow" && *alpha < 0.6));
}

#[test]
fn media_track_shape_uses_lucid_djb2_hash() {
    let media = |title: &str, artist: &str| MediaInfo {
        title: title.to_string(),
        artist: artist.to_string(),
        ..MediaInfo::default()
    };
    assert_eq!(
        media_track_key(Some(&media("Song", "Artist"))),
        "Song\u{1}Artist"
    );
    assert_eq!(
        media_track_shape_for(Some(&media("Song", "Artist"))),
        MaterialShape::Cookie9Sided
    );
    assert_eq!(
        media_track_shape_for(Some(&media("yes, and?", "Ariana Grande"))),
        MaterialShape::Pentagon
    );
    assert_eq!(
        media_track_shape_for(Some(&media("Unknown track", ""))),
        MaterialShape::Flower
    );
    assert_eq!(
        media_track_shape_for(Some(&media("🎵", "A"))),
        MaterialShape::Pentagon
    );
    assert_eq!(media_track_shape_for(None), MaterialShape::SoftBurst);
}

#[test]
fn media_animation_blends_shape_play_and_wave_phase() {
    let theme = custom_theme();
    let mut data = live_data();
    data.media = Some(MediaInfo {
        title: "yes, and?".to_string(),
        artist: "Ariana Grande".to_string(),
        playing: true,
        position_secs: 30.0,
        duration_secs: 120.0,
        art_source: Some("/tmp/cover.png".to_string()),
        ..MediaInfo::default()
    });
    let paint_at = |animation: MediaAnimation| {
        let ctx = PaintContext {
            media_animation: Some(animation),
            ..PaintContext::new(&theme, &data, 1920.0, 1080.0)
        };
        paint_board(&board(), &ctx)
            .into_iter()
            .find(|list| list.uid == "w9")
            .unwrap()
    };
    let start = MediaAnimation {
        live_position_secs: 30.0,
        shape_from: MaterialShape::Cookie9Sided,
        shape_to: MaterialShape::Pentagon,
        shape_morph: 0.0,
        play_morph: 0.0,
        wave_time_secs: 0.0,
    };
    let mid_a = MediaAnimation {
        live_position_secs: 60.0,
        shape_morph: 0.5,
        play_morph: 0.5,
        wave_time_secs: 0.35,
        ..start
    };
    let mid_b = MediaAnimation {
        wave_time_secs: 0.7,
        ..mid_a
    };
    let end = MediaAnimation {
        live_position_secs: 60.0,
        shape_morph: 0.999,
        play_morph: 1.0,
        wave_time_secs: 0.35,
        ..start
    };
    let start_list = paint_at(start);
    let mid_list = paint_at(mid_a);
    let end_list = paint_at(end);
    let other_phase = paint_at(mid_b);

    // Cover polygon visibly eases between the two track shapes.
    let start_blob = polygons(&start_list)[0].0.clone();
    let mid_blob = polygons(&mid_list)[0].0.clone();
    let end_blob = polygons(&end_list)[0].0.clone();
    assert_ne!(mid_blob, start_blob);
    assert_ne!(mid_blob, end_blob);
    assert!(polygons(&mid_list).len() == 3);

    // Mid-morph artwork carries both endpoint shapes and progress.
    assert!(mid_list.items.iter().any(|item| matches!(
        item,
        DrawItem::MorphImage { source, shape_from, shape_to, morph, .. }
            if source == "/tmp/cover.png"
                && shape_from == "cookie9"
                && shape_to == "pentagon"
                && (*morph - 0.5).abs() < 1e-6
    )));
    // Play control morphs from circle to square with the same curve.
    let start_play = polygons(&start_list)[1].0.clone();
    let mid_play = polygons(&mid_list)[1].0.clone();
    let end_play = polygons(&end_list)[1].0.clone();
    assert_ne!(mid_play, start_play);
    assert_ne!(mid_play, end_play);

    // Flowing wave advances with animation time and progress picks up the
    // interpolated live position.
    let mid_wave = polygons(&mid_list)[2].0.clone();
    let other_wave = polygons(&other_phase)[2].0.clone();
    assert_ne!(mid_wave, other_wave);
    let progress_half = polygons(&paint_at(mid_b))[2].0.clone();
    assert!(progress_half.len() > 4);
}

#[test]
fn media_options_effect_and_art_tint() {
    let theme = custom_theme();
    let mut data = live_data();
    data.media = Some(MediaInfo {
        title: "A very long track title that must be elided".to_string(),
        artist: "Some Artist With A Long Name".to_string(),
        playing: false,
        position_secs: 60.0,
        duration_secs: 120.0,
        accent_rgb: Some([255, 80, 20]),
        ..MediaInfo::default()
    });
    let list = paint_one(&board(), &data, &theme, "w9");
    // With an accent + artTint, blob fallback is no longer the surface role.
    let blob = blob_fallback(&list);
    assert_ne!(blob.4, rgba(theme.surface_container, 1.0));
    assert!(blob.4[3] > 0.99);
    // Long title is truncated with an ellipsis and respects max width.
    let title_entry = only_texts(&list)
        .into_iter()
        .rev()
        .find(|(t, ..)| t.starts_with("A very long"))
        .unwrap();
    let (title, _, _, _, max_w) = title_entry;
    assert!(title.ends_with('…'));
    assert!(max_w.unwrap() < 120.0);

    // artTint=false restores surface fallback.
    let mut b = board();
    b.instances[2].opts.art_tint = false;
    let plain = paint_one(&b, &data, &theme, "w9");
    let blob = blob_fallback(&plain);
    assert_eq!(blob.4, rgba(theme.surface_container, 1.0));

    // showProgress=false removes track and fill.
    b.instances[2].opts.show_progress = false;
    let no_bar = paint_one(&b, &data, &theme, "w9");
    assert!(!rects(&no_bar)
        .iter()
        .copied()
        .any(|(_, _, _, h, _, fill, _)| h <= 3.0 && fill == WHITE));
}

#[test]
fn github_year_empty_error_loading_and_ready_grid() {
    let theme = custom_theme();
    let board = board();
    // Default Loading.
    let data = WidgetData::at(now());
    let list = paint_one(&board, &data, &theme, "w15");
    assert!(has_text_containing(&list, "buwryme"));
    assert!(has_text_containing(&list, "Asking GitHub…"));
    assert!(icons(&list).iter().any(|(name, ..)| *name == "code"));
    // Only card + header/status rects (no grid cells).
    let head_icon = icons(&list)[0];
    assert_eq!(head_icon.0, "code");

    // Error states.
    let mut err = data.clone();
    err.github = GithubStatus::Error(crate::widgets::GithubError::NotFound);
    let list = paint_one(&board, &err, &theme, "w15");
    assert!(has_text_containing(&list, "No GitHub user called buwryme"));
    err.github = GithubStatus::Error(crate::widgets::GithubError::Offline);
    let list = paint_one(&board, &err, &theme, "w15");
    assert!(has_text_containing(&list, "Can't reach GitHub right now"));

    // Mismatched report user is treated as loading.
    let mut wrong = data.clone();
    wrong.github = GithubStatus::Ready(sample_report(30, 2));
    wrong.github = match wrong.github {
        GithubStatus::Ready(mut r) => {
            r.user = "other".to_string();
            GithubStatus::Ready(r)
        }
        other => other,
    };
    let list = paint_one(&board, &wrong, &theme, "w15");
    assert!(has_text_containing(&list, "Asking GitHub…"));

    // Ready: 371 days with months and footer.
    let mut ready = data.clone();
    let report = sample_report(371, 4);
    ready.github = GithubStatus::Ready(report.clone());
    let list = paint_one(&board, &ready, &theme, "w15");
    assert!(has_text_containing(&list, "42 contributions"));
    assert!(has_text_containing(&list, "3 days in a row · best 11"));
    assert!(has_text_containing(&list, "Dec"));
    // Grid cells: level 0 fill alpha .08 except last day level 4.
    let r = rects(&list);
    let cells: Vec<_> = r
        .iter()
        .filter(|(_, _, w, h, _, _, _)| (*w - *h).abs() < 0.01 && *w < 15.0)
        .collect();
    assert!(
        cells.len() > 200,
        "expected a dense year grid, got {}",
        cells.len()
    );
    let lev4 = cells
        .iter()
        .filter(|entry| entry.5 == with_alpha(rgba(theme.primary, 1.0), 1.0))
        .count();
    assert_eq!(lev4, 1);
    assert!(cells
        .iter()
        .any(|entry| entry.5 == with_alpha(rgba(theme.on_surface, 1.0), 0.08)));
    // Month labels and cells all stay inside the card.
    assert_within_bounds(&list, 0.8);

    // months=false hides month names.
    let mut b = board.clone();
    b.instances[5].opts.months = false;
    let no_months = paint_one(&b, &ready, &theme, "w15");
    assert!(!has_text_containing(&no_months, "Dec"));
    assert!(has_text_containing(&no_months, "42 contributions"));

    // stale report notes offline in the header.
    let mut stale = ready.clone();
    if let GithubStatus::Ready(r) = &mut stale.github {
        r.stale = true;
    }
    let list = paint_one(&board, &stale, &theme, "w15");
    assert!(has_text_containing(&list, "42 contributions · offline"));

    // Empty user asks for a username instead of a graph.
    let mut b = board.clone();
    b.instances[5].opts.user.clear();
    let asking = paint_one(&b, &ready, &theme, "w15");
    assert!(has_text_containing(&asking, "Your GitHub username"));
    assert!(has_text_containing(&asking, "octocat"));
    assert!(!has_text_containing(&asking, "42 contributions"));

    // Streak variant.
    b.instances[5].opts.user = "buwryme".to_string();
    b.instances[5].variant = "streak".to_string();
    let streak = paint_one(&b, &ready, &theme, "w15");
    assert!(has_text_containing(&streak, "3"));
    assert!(has_text_containing(&streak, "days in a row"));
    assert!(has_text_containing(&streak, "Best run"));
}

#[test]
fn visualiser_active_bars_gradient_flip_and_rounding() {
    let theme = custom_theme();
    let mut data = live_data();
    data.visualiser.levels = vec![0.5; 107];
    data.visualiser.active = true;
    data.visualiser.levels[0] = 1.0;
    data.visualiser.levels[106] = 0.0;
    let list = paint_one(&board(), &data, &theme, "w11");
    assert!(list.visible);
    assert!(list.bare);
    assert_eq!(
        (list.bounds.x, list.bounds.y, list.bounds.w, list.bounds.h),
        (0.0, 987.0, 1920.0, 88.0)
    );
    let r = rects(&list);
    assert_eq!(r.len(), 107);
    // Bars occupy the full width and sit on the bottom edge (987+88).
    assert!(r[0].0 >= 0.0 && r[0].0 < 20.0);
    assert!(r[106].0 + r[106].2 <= 1920.01);
    assert!((r[0].1 + r[0].3 - 1075.0).abs() < 0.01);
    // First bar is full height, last is minimum height clamp.
    assert!((r[0].3 - 88.0).abs() < 0.01);
    assert!(r[106].3 < 5.0 && r[106].3 >= 2.0);
    // Wide density gives ~107 bars, slot 17.94, gap 8.61, span ~9.3.
    assert!(r[0].2 > 8.0 && r[0].2 < 11.0);
    assert!(r[0].4[0] > 2.0); // rounded tips
                              // Gradient endpoints are pinned to the accent's tone (Lucid
                              // atTone pin): first ≈ primary, last = tertiary at the accent tone.
    let to_u8 = |c: [f32; 4]| {
        [
            (c[0] * 255.0).round() as u8,
            (c[1] * 255.0).round() as u8,
            (c[2] * 255.0).round() as u8,
        ]
    };
    let b = board();
    let wstyle = Style::resolve(&b.instances[3], &theme, 0.86, -1.0, -1.0, 1.0);
    let accent_rgb = to_u8(wstyle.accent);
    let expect_first = rgba(lucid_at_tone(accent_rgb, lucid_tone_of(accent_rgb)), 1.0);
    for (got, want) in r[0].5.iter().zip(expect_first) {
        assert!((*got - want).abs() < 0.03, "first {got} vs {want}");
    }
    let expect_last = rgba(
        lucid_at_tone(to_u8(wstyle.tertiary), lucid_tone_of(accent_rgb)),
        1.0,
    );
    for (got, want) in r[106].5.iter().zip(expect_last) {
        assert!((*got - want).abs() < 0.03, "last {got} vs {want}");
    }
    assert_ne!(r[0].5, r[106].5);
    // Middle bar fill height = 0.5 * 88 = 44.
    assert!((r[53].3 - 44.0).abs() < 0.01);
    assert_within_bounds(&list, 0.6);

    // flip hangs bars from top.
    let mut b = board();
    b.instances[3].opts.flip = true;
    let flipped = paint_one(&b, &data, &theme, "w11");
    let rf = rects(&flipped);
    assert!((rf[0].1 - 987.0).abs() < 0.01);
    // rounded=false gives square tips.
    b.instances[3].opts.flip = false;
    b.instances[3].opts.rounded = false;
    let square = paint_one(&b, &data, &theme, "w11");
    assert!(rects(&square)
        .iter()
        .all(|(_, _, _, _, radii, _, _)| *radii == [0.0; 4]));
    // mono is white; accent is the primary role.
    b.instances[3].opts.tint = VisualiserTint::Mono;
    let mono = paint_one(&b, &data, &theme, "w11");
    assert_eq!(rects(&mono)[0].5, with_alpha(WHITE, 0.92));
    b.instances[3].opts.tint = VisualiserTint::Accent;
    let accent = paint_one(&b, &data, &theme, "w11");
    assert_eq!(rects(&accent)[0].5, rgba(theme.primary, 1.0));
    // mirror centers bars vertically.
    b.instances[3].variant = "mirror".to_string();
    let mirror = paint_one(&b, &data, &theme, "w11");
    let rm = rects(&mirror);
    assert!((rm[0].1 - 987.0).abs() < 0.01);
    let mid = rm[53].1 + rm[53].3 * 0.5;
    assert!((mid - (987.0 + 44.0)).abs() < 0.6);
}

#[test]
fn visualiser_idle_options_density_and_wave() {
    let theme = ThemePalette::default();
    let mut data = live_data();
    // Idle + idleFade=true -> invisible.
    let hidden = paint_one(&board(), &data, &theme, "w11");
    assert!(!hidden.visible && hidden.items.is_empty());
    // Idle + idleFade=false -> minimum bars still visible.
    let mut b = board();
    b.instances[3].opts.idle_fade = false;
    let idle = paint_one(&b, &data, &theme, "w11");
    assert!(idle.visible);
    let r = rects(&idle);
    assert_eq!(r.len(), 107);
    assert!(r.iter().all(|(_, _, _, h, _, _, _)| *h >= 2.0 && *h < 6.0));
    // fresh shows even when inactive.
    data.visualiser.fresh = true;
    let fresh = paint_one(&board(), &data, &theme, "w11");
    assert!(fresh.visible && rects(&fresh).len() == 107);

    // Fine density maxes at 320 bands and folds differently.
    b.instances[3].opts.idle_fade = false;
    b.instances[3].opts.density = crate::widgets::Density::Fine;
    data.visualiser.fresh = false;
    data.visualiser.levels = vec![0.8; 16];
    let fine = paint_one(&b, &data, &theme, "w11");
    assert_eq!(rects(&fine).len(), 320);
    // Every folded level is 0.8, so bars are 70.4px high.
    assert!((rects(&fine)[0].3 - 88.0 * 0.8).abs() < 0.01);

    // Wave variant yields area polygon + stroke polyline.
    b.instances[3].opts.density = crate::widgets::Density::Normal;
    b.instances[3].variant = "wave".to_string();
    data.visualiser.levels = vec![0.2, 0.9, 0.4, 0.7];
    let wave = paint_one(&b, &data, &theme, "w11");
    // Wave fill is 16 gradient slices (Lucid horizontal gradient stops).
    assert_eq!(polygons(&wave).len(), 16);
    assert!(polygons(&wave).iter().all(|(pts, _)| pts.len() == 4));
    assert!(wave
        .items
        .iter()
        .any(|item| matches!(item, DrawItem::Polyline { points, .. } if points.len() == 213)));
    assert_within_bounds(&wave, 4.0);

    // frost lowers alpha compared with unfrosted.
    b.instances[3].variant = "bars".to_string();
    b.instances[3].opts.frost = false;
    let unfrost = paint_one(&b, &data, &theme, "w11");
    b.instances[3].opts.frost = true;
    let frost = paint_one(&b, &data, &theme, "w11");
    assert!(rects(&frost)[0].5[3] < rects(&unfrost)[0].5[3]);
}

#[test]
fn zoom_scales_geometry_and_text_sizes_from_top_left() {
    let theme = ThemePalette::default();
    let data = live_data();
    let mut b = board();
    let mut inst = b.instances[0].clone(); // calendar
    inst.uid = "z".to_string();
    inst.zoom = 1.5;
    inst.wx = 100.0;
    inst.wy = 100.0;
    b.instances = vec![inst];
    let list = paint_one(&b, &data, &theme, "z");
    // 255 * 1.5 = 382.5 -> 383; 260 * 1.5 = 390
    assert_eq!(
        (list.bounds.x, list.bounds.y, list.bounds.w, list.bounds.h),
        (100.0, 100.0, 383.0, 390.0)
    );
    assert_eq!(list.radius, 36.0);
    let (_, size, ..) = text_main(&list, "December");
    assert_eq!(size, 21.0); // dp(16)=14 then *1.5
    let polys = polygons(&list);
    let (x, y) = polys[0].0[0];
    assert!(x > 100.0 && x < 100.0 + 383.0);
    assert!(y > 100.0 && y < 100.0 + 390.0);
    assert_within_bounds(&list, 1.0);
}

#[test]
fn screen_filter_and_board_bounds_clamping() {
    let theme = ThemePalette::default();
    let data = live_data();
    let mut b = board();
    let primary = b.instance("w14").unwrap().clone();
    let mut secondary = primary.clone();
    secondary.uid = "sec".to_string();
    secondary.screen_name = "HDMI-A-1".to_string();
    secondary.wx = 1700.0; // should clamp to 1920-391=1529 on 1920
    let mut off = primary.clone();
    off.uid = "off".to_string();
    off.screen_name = "DP-2".to_string();
    b.instances = vec![primary, secondary, off];
    // Primary screen includes only the empty screenName entry.
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let lists = paint_board(&b, &ctx);
    let ids: Vec<&str> = lists.iter().map(|l| l.uid.as_str()).collect();
    assert_eq!(ids, ["w14"]);
    // Named screen includes only its own bucket.
    let mut named = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    named.screen_name = "HDMI-A-1";
    named.primary_screen = false;
    let lists = paint_board(&b, &named);
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].uid, "sec");
    assert_eq!(lists[0].bounds.x, 1529.0);
    // A non-primary screen does not inherit primary-screen widgets.
    let mut other = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    other.screen_name = "DP-2";
    other.primary_screen = false;
    let ids: Vec<String> = paint_board(&b, &other).into_iter().map(|l| l.uid).collect();
    assert_eq!(ids, ["off"]);
}

#[test]
fn missing_data_and_unknown_variants_are_safe() {
    let theme = ThemePalette::default();
    let data = WidgetData::at(now());
    let b = board();
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    for inst in &b.instances {
        let list = paint_widget(inst, &b, &ctx);
        assert!(list.visible || inst.kind == WidgetKind::Visualiser);
        if inst.kind != WidgetKind::Visualiser {
            assert!(
                !list.items.is_empty(),
                "{} painted nothing without data",
                inst.kind.as_str()
            );
        }
        assert!(list.bounds.w > 0.0 && list.bounds.h > 0.0);
        for item in &list.items {
            match item {
                DrawItem::Rect {
                    x, y, w, h, fill, ..
                } => {
                    assert!(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite());
                    assert!(fill.iter().all(|v| v.is_finite()));
                }
                DrawItem::Text {
                    x, y, size, color, ..
                } => {
                    assert!(x.is_finite() && y.is_finite() && size.is_finite() && *size > 0.0);
                    assert!(color.iter().all(|v| v.is_finite()));
                }
                _ => {}
            }
        }
    }
    // A weird variant string forced into the instance still paints via fallbacks.
    let mut weird = b.instance("w3").unwrap().clone();
    weird.variant = "mystery".to_string();
    let list = paint_widget(&weird, &b, &ctx);
    assert!(!list.items.is_empty());
    let mut weird_media = b.instance("w9").unwrap().clone();
    weird_media.variant = "card".to_string();
    let list = paint_widget(&weird_media, &b, &ctx);
    assert!(!list.items.is_empty());
    let mut weird_sys = b.instance("w4").unwrap().clone();
    weird_sys.variant = "bars".to_string();
    let list = paint_widget(&weird_sys, &b, &ctx);
    assert!(!list.items.is_empty());
    // All timestamps/palettes monochrome (zero-saturation) still produce opaque ink.
    let mut mono = custom_theme();
    mono.primary = [255, 255, 255];
    mono.on_primary = [0, 0, 0];
    mono.surface_container = [20, 20, 20];
    mono.on_surface = [255, 255, 255];
    let mut data = live_data();
    data.github = GithubStatus::Ready(sample_report(10, 3));
    let ctx = PaintContext::new(&mono, &data, 1920.0, 1080.0);
    let lists = paint_board(&b, &ctx);
    assert_eq!(lists.len(), 7);
    for list in &lists {
        assert!(!list.items.is_empty() || !list.visible);
    }
}

#[test]
fn widget_targets_cover_actions_tiles_days_and_profile() {
    let mut data = live_data();
    data.github = GithubStatus::Ready(sample_report(371, 4));
    data.media = Some(MediaInfo {
        title: "Song".to_string(),
        artist: "Artist".to_string(),
        duration_secs: 120.0,
        can_previous: true,
        can_next: true,
        ..MediaInfo::default()
    });
    let theme = custom_theme();
    let b = board();
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let lists = paint_board(&b, &ctx);
    for list in &lists {
        assert!(
            list.widget_targets
                .iter()
                .any(|t| t.action == WidgetAction::Card),
            "{} missing card target",
            list.uid
        );
    }
    let clock = lists.iter().find(|l| l.uid == "w18").unwrap();
    assert!(clock
        .widget_targets
        .iter()
        .any(|t| t.action == WidgetAction::Clock));
    let glance = lists.iter().find(|l| l.uid == "w14").unwrap();
    assert!(glance
        .widget_targets
        .iter()
        .any(|t| t.action == WidgetAction::Weather));
    assert!(glance
        .widget_targets
        .iter()
        .any(|t| t.action == WidgetAction::Glance));
    let system = lists.iter().find(|l| l.uid == "w4").unwrap();
    let metrics: Vec<SystemMetric> = system
        .widget_targets
        .iter()
        .filter_map(|t| match t.action {
            WidgetAction::SystemMetric(metric) => Some(metric),
            _ => None,
        })
        .collect();
    assert_eq!(
        metrics,
        vec![SystemMetric::Cpu, SystemMetric::Ram, SystemMetric::Disk]
    );
    // Tile targets match the painted tile grid (inside the card bounds).
    let card = system.bounds;
    for target in system
        .widget_targets
        .iter()
        .filter(|t| matches!(t.action, WidgetAction::SystemMetric(_)))
    {
        assert!(target.bounds.x >= card.x && target.bounds.y >= card.y);
        assert!(target.bounds.x + target.bounds.w <= card.x + card.w + 0.5);
        assert!(target.bounds.y + target.bounds.h <= card.y + card.h + 0.5);
    }
    let github = lists.iter().find(|l| l.uid == "w15").unwrap();
    assert!(github
        .widget_targets
        .iter()
        .any(|t| t.action == WidgetAction::GithubEditUser));
    assert!(github
        .widget_targets
        .iter()
        .any(|t| t.action == WidgetAction::GithubProfile));
    let days: Vec<_> = github
        .widget_targets
        .iter()
        .filter_map(|t| match t.action {
            WidgetAction::GithubDay { year, month, day } => Some((year, month, day)),
            _ => None,
        })
        .collect();
    assert!(
        days.len() > 100,
        "expected day hit regions, got {}",
        days.len()
    );
    assert_eq!(days.last().copied(), Some((2026, 12, 6)));
    let media = lists.iter().find(|l| l.uid == "w9").unwrap();
    assert!(!media.targets.is_empty());
    let calendar = lists.iter().find(|l| l.uid == "w3").unwrap();
    assert!(calendar
        .calendar_targets
        .iter()
        .any(|t| t.action == CalendarAction::Card));
    // A smaller output still produces valid pointer regions inside bounds.
    let small_ctx = PaintContext::new(&theme, &data, 1280.0, 800.0);
    let small = paint_board(&b, &small_ctx);
    for list in &small {
        for target in &list.widget_targets {
            assert!(target.bounds.x.is_finite() && target.bounds.w >= 0.0);
        }
    }
}

#[test]
fn hover_states_drive_card_tile_and_github_feedback() {
    let theme = custom_theme();
    let mut data = live_data();
    let report = sample_report(371, 4);
    let last = report.days.last().unwrap().clone();
    data.github = GithubStatus::Ready(report);
    let b = board();

    let base = paint_one(&b, &data, &theme, "w4");
    let mut ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    ctx.hovered_uid = Some("w4");
    ctx.hovered_action = Some(WidgetAction::SystemMetric(SystemMetric::Cpu));
    ctx.hover_progress = 1.0;
    let hovered = paint_board(&b, &ctx)
        .into_iter()
        .find(|l| l.uid == "w4")
        .unwrap();
    assert!(hovered.items.len() > base.items.len());
    assert!(hovered.items.iter().any(|item| matches!(
        item,
        DrawItem::Rect {
            fill,
            border: None,
            ..
        } if (fill[3] - 0.035).abs() < 1e-3
            && (fill[0] - 1.0).abs() < 1e-3
            && (fill[1] - 1.0).abs() < 1e-3
            && (fill[2] - 1.0).abs() < 1e-3
    )));

    let mut gh_ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    gh_ctx.hovered_uid = Some("w15");
    gh_ctx.hovered_action = Some(WidgetAction::GithubDay {
        year: last.year,
        month: last.month,
        day: last.day,
    });
    gh_ctx.hover_progress = 1.0;
    let gh_hover = paint_board(&b, &gh_ctx)
        .into_iter()
        .find(|l| l.uid == "w15")
        .unwrap();
    let expected_foot = format!("{} contributions on", last.count);
    assert!(has_text_containing(&gh_hover, &expected_foot));
    assert!(gh_hover.items.iter().any(|item| matches!(
        item,
        DrawItem::Rect {
            border: Some((1.5, _)),
            fill,
            ..
        } if *fill == CLEAR
    )));

    let mut user_ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    user_ctx.hovered_uid = Some("w15");
    user_ctx.hovered_action = Some(WidgetAction::GithubEditUser);
    user_ctx.hover_progress = 1.0;
    let gh_user = paint_board(&b, &user_ctx)
        .into_iter()
        .find(|l| l.uid == "w15")
        .unwrap();
    let (_, _, color, ..) = text_main(&gh_user, "buwryme");
    assert_eq!(color, rgba(theme.primary, 1.0));
}

#[test]
fn edit_overlay_draws_selection_grips_and_snap_guides() {
    let theme = custom_theme();
    let data = live_data();
    let b = board();
    let mut ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    ctx.edit_active = true;
    ctx.edit_selected = Some("w18");
    ctx.edit_guides = Some((Some(320.0), Some(240.0)));
    let lists = paint_board(&b, &ctx);
    assert_eq!(lists.len(), 8);
    let guides = lists.last().unwrap();
    assert_eq!(guides.uid, "__edit_guides");
    assert_eq!(guides.items.len(), 2);
    let clock = lists.iter().find(|l| l.uid == "w18").unwrap();
    // Lucid chrome: the marquee selection overlay is a 2px accent
    // border over a faint accent fill; the edit outline itself is a
    // quiet 1px clear-filled line on every card while immersive.
    assert!(clock.items.iter().any(|item| matches!(
        item,
        DrawItem::Rect {
            border: Some((2.0, _)),
            fill,
            ..
        } if fill[3] > 0.0 && fill[3] < 0.5
    )));
    assert!(clock.items.iter().any(|item| matches!(
        item,
        DrawItem::Rect {
            border: Some((1.0, _)),
            fill,
            ..
        } if *fill == CLEAR
    )));
}

fn text_tabular(list: &WidgetDrawList, needle: &str) -> Option<bool> {
    list.items.iter().find_map(|item| match item {
        DrawItem::Text { text, tabular, .. } if text == needle => Some(*tabular),
        _ => None,
    })
}

#[test]
fn system_variants_bars_rings_graph_compact_network() {
    let theme = custom_theme();
    let mut data = live_data();
    data.system.cpu_history = vec![0.2, 0.5, 0.34, 0.6];
    data.system.down_history = vec![1.0e6, 2.4e6, 1.8e6];
    data.system.up_history = vec![1.0e5, 3.1e5, 2.0e5];
    data.system.load1 = 1.2;
    data.system.net_down_bps = 2.4e6;
    data.system.net_up_bps = 310_000.0;
    let b = board();
    let paint = |variant: &str| {
        let mut inst = b.instance("w4").unwrap().clone();
        inst.variant = variant.to_string();
        let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
        paint_widget(&inst, &b, &ctx)
    };

    let bars = paint("bars");
    for expected in ["Processor", "Memory", "Disk", "34%", "62%", "48%"] {
        assert!(
            has_text_containing(&bars, expected),
            "bars missing {expected}"
        );
    }
    assert!(
        has_text_containing(&bars, "9.8 of 16 GB"),
        "bars ram detail"
    );
    assert!(
        has_text_containing(&bars, "240 GB free"),
        "bars disk detail"
    );
    assert_eq!(text_tabular(&bars, "62%"), Some(true), "bars value tabular");
    assert_within_bounds(&bars, 1.0);

    let rings = paint("rings");
    for expected in ["CPU", "RAM", "Disk", "34%", "62%", "48%"] {
        assert!(
            has_text_containing(&rings, expected),
            "rings missing {expected}"
        );
    }
    assert_eq!(
        text_tabular(&rings, "34%"),
        Some(true),
        "rings value tabular"
    );
    let arcs = rings
        .items
        .iter()
        .filter(|item| matches!(item, DrawItem::Polygon { points, .. } if points.len() > 24))
        .count();
    assert!(arcs >= 3, "expected the rings to use continuous paths");
    assert_within_bounds(&rings, 1.0);

    let graph = paint("graph");
    assert!(has_text_containing(&graph, "Processor"), "graph head");
    assert!(has_text_containing(&graph, "load 1.2"), "graph load");
    assert!(has_text_containing(&graph, "62%"), "graph ram chip");
    assert_eq!(
        text_tabular(&graph, "34%"),
        Some(true),
        "graph value tabular"
    );
    assert!(
        graph
            .items
            .iter()
            .any(|item| matches!(item, DrawItem::Polyline { .. })),
        "graph spark"
    );
    assert_within_bounds(&graph, 1.0);

    let compact = paint("compact");
    for expected in ["CPU", "RAM", "Disk"] {
        assert!(
            has_text_containing(&compact, expected),
            "compact missing {expected}"
        );
    }
    assert_eq!(
        text_tabular(&compact, "48%"),
        Some(true),
        "compact value tabular"
    );
    assert_within_bounds(&compact, 1.0);

    let network = paint("network");
    assert!(has_text_containing(&network, "Down"), "network down label");
    assert!(has_text_containing(&network, "Up"), "network up label");
    assert!(
        has_text_containing(&network, "2.3 MB/s"),
        "network down rate"
    );
    assert!(has_text_containing(&network, "303 KB/s"), "network up rate");
    assert_eq!(
        text_tabular(&network, "2.3 MB/s"),
        Some(true),
        "network rate tabular"
    );
    let net_lines = network
        .items
        .iter()
        .filter(|item| matches!(item, DrawItem::Polyline { .. }))
        .count();
    assert!(net_lines >= 2, "network sparks {net_lines}");
    assert_within_bounds(&network, 1.0);
}

#[test]
fn media_variants_paint_and_title_elision_follows_scroll() {
    let theme = custom_theme();
    let mut data = live_data();
    data.media = Some(MediaInfo {
        title: "A Very Long Track Title That Keeps Going And Going".to_string(),
        artist: "Some Artist".to_string(),
        playing: true,
        position_secs: 30.0,
        duration_secs: 200.0,
        can_previous: true,
        can_next: true,
        ..MediaInfo::default()
    });
    let b = board();
    let paint = |variant: &str, scroll: bool| {
        let mut inst = b.instance("w9").unwrap().clone();
        inst.variant = variant.to_string();
        let (bw, bh) = inst.kind.default_size(variant);
        inst.bw = bw;
        inst.bh = bh;
        inst.opts.scroll = scroll;
        let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
        paint_widget(&inst, &b, &ctx)
    };
    let has_action = |list: &WidgetDrawList, action: MediaControl| {
        list.targets.iter().any(|t| t.action == action)
    };

    for variant in ["card", "row", "art", "disc", "pill", "orbit", "capsule"] {
        let list = paint(variant, true);
        assert!(list.visible, "{variant}");
        assert!(!list.items.is_empty(), "{variant} painted nothing");
        assert_within_bounds(&list, 2.0);
    }

    let card = paint("card", true);
    for action in [
        MediaControl::Toggle,
        MediaControl::Previous,
        MediaControl::Next,
    ] {
        assert!(has_action(&card, action), "card missing {action:?}");
    }
    assert!(has_text_containing(&card, "0:30"), "card seek position");
    assert!(has_text_containing(&card, "3:20"), "card seek length");

    let row_scroll = paint("row", true);
    let row_title = only_texts(&row_scroll)
        .into_iter()
        .map(|(t, ..)| t)
        .find(|t| t.starts_with("A Very Long"))
        .expect("row scrolling title");
    assert!(
        !row_title.contains('\u{2026}'),
        "scrolling title must clip, got {row_title}"
    );
    assert!(row_title.len() < "A Very Long Track Title That Keeps Going And Going".len());
    let row_elide = paint("row", false);
    assert!(
        has_text_containing(&row_elide, "\u{2026}"),
        "non-scrolling title must elide"
    );

    let disc = paint("disc", true);
    assert!(
        !has_text_containing(&disc, "A Very Long"),
        "disc must not draw a title"
    );
    assert!(
        !has_action(&disc, MediaControl::Toggle),
        "disc play hidden while playing"
    );

    for variant in ["art", "pill", "orbit", "capsule"] {
        let list = paint(variant, true);
        assert!(has_action(&list, MediaControl::Toggle), "{variant} toggle");
        assert!(has_text_containing(&list, "A Very Long"), "{variant} title");
    }
    assert!(
        has_action(&paint("pill", true), MediaControl::Next),
        "pill next"
    );
    assert!(
        has_action(&paint("orbit", true), MediaControl::Next),
        "orbit next"
    );
    assert!(
        has_action(&paint("capsule", true), MediaControl::Next),
        "capsule next"
    );
}

fn oval_theme(light: bool) -> ThemePalette {
    let mut theme = ThemePalette::default();
    if light {
        theme.primary = [52, 96, 200];
        theme.on_primary = [255, 255, 255];
        theme.primary_container = [180, 200, 250];
        theme.on_primary_container = [10, 30, 80];
        theme.surface = [250, 248, 240];
        theme.surface_container = [235, 233, 225];
        theme.surface_container_high = [228, 226, 216];
        theme.on_surface = [20, 20, 22];
        theme.on_surface_variant = [70, 72, 78];
    } else {
        theme.primary = [205, 199, 172];
        theme.on_primary = [36, 33, 15];
        theme.primary_container = [122, 117, 93];
        theme.on_primary_container = [255, 255, 255];
        theme.surface = [20, 19, 17];
        theme.surface_container = [38, 36, 34];
        theme.surface_container_high = [48, 47, 44];
        theme.on_surface = [248, 244, 239];
        theme.on_surface_variant = [190, 186, 175];
    }
    theme
}

fn rel_luminance(color: Rgba) -> f32 {
    let lin = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(color[0]) + 0.7152 * lin(color[1]) + 0.0722 * lin(color[2])
}

fn contrast_ratio(a: Rgba, b: Rgba) -> f32 {
    let (hi, lo) = {
        let (x, y) = (rel_luminance(a), rel_luminance(b));
        if x >= y {
            (x, y)
        } else {
            (y, x)
        }
    };
    (hi + 0.05) / (lo + 0.05)
}

fn tone_of(color: Rgba) -> f32 {
    lucid_tone_of([
        (color[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (color[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (color[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    ])
}

/// Paints an oval clock and returns (face fill, band fill, band size, time ink)
/// in draw order: the round face must come before the accent band rect,
/// and the time text after it (Lucid ClockWidget.qml oval stack). The
/// face is a pill rect, not a polygon: the scene composites shapes
/// after rects, so a polygon face would paint over the band.
fn oval_parts(
    theme: &ThemePalette,
    bw: f32,
    bh: f32,
    seconds: bool,
    tone: Tone,
) -> (Rgba, Rgba, (f32, f32, f32), Rgba) {
    let data = WidgetData::at(now());
    let mut inst = board().instance("w18").unwrap().clone();
    inst.variant = "oval".to_string();
    inst.opts.tone = tone;
    inst.opts.seconds = seconds;
    inst.bw = bw;
    inst.bh = bh;
    let ctx = PaintContext::new(theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&inst, &board(), &ctx);
    let face_idx = list
        .items
        .iter()
        .position(|i| matches!(i, DrawItem::Rect { .. }))
        .expect("oval face rect");
    let face = match &list.items[face_idx] {
        DrawItem::Rect {
            fill, radii, w, h, ..
        } => {
            assert!(
                (radii[0] - *w * 0.5).abs() < 1.5 && (*w - *h).abs() < 1.5,
                "face must be a round pill rect"
            );
            *fill
        }
        _ => unreachable!(),
    };
    let band_idx = face_idx
        + 1
        + list.items[face_idx + 1..]
            .iter()
            .position(|i| matches!(i, DrawItem::Rect { .. }))
            .expect("oval accent band rect");
    let (band, band_w, band_h, band_r) = match &list.items[band_idx] {
        DrawItem::Rect {
            w, h, radii, fill, ..
        } => (*fill, *w, *h, radii[0]),
        _ => unreachable!(),
    };
    let time_idx = list
        .items
        .iter()
        .position(|i| matches!(i, DrawItem::Text { text, .. } if text.contains(':')))
        .expect("oval time text");
    assert!(band_idx < time_idx, "band must paint before the time text");
    let ink = match &list.items[time_idx] {
        DrawItem::Text { color, .. } => *color,
        _ => unreachable!(),
    };
    (face, band, (band_w, band_h, band_r), ink)
}

#[test]
fn oval_dark_theme_band_visible_and_text_contrasts() {
    let theme = oval_theme(false);
    let (face, band, _, ink) = oval_parts(&theme, 220.0, 220.0, false, Tone::Auto);
    assert!(
        (tone_of(band) - tone_of(face)).abs() >= 15.0,
        "dark band tone {} vs face tone {} must stay visibly apart",
        tone_of(band),
        tone_of(face)
    );
    assert!(
        tone_of(ink) < 35.0,
        "dark theme on-fill ink must be deep, got tone {}",
        tone_of(ink)
    );
    assert!(
        contrast_ratio(ink, band) >= 4.5,
        "dark time ink on band contrast {} < 4.5",
        contrast_ratio(ink, band)
    );
}

#[test]
fn oval_light_theme_band_visible_and_text_contrasts() {
    let theme = oval_theme(true);
    let (face, band, _, ink) = oval_parts(&theme, 220.0, 220.0, false, Tone::Auto);
    assert!(
        (tone_of(band) - tone_of(face)).abs() >= 15.0,
        "light band tone {} vs face tone {} must stay visibly apart",
        tone_of(band),
        tone_of(face)
    );
    // Lucid fgOnFill is tone 98 in light schemes (Theme.qml): pale ink on
    // the tone-40 primary band, never the dark tone-20 ink.
    assert!(
        tone_of(ink) > 80.0,
        "light theme on-fill ink must be pale, got tone {}",
        tone_of(ink)
    );
    assert!(
        contrast_ratio(ink, band) >= 4.0,
        "light time ink on band contrast {} < 4.0",
        contrast_ratio(ink, band)
    );
}

#[test]
fn oval_collapsed_palette_band_and_text_recover() {
    // Primary dragged to the face's own tone (deep punch / dark primary):
    // the band must be pushed off the face tone and the ink flipped to
    // the pale on-fill, instead of a dark ink on a dark band.
    let mut theme = oval_theme(true);
    theme.primary = lucid_at_tone(theme.primary, 30.0);
    theme.primary_container = lucid_at_tone(theme.primary_container, 60.0);
    let (face, band, _, ink) = oval_parts(&theme, 220.0, 220.0, false, Tone::Auto);
    assert!(
        (tone_of(band) - tone_of(face)).abs() >= 15.0,
        "collapsed band tone {} vs face tone {} must be separated",
        tone_of(band),
        tone_of(face)
    );
    assert!(
        contrast_ratio(ink, band) >= 3.5,
        "collapsed-palette time ink on band contrast {} < 3.5",
        contrast_ratio(ink, band)
    );
}

#[test]
fn oval_band_geometry_holds_across_scales_and_states() {
    for light in [false, true] {
        let theme = oval_theme(light);
        for (bw, bh) in [(88.0, 88.0), (220.0, 220.0), (440.0, 180.0), (160.0, 320.0)] {
            for seconds in [false, true] {
                let (face, band, (band_w, band_h, band_r), ink) =
                    oval_parts(&theme, bw, bh, seconds, Tone::Auto);
                let d = bw.min(bh);
                // Screen-space band tracks the body pill: 84% x 38% of d,
                // fully rounded (radius = half the band height).
                assert!(
                    (band_w / band_h - 0.84 / 0.38).abs() < 0.12,
                    "band must keep the 84x38 pill aspect at {bw}x{bh}, got {band_w}x{band_h}"
                );
                assert!(band_w <= d * 1.05, "band wider than the face at {bw}x{bh}");
                assert!(
                    band_w > 0.0 && band_h > 0.0,
                    "band must have area at {bw}x{bh}"
                );
                assert!(
                    (band_r - band_h * 0.5).abs() < 1.5,
                    "band must stay a pill (radius half height) at {bw}x{bh}, got r={band_r} h={band_h}"
                );
                assert!(
                    (tone_of(band) - tone_of(face)).abs() >= 15.0,
                    "band hidden against face at {bw}x{bh} light={light} seconds={seconds}"
                );
                assert!(
                    contrast_ratio(ink, band) >= 3.5,
                    "time ink contrast {} at {bw}x{bh} light={light} seconds={seconds}",
                    contrast_ratio(ink, band)
                );
            }
        }
        // Secondary/tertiary tones take the same care as primary.
        for tone in [Tone::Secondary, Tone::Tertiary] {
            let (face, band, _, ink) = oval_parts(&theme, 220.0, 220.0, true, tone);
            assert!(
                (tone_of(band) - tone_of(face)).abs() >= 15.0,
                "tone {tone:?} band hidden against face (light={light})"
            );
            assert!(
                contrast_ratio(ink, band) >= 3.5,
                "tone {tone:?} time ink contrast {} (light={light})",
                contrast_ratio(ink, band)
            );
        }
    }
}

#[test]
fn progress_bars_are_static_under_hover_and_time() {
        // Regression: hovering the Progress bars widget used to flow
        // the waves (phase from the frame clock), so pointer motion
        // visibly crawled across the card. The bars are pinned at
        // phase 0: hovered/late-frame paints equal the resting paint.
        let config = r#"{"instances":[{"uid":"wp","type":"progress","variant":"bars","wx":0,"wy":0,"bw":320,"bh":240,"zOrder":1,"opts":{"span":"day","tone":"auto"}}]}"#;
        let b = WidgetBoard::parse(config.as_bytes()).unwrap();
        let data = live_data();
        let theme = ThemePalette::default();
        let paint = |hovered: bool, frame_seconds: f32| {
            let mut ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
            ctx.hovered_uid = hovered.then_some("wp");
            ctx.frame_seconds = frame_seconds;
            paint_board(&b, &ctx)
                .into_iter()
                .find(|l| l.uid == "wp")
                .expect("progress widget painted")
        };
        let rested = paint(false, 0.0);
        let hovered_late = paint(true, 37.5);
        let hovered_early = paint(true, 0.35);
        let rested_late = paint(false, 37.5);
        assert_eq!(polygons(&rested), polygons(&hovered_late));
        assert_eq!(polygons(&rested), polygons(&hovered_early));
        assert_eq!(polygons(&rested), polygons(&rested_late));
        assert!(!polygons(&rested).is_empty(), "bars must still paint");
    }
