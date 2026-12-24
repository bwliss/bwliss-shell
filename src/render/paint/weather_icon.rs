// SPDX-License-Identifier: LicenseRef-Unknown
//! Bar weather icon: Lucid `WeatherIcon` two-tone filled parts.
//!
//! Lucid cuts each weather symbol into shaped parts (sun disc, rays,
//! moon, drops, flakes, bolts, mist, cloud) and fills cloud/mist parts
//! with the subtext ink and everything else with the accent tint
//! (`lucidwidgets/WeatherIcon.qml`, `tint: Theme.accent` /
//! `cloudColor: Theme.subtext` on the bar). The part paths below are
//! the same generated Material Symbols outlines Lucid ships, cut into
//! parts (`lucidui/SymbolPaths.js` `parts`, from
//! google/material-design-icons; see `assets/symbols/LICENSE`).
//! The bar draws them static (`animate: false`), so no part motion is
//! reproduced here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::look::js_round;
use crate::render::{Rgba, Scene};
use crate::shapes::{Cubic, ShapeGeometry};
use crate::widgets::{WeatherInfo, WeatherKind};

#[derive(Clone, Copy)]
struct WeatherPart {
    role: &'static str,
    path: &'static str,
}

#[derive(Clone, Copy)]
struct WeatherSymbolParts {
    symbol: &'static str,
    parts: &'static [WeatherPart],
}

