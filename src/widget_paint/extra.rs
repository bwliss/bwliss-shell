// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the widget kinds beyond the original seven: progress,
//! thermal, network, battery, toggles, lyrics, games, shortcuts, search,
//! weather, sun, notes, todo, palette, phone, timer, photo and fetch.
//! Layouts follow Lucid's QML faces; colours come from the resolved
//! `Style` plus the live theme roles, so Bwliss branding is preserved.

use super::*;
use crate::shapes::MaterialShape;

// ---------------------------------------------------------------------------
// Shared little helpers
// ---------------------------------------------------------------------------

pub fn shape_from_id(name: &str) -> MaterialShape {
    MaterialShape::from_id(name).unwrap_or(MaterialShape::Cookie9Sided)
}

/// Filled Material shape centred at (cx, cy), optionally rotated (degrees).
pub fn paint_shape(
    canvas: &mut Canvas,
    shape: MaterialShape,
    cx: f32,
    cy: f32,
    size: f32,
    rotation_deg: f32,
    fill: Rgba,
) {
    paint_shape_morph(canvas, shape, shape, 0.0, cx, cy, size, rotation_deg, fill);
}

#[allow(clippy::too_many_arguments)]
pub fn paint_shape_morph(
    canvas: &mut Canvas,
    from: MaterialShape,
    to: MaterialShape,
    progress: f32,
    cx: f32,
    cy: f32,
    size: f32,
    rotation_deg: f32,
    fill: Rgba,
) {
    if size <= 0.0 || fill[3] <= 0.0 {
        return;
    }
    let pts = shape_outline_points(
        from,
        to,
        progress.clamp(0.0, 1.0),
        cx - size * 0.5,
        cy - size * 0.5,
        size,
    );
    let pts = if rotation_deg.abs() < 0.01 {
        pts
    } else {
        let a = rotation_deg.to_radians();
        let (sin, cos) = (a.sin(), a.cos());
        pts.iter()
            .map(|&(x, y)| {
                let dx = x - cx;
                let dy = y - cy;
                (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
            })
            .collect()
    };
    canvas.polygon(pts, fill, None);
}

/// Greedy word wrap by estimated advance width; mirrors Lucid's
/// wrapping TextEdit/Text layout closely enough for card text.
pub fn wrap_text(text: &str, size: f32, weight: u16, max_width: f32) -> Vec<String> {
    if max_width <= 0.0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let trial = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if current.is_empty() || text_width(&trial, size, weight) <= max_width {
                current = trial;
            } else {
                lines.push(current);
                current = word.to_string();
            }
        }
        lines.push(current);
    }
    // Long single words still need clipping to the card.
    lines
        .iter()
        .map(|line| fit_text_clip(line, size, weight, max_width))
        .collect()
}

fn error_color(ctx: &PaintContext<'_>) -> Rgba {
    rgba(ctx.theme.error, 1.0)
}

fn track_color(style: &Style) -> Rgba {
    with_alpha(style.ink, 0.12)
}

/// Elapsed-style label for a unix timestamp: `3 Dec 2026`.
pub fn short_date_of(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return String::new();
    }
    let dt = DateTime::from_unix(unix_secs, 0);
    format!("{} {} {}", dt.day, dt.short_month_name(), dt.year)
}

// Widget-kind painting modules (one file per responsibility).
mod progress;
mod battery;
mod thermal;
mod network;
mod toggles;
mod lyrics;
mod games;
mod shortcuts;
mod search;
mod weather;
mod sun;
mod notes;
mod todo;
mod palette;
mod phone;
mod timer;
mod photo;
mod fetch;

pub use progress::*;
pub use battery::*;
pub use thermal::*;
pub use network::*;
pub use toggles::*;
pub use lyrics::*;
pub use games::*;
pub use shortcuts::*;
pub use search::*;
pub use weather::*;
pub use sun::*;
pub use notes::*;
pub use todo::*;
pub use palette::*;
pub use phone::*;
pub use timer::*;
pub use photo::*;
pub use fetch::*;