const WEATHER_PARTS: &[WeatherSymbolParts] = &[
    WeatherSymbolParts {
        symbol: "clear_day",
        parts: &[
            WeatherPart { role: "ray", path: "M12 5Q11.575 5 11.288 4.713T11 4L11 2Q11 1.575 11.288 1.288T12 1Q12.425 1 12.713 1.288T13 2L13 4Q13 4.425 12.713 4.713T12 5Z" },
            WeatherPart { role: "ray", path: "M16.95 7.05Q16.675 6.775 16.675 6.363T16.95 5.65L18.35 4.225Q18.65 3.925 19.062 3.925T19.775 4.225Q20.05 4.5 20.05 4.925T19.775 5.625L18.35 7.05Q18.075 7.325 17.65 7.325T16.95 7.05Z" },
            WeatherPart { role: "ray", path: "M20 13Q19.575 13 19.288 12.713T19 12Q19 11.575 19.288 11.288T20 11L22 11Q22.425 11 22.713 11.288T23 12Q23 12.425 22.713 12.713T22 13L20 13Z" },
            WeatherPart { role: "ray", path: "M12 23Q11.575 23 11.288 22.713T11 22L11 20Q11 19.575 11.288 19.288T12 19Q12.425 19 12.713 19.288T13 20L13 22Q13 22.425 12.713 22.713T12 23Z" },
            WeatherPart { role: "ray", path: "M5.65 7.05L4.225 5.65Q3.925 5.35 3.925 4.925T4.225 4.225Q4.5 3.95 4.925 3.95T5.625 4.225L7.05 5.65Q7.325 5.925 7.325 6.35T7.05 7.05Q6.75 7.325 6.35 7.325T5.65 7.05Z" },
            WeatherPart { role: "ray", path: "M18.35 19.775L16.95 18.35Q16.675 18.05 16.675 17.637T16.95 16.95Q17.225 16.675 17.637 16.675T18.35 16.95L19.775 18.35Q20.075 18.625 20.062 19.05T19.775 19.775Q19.475 20.075 19.05 20.075T18.35 19.775Z" },
            WeatherPart { role: "ray", path: "M2 13Q1.575 13 1.288 12.713T1 12Q1 11.575 1.288 11.288T2 11L4 11Q4.425 11 4.713 11.288T5 12Q5 12.425 4.713 12.713T4 13L2 13Z" },
            WeatherPart { role: "ray", path: "M4.225 19.775Q3.95 19.5 3.95 19.075T4.225 18.375L5.65 16.95Q5.925 16.675 6.338 16.675T7.05 16.95Q7.35 17.25 7.35 17.663T7.05 18.375L5.65 19.775Q5.35 20.075 4.925 20.075T4.225 19.775Z" },
            WeatherPart { role: "sun", path: "M12 18Q9.5 18 7.75 16.25T6 12Q6 9.5 7.75 7.75T12 6Q14.5 6 16.25 7.75T18 12Q18 14.5 16.25 16.25T12 18Z" },
        ],
    },
    WeatherSymbolParts {
        symbol: "clear_night",
        parts: &[
            WeatherPart { role: "moon", path: "M13.1 23Q11 23 9.162 22.2T5.963 20.038Q4.6 18.675 3.8 16.838T3 12.9Q3 9.25 5.325 6.463T11.25 3Q10.8 5.475 11.525 7.838T14.025 11.975Q15.8 13.75 18.163 14.475T23 14.75Q22.35 18.35 19.55 20.675T13.1 23Z" },
        ],
    },
    WeatherSymbolParts {
        symbol: "partly_cloudy_day",
        parts: &[
            WeatherPart { role: "ray", path: "M18.35 19.775L16.95 18.35Q16.675 18.05 16.675 17.637T16.95 16.95Q17.225 16.675 17.637 16.675T18.35 16.95L19.775 18.35Q20.075 18.65 20.075 19.062T19.775 19.775Q19.475 20.075 19.062 20.075T18.35 19.775Z" },
            WeatherPart { role: "sun", path: "M14.975 17.2Q14.875 15.625 13.838 14.475T11.225 13.05Q10.45 11.7 9.138 10.913T6.25 10Q6.9 8.175 8.475 7.088T12 6Q14.5 6 16.25 7.75T18 12Q18 13.625 17.2 15.013T14.975 17.2Z" },
            WeatherPart { role: "ray", path: "M20 13Q19.575 13 19.288 12.713T19 12Q19 11.575 19.288 11.288T20 11L22 11Q22.425 11 22.713 11.288T23 12Q23 12.425 22.713 12.713T22 13L20 13Z" },
            WeatherPart { role: "ray", path: "M5.65 7.05L4.225 5.625Q3.95 5.35 3.95 4.925T4.225 4.225Q4.525 3.925 4.938 3.925T5.65 4.225L7.05 5.65Q7.325 5.95 7.325 6.363T7.05 7.05Q6.775 7.325 6.35 7.325T5.65 7.05Z" },
            WeatherPart { role: "ray", path: "M16.95 7.05Q16.675 6.775 16.675 6.363T16.95 5.65L18.35 4.225Q18.65 3.925 19.062 3.925T19.775 4.225Q20.05 4.5 20.05 4.925T19.775 5.625L18.35 7.05Q18.075 7.325 17.65 7.325T16.95 7.05Z" },
            WeatherPart { role: "ray", path: "M12 5Q11.575 5 11.288 4.713T11 4L11 2Q11 1.575 11.288 1.288T12 1Q12.425 1 12.713 1.288T13 2L13 4Q13 4.425 12.713 4.713T12 5Z" },
            WeatherPart { role: "cloud", path: "M6 20Q4.35 20 3.175 18.825T2 16Q2 14.35 3.175 13.175T6 12Q7.2 12 8.213 12.65T9.675 14.425L9.925 15L10.525 15Q11.575 15 12.288 15.725T13 17.5Q13 18.55 12.275 19.275T10.5 20L6 20Z" },
        ],
    },
    WeatherSymbolParts {
        symbol: "partly_cloudy_night",
        parts: &[
            WeatherPart { role: "moon", path: "M14.025 11.975Q15.525 13.475 17.488 14.238T21.575 14.85Q21.85 14.825 22.062 14.925T22.425 15.225Q22.575 15.425 22.625 15.65T22.6 16.125Q21.725 19.15 19.088 21.05T13.325 23Q14.125 22.35 14.562 21.438T15 19.5Q15 17.8 13.938 16.562T11.225 15.075Q10.425 13.65 9.037 12.825T6 12Q5.2 12 4.438 12.2T3 12.8Q3.05 9.525 4.913 7T9.85 3.45Q10.1 3.375 10.338 3.425T10.775 3.625Q10.975 3.775 11.088 3.988T11.175 4.475Q11.05 6.625 11.775 8.537T14.025 11.975Z" },
            WeatherPart { role: "cloud", path: "M6 14Q7.2 14 8.2 14.65T9.675 16.425L9.925 17L10.55 17Q11.6 17 12.3 17.738T13 19.5Q13 20.55 12.275 21.275T10.5 22L6 22Q4.35 22 3.175 20.825T2 18Q2 16.325 3.175 15.163T6 14Z" },
        ],
    },
    WeatherSymbolParts {
        symbol: "cloud",
        parts: &[
            WeatherPart { role: "cloud", path: "M6.5 20Q4.225 20 2.613 18.425T1 14.575Q1 12.625 2.175 11.1T5.25 9.15Q5.875 6.85 7.75 5.425T12 4Q14.925 4 16.963 6.038T19 11Q20.725 11.2 21.863 12.488T23 15.5Q23 17.375 21.688 18.688T18.5 20L6.5 20Z" },
        ],
    },
    WeatherSymbolParts {
        symbol: "rainy",
        parts: &[
            WeatherPart { role: "drop", path: "M13.95 21.9Q13.575 22.1 13.188 21.963T12.6 21.45L11.1 18.45Q10.9 18.075 11.038 17.688T11.55 17.1Q11.925 16.9 12.312 17.038T12.9 17.55L14.4 20.55Q14.6 20.925 14.463 21.312T13.95 21.9Z" },
            WeatherPart { role: "drop", path: "M19.95 21.9Q19.575 22.1 19.188 21.963T18.6 21.45L17.1 18.45Q16.9 18.075 17.038 17.688T17.55 17.1Q17.925 16.9 18.312 17.038T18.9 17.55L20.4 20.55Q20.6 20.925 20.463 21.312T19.95 21.9Z" },
            WeatherPart { role: "drop", path: "M7.95 21.9Q7.575 22.1 7.188 21.963T6.6 21.45L5.1 18.45Q4.9 18.075 5.038 17.688T5.55 17.1Q5.925 16.9 6.312 17.038T6.9 17.55L8.4 20.55Q8.6 20.925 8.463 21.312T7.95 21.9Z" },
            WeatherPart { role: "cloud", path: "M7.5 16Q5.225 16 3.613 14.388T2 10.5Q2 8.425 3.375 6.875T6.775 5.05Q7.575 3.625 8.963 2.812T12 2Q14.25 2 15.913 3.438T17.925 7.025Q19.65 7.175 20.825 8.45T22 11.5Q22 13.375 20.688 14.688T17.5 16L7.5 16Z" },
        ],
    },
    WeatherSymbolParts {
        symbol: "weather_snowy",
        parts: &[
            WeatherPart { role: "flake", path: "M6.5 19Q5.975 19 5.613 18.637T5.25 17.75Q5.25 17.225 5.613 16.863T6.5 16.5Q7.025 16.5 7.388 16.863T7.75 17.75Q7.75 18.275 7.388 18.637T6.5 19Z" },
            WeatherPart { role: "flake", path: "M9.5 22Q8.975 22 8.613 21.638T8.25 20.75Q8.25 20.225 8.613 19.863T9.5 19.5Q10.025 19.5 10.388 19.863T10.75 20.75Q10.75 21.275 10.388 21.638T9.5 22Z" },
            WeatherPart { role: "flake", path: "M12.5 19Q11.975 19 11.613 18.637T11.25 17.75Q11.25 17.225 11.613 16.863T12.5 16.5Q13.025 16.5 13.388 16.863T13.75 17.75Q13.75 18.275 13.388 18.637T12.5 19Z" },
            WeatherPart { role: "flake", path: "M18.5 19Q17.975 19 17.613 18.637T17.25 17.75Q17.25 17.225 17.613 16.863T18.5 16.5Q19.025 16.5 19.388 16.863T19.75 17.75Q19.75 18.275 19.388 18.637T18.5 19Z" },
            WeatherPart { role: "flake", path: "M15.5 22Q14.975 22 14.613 21.638T14.25 20.75Q14.25 20.225 14.613 19.863T15.5 19.5Q16.025 19.5 16.387 19.863T16.75 20.75Q16.75 21.275 16.387 21.638T15.5 22Z" },
            WeatherPart { role: "cloud", path: "M7.5 15Q5.225 15 3.613 13.388T2 9.5Q2 7.425 3.375 5.875T6.775 4.05Q7.575 2.625 8.963 1.812T12 1Q14.25 1 15.913 2.438T17.925 6.025Q19.65 6.175 20.825 7.45T22 10.5Q22 12.375 20.688 13.688T17.5 15L7.5 15Z" },
        ],
    },
    WeatherSymbolParts {
        symbol: "thunderstorm",
        parts: &[
            WeatherPart { role: "bolt", path: "M13 22.35L13.9 21.325L13.05 20.9Q12.625 20.675 12.525 20.2T12.75 19.35L14.5 17.35Q14.625 17.175 14.838 17.088T15.25 17Q15.9 17 16.163 17.575T16 18.65L15.1 19.675L15.95 20.1Q16.375 20.325 16.475 20.8T16.25 21.65L14.5 23.65Q14.375 23.825 14.163 23.913T13.75 24Q13.1 24 12.838 23.425T13 22.35Z" },
            WeatherPart { role: "bolt", path: "M7 22.35L7.9 21.325L7.05 20.9Q6.625 20.675 6.525 20.2T6.75 19.35L8.5 17.35Q8.625 17.175 8.838 17.088T9.25 17Q9.9 17 10.163 17.575T10 18.65L9.1 19.675L9.95 20.1Q10.375 20.325 10.475 20.8T10.25 21.65L8.5 23.65Q8.375 23.825 8.162 23.913T7.75 24Q7.1 24 6.838 23.425T7 22.35Z" },
            WeatherPart { role: "cloud", path: "M7.5 16Q5.225 16 3.613 14.388T2 10.5Q2 8.425 3.375 6.875T6.775 5.05Q7.575 3.625 8.963 2.812T12 2Q14.25 2 15.913 3.438T17.925 7.025Q19.65 7.175 20.825 8.45T22 11.5Q22 13.375 20.688 14.688T17.5 16L7.5 16Z" },
        ],
    },
    WeatherSymbolParts {
        symbol: "foggy",
        parts: &[
            WeatherPart { role: "mist", path: "M18 19Q17.575 19 17.288 18.713T17 18Q17 17.575 17.288 17.288T18 17Q18.425 17 18.713 17.288T19 18Q19 18.425 18.713 18.713T18 19Z" },
            WeatherPart { role: "mist", path: "M7 22Q6.575 22 6.288 21.713T6 21Q6 20.575 6.288 20.288T7 20Q7.425 20 7.713 20.288T8 21Q8 21.425 7.713 21.713T7 22Z" },
            WeatherPart { role: "mist", path: "M6 19Q5.575 19 5.288 18.713T5 18Q5 17.575 5.288 17.288T6 17L15 17Q15.425 17 15.713 17.288T16 18Q16 18.425 15.713 18.713T15 19L6 19Z" },
            WeatherPart { role: "mist", path: "M10 22Q9.575 22 9.287 21.713T9 21Q9 20.575 9.287 20.288T10 20L17 20Q17.425 20 17.713 20.288T18 21Q18 21.425 17.713 21.713T17 22L10 22Z" },
            WeatherPart { role: "cloud", path: "M7.5 16Q5.225 16 3.613 14.388T2 10.5Q2 8.425 3.375 6.875T6.775 5.05Q7.575 3.625 8.963 2.812T12 2Q14.25 2 15.913 3.438T17.925 7.025Q19.65 7.175 20.825 8.45T22 11.5Q22 13.375 20.688 14.688T17.5 16L7.5 16Z" },
        ],
    },
];

/// The Lucid `WeatherIcon` symbol for a report, via `WeatherSource.kindFor`
/// bands (already folded into [`WeatherInfo::kind`]).
pub(super) fn weather_symbol(info: &WeatherInfo) -> &'static str {
    use WeatherKind::*;
    match (info.kind(), info.night()) {
        (Clear, true) => "clear_night",
        (Clear, false) => "clear_day",
        (PartlyCloudy, true) => "partly_cloudy_night",
        (PartlyCloudy, false) => "partly_cloudy_day",
        (Fog, _) => "foggy",
        (Drizzle | Rain, _) => "rainy",
        (Snow, _) => "weather_snowy",
        (Thunder, _) => "thunderstorm",
        (Cloudy, _) => "cloud",
    }
}

fn cached_parts(symbol: &str) -> Option<&'static Vec<(bool, Arc<ShapeGeometry>)>> {
    static CACHE: OnceLock<HashMap<&'static str, Vec<(bool, Arc<ShapeGeometry>)>>> =
        OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        let mut map = HashMap::new();
        for entry in WEATHER_PARTS {
            let mut parts = Vec::with_capacity(entry.parts.len());
            for part in entry.parts {
                if let Some(outline) = outline_from_path(part.path) {
                    let muted = part.role == "cloud" || part.role == "mist";
                    parts.push((muted, Arc::new(outline)));
                }
            }
            map.insert(entry.symbol, parts);
        }
        map
    });
    cache.get(symbol)
}

/// Paints the two-tone filled weather icon centred on `(cx, cy)` inside
/// the `icon_box` the layout reserved. Lucid draws the 24-grid symbol at
/// `round(size * 1.1)` centred in the box. Returns `false` when no part
/// geometry is available, so the caller can fall back to a glyph.
pub(super) fn paint_weather_icon(
    scene: &mut Scene,
    info: &WeatherInfo,
    cx: f32,
    cy: f32,
    icon_box: f32,
    tint: Rgba,
    cloud: Rgba,
) -> bool {
    if !(icon_box > 0.0) || !cx.is_finite() || !cy.is_finite() {
        return false;
    }
    let Some(asset) = raster_weather_icon(weather_symbol(info), tint, cloud) else {
        return false;
    };
    let drawn = js_round(icon_box * 1.1);
    scene.image(cx - drawn * 0.5, cy - drawn * 0.5, drawn, drawn, asset, 1.0);
    true
}

// Rasterize the complete symbol as one premultiplied image: overlapping
// antialias fringes from individually tessellated parts otherwise create
// visible seams and a halo at bar sizes. The renderer caches the uploaded
// asset and its filtered display-size variants.
fn raster_weather_icon(
    symbol: &'static str,
    tint: Rgba,
    cloud: Rgba,
) -> Option<Arc<bwliss_shell::icons::IconAsset>> {
    use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
    type Key = (&'static str, [u8; 4], [u8; 4]);
    static CACHE: OnceLock<Mutex<HashMap<Key, Arc<bwliss_shell::icons::IconAsset>>>> =
        OnceLock::new();
    let quantize = |c: Rgba| c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    let key = (symbol, quantize(tint), quantize(cloud));
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(asset) = cache.lock().ok()?.get(&key).cloned() {
        return Some(asset);
    }
    const SIZE: u32 = 96;
    let mut pixmap = Pixmap::new(SIZE, SIZE)?;
    for (muted, outline) in cached_parts(symbol)? {
        let mut path = PathBuilder::new();
        let first = outline.cubics.first()?.points;
        path.move_to(first[0] * SIZE as f32, first[1] * SIZE as f32);
        for curve in &outline.cubics {
            let p = curve.points;
            path.cubic_to(
                p[2] * SIZE as f32,
                p[3] * SIZE as f32,
                p[4] * SIZE as f32,
                p[5] * SIZE as f32,
                p[6] * SIZE as f32,
                p[7] * SIZE as f32,
            );
        }
        path.close();
        let mut paint = Paint::default();
        let color = if *muted { key.2 } else { key.1 };
        paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
        paint.anti_alias = true;
        pixmap.fill_path(
            &path.finish()?,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let asset = Arc::new(
        bwliss_shell::icons::IconAsset::from_premultiplied_rgba(SIZE, SIZE, pixmap.take()).ok()?,
    );
    let mut cache = cache.lock().ok()?;
    if cache.len() >= 128 {
        cache.clear();
    }
    Some(cache.entry(key).or_insert(asset).clone())
}

/// Parses one absolute SVG path (`M`/`L`/`Q`/`T`/`Z`, the only commands
/// the part outlines use) on the 24-unit Material grid into a normalized
/// `(0..1)2` cubic outline for [`Scene::shape_outline`].
fn outline_from_path(path: &str) -> Option<ShapeGeometry> {
    #[derive(Clone, Copy)]
    enum Tok {
        Cmd(char),
        Num(f32),
    }
    let bytes = path.as_bytes();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_alphabetic() {
            toks.push(Tok::Cmd(c));
            i += 1;
        } else if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' {
            let start = i;
            if c == '-' || c == '+' {
                i += 1;
            }
            let mut dot = false;
            while i < bytes.len() {
                let d = bytes[i] as char;
                if d.is_ascii_digit() {
                    i += 1;
                } else if d == '.' && !dot {
                    dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                let mut j = i + 1;
                if j < bytes.len() && (bytes[j] == b'-' || bytes[j] == b'+') {
                    j += 1;
                }
                if j < bytes.len() && bytes[j].is_ascii_digit() {
                    i = j;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            toks.push(Tok::Num(path[start..i].parse().ok()?));
        } else {
            i += 1;
        }
    }

    let norm = |p: [f32; 2]| [p[0] / 24.0, p[1] / 24.0];
    let mut cubics: Vec<Cubic> = Vec::new();
    let mut cur = [0.0f32; 2];
    let mut start = [0.0f32; 2];
    let mut prev_quad: Option<[f32; 2]> = None;
    let mut cmd = 'M';
    let mut idx = 0;
    let num = |idx: &mut usize| -> Option<f32> {
        match toks.get(*idx) {
            Some(Tok::Num(v)) => {
                *idx += 1;
                Some(*v)
            }
            _ => None,
        }
    };
    while idx < toks.len() {
        if let Tok::Cmd(c) = toks[idx] {
            cmd = c;
            idx += 1;
            if c == 'Z' || c == 'z' {
                if cur != start {
                    cubics.push(Cubic::straight_line(
                        norm(cur)[0],
                        norm(cur)[1],
                        norm(start)[0],
                        norm(start)[1],
                    ));
                    cur = start;
                }
                prev_quad = None;
                continue;
            }
        }
        match cmd {
            'M' => {
                let p = [num(&mut idx)?, num(&mut idx)?];
                cur = p;
                start = p;
                prev_quad = None;
                cmd = 'L';
            }
            'L' => {
                let end = [num(&mut idx)?, num(&mut idx)?];
                cubics.push(Cubic::straight_line(
                    norm(cur)[0],
                    norm(cur)[1],
                    norm(end)[0],
                    norm(end)[1],
                ));
                cur = end;
                prev_quad = None;
            }
            'Q' | 'T' => {
                let (ctrl, end) = if cmd == 'Q' {
                    let q = [num(&mut idx)?, num(&mut idx)?];
                    let e = [num(&mut idx)?, num(&mut idx)?];
                    (q, e)
                } else {
                    let e = [num(&mut idx)?, num(&mut idx)?];
                    let q = match prev_quad {
                        Some(prev) => [2.0 * cur[0] - prev[0], 2.0 * cur[1] - prev[1]],
                        None => cur,
                    };
                    (q, e)
                };
                let a = norm(cur);
                let b = norm(end);
                let q = norm(ctrl);
                cubics.push(Cubic::from_points(
                    a,
                    [
                        a[0] + (q[0] - a[0]) * (2.0 / 3.0),
                        a[1] + (q[1] - a[1]) * (2.0 / 3.0),
                    ],
                    [
                        b[0] + (q[0] - b[0]) * (2.0 / 3.0),
                        b[1] + (q[1] - b[1]) * (2.0 / 3.0),
                    ],
                    b,
                ));
                prev_quad = Some(ctrl);
                cur = end;
            }
            _ => return None,
        }
    }
    if cubics.len() < 3 {
        return None;
    }
    if cur != start {
        cubics.push(Cubic::straight_line(
            norm(cur)[0],
            norm(cur)[1],
            norm(start)[0],
            norm(start)[1],
        ));
    }
    let mut sum = [0.0f32; 2];
    for cubic in &cubics {
        let a = cubic.anchor0();
        sum[0] += a[0];
        sum[1] += a[1];
    }
    let count = cubics.len() as f32;
    Some(ShapeGeometry::new(cubics, [sum[0] / count, sum[1] / count]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(code: u16, is_day: bool) -> WeatherInfo {
        WeatherInfo::parse_cache(
            format!(r#"{{"report":{{"code":{code},"tempC":10,"isDay":{is_day}}}}}"#).as_bytes(),
        )
        .expect("synthetic weather report")
    }

    #[test]
    fn weather_symbols_match_lucid_kind_bands() {
        assert_eq!(weather_symbol(&info(0, true)), "clear_day");
        assert_eq!(weather_symbol(&info(0, false)), "clear_night");
        assert_eq!(weather_symbol(&info(2, true)), "partly_cloudy_day");
        assert_eq!(weather_symbol(&info(3, false)), "partly_cloudy_night");
        assert_eq!(weather_symbol(&info(45, true)), "foggy");
        assert_eq!(weather_symbol(&info(53, true)), "rainy");
        assert_eq!(weather_symbol(&info(71, true)), "weather_snowy");
        assert_eq!(weather_symbol(&info(95, true)), "thunderstorm");
        assert_eq!(weather_symbol(&info(100, true)), "cloud");
    }

    #[test]
    fn every_symbol_parses_with_expected_tone_split() {
        let expected: &[(&str, usize, usize)] = &[
            ("clear_day", 9, 0),
            ("clear_night", 1, 0),
            ("partly_cloudy_day", 7, 1),
            ("partly_cloudy_night", 2, 1),
            ("cloud", 1, 1),
            ("rainy", 4, 1),
            ("weather_snowy", 6, 1),
            ("thunderstorm", 3, 1),
            ("foggy", 5, 5),
        ];
        for (symbol, total, muted) in expected {
            let parts = cached_parts(symbol).unwrap_or_else(|| panic!("{symbol} missing"));
            assert_eq!(parts.len(), *total, "{symbol} part count");
            assert_eq!(
                parts.iter().filter(|(m, _)| *m).count(),
                *muted,
                "{symbol} cloud-toned count"
            );
            for (_, outline) in parts {
                let bounds = outline.bounds();
                assert!(
                    bounds[0] >= -1e-4
                        && bounds[1] >= -1e-4
                        && bounds[2] <= 1.0 + 1e-4
                        && bounds[3] <= 1.0 + 1e-4,
                    "{symbol} outline escapes the unit box: {bounds:?}"
                );
                assert!(outline.flatten(0.01).len() >= 3, "{symbol} degenerate");
            }
        }
    }

    #[test]
    fn every_weather_symbol_is_antialiased_premultiplied_and_cached() {
        let tint = [0.8, 0.7, 0.2, 1.0];
        let cloud = [0.6, 0.6, 0.6, 1.0];
        for entry in WEATHER_PARTS {
            let icon = raster_weather_icon(entry.symbol, tint, cloud).unwrap();
            let again = raster_weather_icon(entry.symbol, tint, cloud).unwrap();
            assert!(
                Arc::ptr_eq(&icon, &again),
                "{} was not cached",
                entry.symbol
            );
            assert!(
                icon.pixels.chunks_exact(4).any(|p| p[3] > 0 && p[3] < 255),
                "{} lacks antialiasing",
                entry.symbol
            );
            assert!(
                icon.pixels
                    .chunks_exact(4)
                    .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]),
                "{} has unassociated color",
                entry.symbol
            );
        }
    }

    #[test]
    fn parsed_parts_tessellate_to_their_lucid_positions() {
        use crate::shapes::{tessellate, ShapeStyle};
        let area = |outline: &ShapeGeometry| -> f32 {
            tessellate(outline, ShapeStyle { tolerance: 0.001 })
                .triangles()
                .iter()
                .map(|t| {
                    ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1])
                        - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]))
                        .abs()
                        * 0.5
                })
                .sum()
        };
        let centroid = |outline: &ShapeGeometry| -> [f32; 2] {
            let poly = outline.flatten(0.01);
            let mut sum = [0.0f32; 2];
            for p in &poly {
                sum[0] += p[0];
                sum[1] += p[1];
            }
            [sum[0] / poly.len() as f32, sum[1] / poly.len() as f32]
        };
        // clear_day sun disc: centred, macroscopic area.
        let clear = cached_parts("clear_day").unwrap();
        let sun = &clear[clear.len() - 1].1;
        let c = centroid(sun);
        assert!(
            (c[0] - 0.5).abs() < 0.08 && (c[1] - 0.5).abs() < 0.08,
            "sun centroid {c:?}"
        );
        assert!(area(sun) > 0.1, "sun area {}", area(sun));
        // partly_cloudy_day cloud part (last): low-left of the grid.
        let partly = cached_parts("partly_cloudy_day").unwrap();
        let (muted, cloud) = partly.last().unwrap();
        assert!(*muted);
        let c = centroid(cloud);
        assert!(c[1] > 0.55 && c[0] < 0.5, "cloud centroid {c:?}");
        assert!(area(cloud) > 0.02, "cloud area {}", area(cloud));
        // Every part tessellates to positive area (no inverted/empty path).
        for entry in WEATHER_PARTS {
            for (muted_part, outline) in cached_parts(entry.symbol).unwrap() {
                let _ = muted_part;
                assert!(area(outline) > 0.0005, "{} part has no area", entry.symbol);
            }
        }
    }

    #[test]
    fn partly_cloudy_paints_accent_parts_and_one_cloud_part() {
        let tint = [1.0, 0.0, 0.0, 1.0];
        let cloud = [0.0, 0.0, 1.0, 1.0];
        let mut scene = Scene::new([0.0; 4]);
        assert!(paint_weather_icon(
            &mut scene,
            &info(2, true),
            100.0,
            50.0,
            20.0,
            tint,
            cloud
        ));
        assert!(scene.shapes.is_empty());
        assert_eq!(scene.images.len(), 1);
        let image = &scene.images[0];
        assert_eq!((image.w, image.h), (22.0, 22.0));
        assert_eq!((image.x, image.y), (89.0, 39.0));
        assert!(image
            .asset
            .pixels
            .chunks_exact(4)
            .any(|p| p[0] > 0 && p[2] == 0));
        assert!(image
            .asset
            .pixels
            .chunks_exact(4)
            .any(|p| p[2] > 0 && p[0] == 0));
    }
}
