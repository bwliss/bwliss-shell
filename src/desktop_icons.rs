// SPDX-License-Identifier: LicenseRef-Unknown
//! Desktop icon model: what sits on the desktop, where the grid puts
//! it, and how light the wallpaper under a name is.
//!
//! A port of the parts of Lucid's `DesktopIcons.qml` /
//! `luciddesktop/desktop-icons.py` that Bwliss needs: Home and Trash
//! specials first, then the user's Desktop folder (folders first),
//! a column-major auto-arrange grid that steps around widget
//! rectangles, and a coarse L* grid over the cover-cropped wallpaper
//! so every label picks ink that reads on the patch beneath it
//! (Lucid's `lumaAt` / `onLight` recipe).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// One icon on the desktop.
#[derive(Clone, Debug, PartialEq)]
pub struct DesktopIconItem {
    /// Stable identity: `"::home"`, `"::trash"`, or the Desktop
    /// folder entry name.
    pub key: String,
    pub label: String,
    pub kind: IconKind,
    /// Real path for files/folders; the Trash `files/` directory for
    /// the trash special; home for the home special.
    pub path: PathBuf,
    pub folder: bool,
    /// Material Symbols glyph name (filled face).
    pub glyph: &'static str,
    /// Payload count for the trash special (0 for other kinds).
    pub trash_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Home,
    Trash,
    File,
}

/// The user's Desktop directory from `user-dirs.dirs`
/// (`XDG_DESKTOP_DIR`), falling back to `~/Desktop`.
pub fn desktop_dir(home: &Path) -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    if let Ok(text) = fs::read_to_string(config.join("user-dirs.dirs")) {
        for line in text.lines() {
            let Some(value) = line.trim().strip_prefix("XDG_DESKTOP_DIR=") else {
                continue;
            };
            let value = value.trim().trim_matches('"');
            if value.is_empty() {
                continue;
            }
            let expanded = value.replace("$HOME", &home.to_string_lossy());
            let path = PathBuf::from(expanded);
            if path.is_absolute() {
                return path;
            }
        }
    }
    home.join("Desktop")
}

pub fn glyph_for(path: &Path, folder: bool) -> &'static str {
    if folder {
        return "folder";
    }
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "tiff" | "tif" | "heic"
        | "avif" | "ico" => "image",
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" => "movie",
        "wav" | "flac" | "mp3" | "ogg" | "m4a" | "aac" | "opus" => "music_note",
        "pdf" => "picture_as_pdf",
        "zip" | "gz" | "xz" | "bz2" | "zst" | "tar" | "7z" | "rar" => "folder_zip",
        "desktop" => "apps",
        _ => "description",
    }
}

fn read_launcher(path: &Path) -> Option<String> {
    let data = glint::thumbnails::read_bounded_file(path, 128 * 1024)?;
    String::from_utf8(data).ok()
}

pub fn theme_icon(item: &DesktopIconItem) -> String {
    match item.kind {
        IconKind::Home => "user-home",
        IconKind::Trash if item.trash_count > 0 => "user-trash-full",
        IconKind::Trash => "user-trash",
        IconKind::File if item.folder => "folder",
        IconKind::File => match item.glyph {
            "apps" => {
                if let Some(icon) = read_launcher(&item.path).and_then(|text| {
                    text.lines()
                        .find_map(|line| line.trim().strip_prefix("Icon="))
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned)
                }) {
                    return icon;
                }
                "application-x-executable"
            }
            "image" => "image-x-generic",
            "movie" => "video-x-generic",
            "music_note" => "audio-x-generic",
            "picture_as_pdf" => "application-pdf",
            "folder_zip" => "package-x-generic",
            _ => "text-x-generic",
        },
    }
    .to_owned()
}

/// `Name=` of a `.desktop` launcher, when it is not hidden.
fn desktop_launcher_name(path: &Path) -> Option<String> {
    let text = read_launcher(path)?;
    let mut name: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if line == "Hidden=true" {
            return None;
        }
        if name.is_none() {
            if let Some(value) = line.strip_prefix("Name=") {
                let value = value.trim();
                if !value.is_empty() {
                    name = Some(value.to_owned());
                }
            }
        }
    }
    name
}

/// Number of payloads in the home Trash `files/` directory.
pub fn trash_count(data_dir: &Path) -> usize {
    fs::read_dir(data_dir.join("Trash/files"))
        .map(|entries| entries.count())
        .unwrap_or(0)
}

/// Scans what the desktop shows: Home, Trash, then the Desktop
/// folder's visible entries (folders first, then by name). Missing
/// folders simply contribute nothing beyond the specials.
pub fn scan_icons(home: &Path, data_dir: &Path) -> Vec<DesktopIconItem> {
    let mut items = vec![
        DesktopIconItem {
            key: "::home".into(),
            label: "Home".into(),
            kind: IconKind::Home,
            path: home.to_path_buf(),
            folder: true,
            glyph: "home",
            trash_count: 0,
        },
        DesktopIconItem {
            key: "::trash".into(),
            label: "Trash".into(),
            kind: IconKind::Trash,
            path: data_dir.join("Trash/files"),
            folder: true,
            glyph: "delete",
            trash_count: trash_count(data_dir),
        },
    ];
    let dir = desktop_dir(home);
    let mut files: Vec<DesktopIconItem> = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let folder = fs::metadata(&path).is_ok_and(|meta| meta.is_dir());
            let is_launcher = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("desktop"));
            let label = if is_launcher {
                match desktop_launcher_name(&path) {
                    Some(name) => name,
                    None => continue,
                }
            } else {
                name.clone()
            };
            files.push(DesktopIconItem {
                key: name,
                label,
                kind: IconKind::File,
                glyph: glyph_for(&path, folder),
                path,
                folder,
                trash_count: 0,
            });
        }
    }
    files.sort_by(|a, b| {
        b.folder
            .cmp(&a.folder)
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
            .then_with(|| a.label.cmp(&b.label))
    });
    items.extend(files);
    items
}

/// One desktop tile for a path that is not on the Desktop yet (used by
/// cross-app drop previews).
pub fn preview_item(path: &Path) -> Option<DesktopIconItem> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let folder = fs::metadata(path).is_ok_and(|meta| meta.is_dir());
    Some(DesktopIconItem {
        key: name.clone(),
        label: name,
        kind: IconKind::File,
        glyph: glyph_for(path, folder),
        path: path.to_path_buf(),
        folder,
        trash_count: 0,
    })
}

// ---------------------------------------------------------------------
// Grid layout (Lucid `DesktopIcons` tiles, auto-arrange)
// ---------------------------------------------------------------------

/// Tile metrics at one UI scale, all in screen/logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileMetrics {
    pub icon_px: f32,
    pub well_pad: f32,
    pub well_size: f32,
    pub well_top: f32,
    pub label_top: f32,
    pub name_line_h: f32,
    pub tile_w: f32,
    pub tile_h: f32,
    pub pad: f32,
}

pub fn tile_metrics(scale: f32) -> TileMetrics {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let dp = |px: f32| (px * scale).round();
    let icon_px = dp(48.0);
    let well_pad = dp(4.0).max(icon_px * 0.1);
    let well_size = icon_px + 2.0 * well_pad;
    let well_top = dp(2.0);
    let label_top = well_top + well_size + dp(3.0);
    let name_line_h = dp(16.0);
    let tile_w = dp(104.0);
    let tile_h = label_top + 2.0 * name_line_h + dp(2.0);
    TileMetrics {
        icon_px,
        well_pad,
        well_size,
        well_top,
        label_top,
        name_line_h,
        tile_w,
        tile_h,
        pad: dp(10.0),
    }
}

/// One placed tile.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedIcon {
    pub key: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PlacedIcon {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

fn rects_intersect(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    a.0 < b.0 + b.2 && a.0 + a.2 > b.0 && a.1 < b.1 + b.3 && a.1 + a.3 > b.1
}

/// Grid geometry shared by the auto-arrange and the positioned layout.
struct Grid {
    m: TileMetrics,
    area_y: f32,
    cols: usize,
    rows: usize,
}

impl Grid {
    fn new(
        screen_w: f32,
        screen_h: f32,
        scale: f32,
        top_reserve: f32,
        bottom_reserve: f32,
    ) -> Self {
        let m = tile_metrics(scale);
        let area_y = top_reserve.max(0.0) + m.pad;
        let usable_h =
            (screen_h - top_reserve.max(0.0) - bottom_reserve.max(0.0) - 2.0 * m.pad).max(m.tile_h);
        let cols = (((screen_w - 2.0 * m.pad) / m.tile_w).floor() as i64).max(1) as usize;
        let rows = ((usable_h / m.tile_h).floor() as i64).max(1) as usize;
        Self {
            m,
            area_y,
            cols,
            rows,
        }
    }

    fn origin(&self, col: usize, row: usize) -> (f32, f32) {
        (
            (self.m.pad + col as f32 * self.m.tile_w).round(),
            (self.area_y + row as f32 * self.m.tile_h).round(),
        )
    }

    fn blocked(&self, col: usize, row: usize, blocked: &[(f32, f32, f32, f32)]) -> bool {
        let (x, y) = self.origin(col, row);
        let tile = (x + 4.0, y + 4.0, self.m.tile_w - 8.0, self.m.tile_h - 8.0);
        blocked.iter().any(|rect| rects_intersect(tile, *rect))
    }
}

/// Column-major auto-arrange from the top-left (below `top_reserve`,
/// above `bottom_reserve`), skipping cells covered by `blocked`
/// `(x, y, w, h)` rects — Lucid steps icons aside from widgets; with
/// auto-arrange the grid simply flows around them. Items past the
/// last free cell are not placed.
pub fn layout_icons(
    keys: &[String],
    screen_w: f32,
    screen_h: f32,
    scale: f32,
    top_reserve: f32,
    bottom_reserve: f32,
    blocked: &[(f32, f32, f32, f32)],
) -> Vec<PlacedIcon> {
    let grid = Grid::new(screen_w, screen_h, scale, top_reserve, bottom_reserve);
    let mut placed = Vec::new();
    let mut cell = 0usize;
    'items: for key in keys {
        loop {
            if cell >= grid.cols * grid.rows {
                break 'items;
            }
            let col = cell / grid.rows;
            let row = cell % grid.rows;
            cell += 1;
            if grid.blocked(col, row, blocked) {
                continue;
            }
            let (x, y) = grid.origin(col, row);
            placed.push(PlacedIcon {
                key: key.clone(),
                x,
                y,
                w: grid.m.tile_w,
                h: grid.m.tile_h,
            });
            break;
        }
    }
    placed
}

/// Dragged positions, stored as fractions of the screen so they ride
/// out resolution changes: `key -> (fx, fy)` of the tile's top-left.
pub type IconPositions = std::collections::HashMap<String, (f32, f32)>;

/// The nearest grid cell to a screen point (tile top-left target).
pub fn nearest_cell(
    x: f32,
    y: f32,
    screen_w: f32,
    screen_h: f32,
    scale: f32,
    top_reserve: f32,
    bottom_reserve: f32,
) -> (usize, usize) {
    let grid = Grid::new(screen_w, screen_h, scale, top_reserve, bottom_reserve);
    let col =
        (((x - grid.m.pad) / grid.m.tile_w).round() as i64).clamp(0, grid.cols as i64 - 1) as usize;
    let row = (((y - grid.area_y) / grid.m.tile_h).round() as i64).clamp(0, grid.rows as i64 - 1)
        as usize;
    (col, row)
}

/// Layout honouring dragged positions: icons with a saved position go
/// to the nearest free cell to it (blocked/occupied cells step aside
/// to the closest free one), and everything else auto-arranges into
/// the remaining cells column-major. Output order follows `keys`.
pub fn layout_icons_positioned(
    keys: &[String],
    screen_w: f32,
    screen_h: f32,
    scale: f32,
    top_reserve: f32,
    bottom_reserve: f32,
    blocked: &[(f32, f32, f32, f32)],
    positions: &IconPositions,
) -> Vec<PlacedIcon> {
    let grid = Grid::new(screen_w, screen_h, scale, top_reserve, bottom_reserve);
    let total = grid.cols * grid.rows;
    // Cells in column-major order; `taken` marks assigned/blocked ones.
    let mut taken = vec![false; total];
    for cell in 0..total {
        let (col, row) = (cell / grid.rows, cell % grid.rows);
        if grid.blocked(col, row, blocked) {
            taken[cell] = true;
        }
    }
    let mut by_key: HashMap<String, (usize, usize)> = HashMap::new();
    let place = |key: &str,
                 want: Option<(usize, usize)>,
                 taken: &mut Vec<bool>,
                 by_key: &mut HashMap<String, (usize, usize)>| {
        let cell_of = |col: usize, row: usize| col * grid.rows + row;
        let chosen = match want {
            // Closest free cell to the dropped one (ring search by
            // Chebyshev distance, column-major within a ring).
            Some((wc, wr)) => {
                let max_ring = grid.cols.max(grid.rows) as i64;
                let mut found = None;
                'rings: for ring in 0..=max_ring {
                    for col in 0..grid.cols as i64 {
                        for row in 0..grid.rows as i64 {
                            let d = (col - wc as i64).abs().max((row - wr as i64).abs());
                            if d != ring {
                                continue;
                            }
                            let idx = cell_of(col as usize, row as usize);
                            if !taken[idx] {
                                found = Some((col as usize, row as usize));
                                break 'rings;
                            }
                        }
                    }
                }
                found
            }
            None => (0..total)
                .find(|&idx| !taken[idx])
                .map(|idx| (idx / grid.rows, idx % grid.rows)),
        };
        if let Some((col, row)) = chosen {
            taken[cell_of(col, row)] = true;
            by_key.insert(key.to_owned(), (col, row));
        }
    };
    // Custom positions first so a dragged icon keeps its cell even
    // when an auto-arranged neighbour was scanned earlier.
    for key in keys {
        if let Some(&(fx, fy)) = positions.get(key) {
            if fx.is_finite() && fy.is_finite() {
                let want = nearest_cell(
                    fx * screen_w,
                    fy * screen_h,
                    screen_w,
                    screen_h,
                    scale,
                    top_reserve,
                    bottom_reserve,
                );
                place(key, Some(want), &mut taken, &mut by_key);
            }
        }
    }
    for key in keys {
        if !by_key.contains_key(key) {
            place(key, None, &mut taken, &mut by_key);
        }
    }
    keys.iter()
        .filter_map(|key| {
            by_key.get(key).map(|&(col, row)| {
                let (x, y) = grid.origin(col, row);
                PlacedIcon {
                    key: key.clone(),
                    x,
                    y,
                    w: grid.m.tile_w,
                    h: grid.m.tile_h,
                }
            })
        })
        .collect()
}

/// Loads dragged positions (`{key: [fx, fy]}` JSON). Missing or
/// malformed files yield an empty map — auto-arrange takes over.
pub fn load_positions(path: &Path) -> IconPositions {
    let Ok(text) = fs::read_to_string(path) else {
        return HashMap::new();
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(&text)
    else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for (key, value) in map {
        if let Some(pair) = value.as_array() {
            if pair.len() == 2 {
                if let (Some(fx), Some(fy)) = (pair[0].as_f64(), pair[1].as_f64()) {
                    if fx.is_finite() && fy.is_finite() {
                        out.insert(key, (fx as f32, fy as f32));
                    }
                }
            }
        }
    }
    out
}

/// Persists dragged positions atomically (tmp file + rename).
pub fn save_positions(path: &Path, positions: &IconPositions) -> std::io::Result<()> {
    let mut map = serde_json::Map::new();
    for (key, &(fx, fy)) in positions {
        if fx.is_finite() && fy.is_finite() {
            map.insert(key.clone(), serde_json::json!([fx, fy]));
        }
    }
    let text = serde_json::Value::Object(map).to_string();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

// ---------------------------------------------------------------------
// Wallpaper lightness (Lucid `luma` / `lumaAt`)
// ---------------------------------------------------------------------

/// Coarse L* (0–100) grid over the cover-cropped wallpaper.
#[derive(Clone, Debug, PartialEq)]
pub struct LumaGrid {
    pub cols: usize,
    pub rows: usize,
    pub l: Vec<u8>,
}

pub const LUMA_COLS: usize = 96;
pub const LUMA_ROWS: usize = 54;

fn srgb_lin(v: u8) -> f32 {
    let v = v as f32 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn lstar(r: u8, g: u8, b: u8) -> u8 {
    let y = 0.2126 * srgb_lin(r) + 0.7152 * srgb_lin(g) + 0.0722 * srgb_lin(b);
    let l = if y <= 0.008856 {
        y * 903.3
    } else {
        116.0 * y.powf(1.0 / 3.0) - 16.0
    };
    l.clamp(0.0, 100.0).round() as u8
}

/// Builds the L* grid from RGB8 pixels of `iw`×`ih`, sampled the way
/// the lockscreen/desktop wallpaper cover-crops to `screen_w`×
/// `screen_h`: four sub-points per cell, centred crop.
pub fn luma_grid_from_rgb(
    pixels: &[u8],
    iw: usize,
    ih: usize,
    screen_w: f32,
    screen_h: f32,
) -> Option<LumaGrid> {
    if iw == 0 || ih == 0 || pixels.len() < iw * ih * 3 {
        return None;
    }
    let (sw, sh) = (screen_w.max(1.0), screen_h.max(1.0));
    let disp_scale = (sw / iw as f32).max(sh / ih as f32);
    let disp_w = iw as f32 * disp_scale;
    let disp_h = ih as f32 * disp_scale;
    let ox = (disp_w - sw) / 2.0;
    let oy = (disp_h - sh) / 2.0;
    let sample = |fx: f32, fy: f32| -> (u8, u8, u8) {
        let sx = ((ox + fx * sw) / disp_scale).floor() as i64;
        let sy = ((oy + fy * sh) / disp_scale).floor() as i64;
        let x = sx.clamp(0, iw as i64 - 1) as usize;
        let y = sy.clamp(0, ih as i64 - 1) as usize;
        let i = (y * iw + x) * 3;
        (pixels[i], pixels[i + 1], pixels[i + 2])
    };
    let mut l = Vec::with_capacity(LUMA_COLS * LUMA_ROWS);
    for row in 0..LUMA_ROWS {
        for col in 0..LUMA_COLS {
            let mut acc = 0f32;
            for sy in [0.25f32, 0.75] {
                for sx in [0.25f32, 0.75] {
                    let (r, g, b) = sample(
                        (col as f32 + sx) / LUMA_COLS as f32,
                        (row as f32 + sy) / LUMA_ROWS as f32,
                    );
                    acc += lstar(r, g, b) as f32;
                }
            }
            l.push((acc / 4.0).round().clamp(0.0, 100.0) as u8);
        }
    }
    Some(LumaGrid {
        cols: LUMA_COLS,
        rows: LUMA_ROWS,
        l,
    })
}

/// Decodes a wallpaper image (downscaled) and measures its L* grid.
/// Returns `None` for undecodable files (live-video frames included;
/// callers fall back to the dark-under assumption).
pub fn measure_luma_file(path: &Path, screen_w: f32, screen_h: f32) -> Option<LumaGrid> {
    let bytes = glint::thumbnails::read_bounded_file(path, glint::icons::MAX_BACKDROP_INPUT_BYTES)?;
    let asset = glint::icons::decode_backdrop_asset(&bytes, 512).ok()?;
    let rgb: Vec<u8> = asset
        .pixels
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    luma_grid_from_rgb(
        &rgb,
        asset.width as usize,
        asset.height as usize,
        screen_w,
        screen_h,
    )
}

/// Average L* under a screen rect, or -1 while unknown (no grid).
pub fn luma_at(grid: Option<&LumaGrid>, x: f32, y: f32, w: f32, h: f32, sw: f32, sh: f32) -> f32 {
    let Some(grid) = grid else { return -1.0 };
    if grid.cols == 0 || grid.rows == 0 || grid.l.len() != grid.cols * grid.rows {
        return -1.0;
    }
    let (sw, sh) = (sw.max(1.0), sh.max(1.0));
    let c0 = (((x.max(0.0)) / sw) * grid.cols as f32).floor() as i64;
    let c1 = ((((x + w).max(0.0)) / sw) * grid.cols as f32).floor() as i64;
    let r0 = (((y.max(0.0)) / sh) * grid.rows as f32).floor() as i64;
    let r1 = ((((y + h).max(0.0)) / sh) * grid.rows as f32).floor() as i64;
    let c0 = c0.clamp(0, grid.cols as i64 - 1);
    let c1 = c1.clamp(c0, grid.cols as i64 - 1);
    let r0 = r0.clamp(0, grid.rows as i64 - 1);
    let r1 = r1.clamp(r0, grid.rows as i64 - 1);
    let mut sum = 0u32;
    let mut n = 0u32;
    for r in r0..=r1 {
        for c in c0..=c1 {
            sum += grid.l[r as usize * grid.cols + c as usize] as u32;
            n += 1;
        }
    }
    if n == 0 {
        -1.0
    } else {
        sum as f32 / n as f32
    }
}

/// Ink + halo for a desktop label over wallpaper of lightness `luma`,
/// Lucid's recipe: over light ground (L* > 66) the name goes dark
/// with a white halo; anywhere else it goes white with a black one.
/// The halo is drawn by the renderer as a blurred glow behind the
/// text (Lucid's `MultiEffect` shadow).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelStyle {
    pub ink: [f32; 4],
    pub glow: [f32; 4],
    pub glow_intensity: f32,
    pub on_light: bool,
}

pub fn label_style(luma: f32) -> LabelStyle {
    if luma > 66.0 {
        LabelStyle {
            ink: [0.06, 0.06, 0.08, 1.0],
            glow: [1.0, 1.0, 1.0, 1.0],
            glow_intensity: 0.8,
            on_light: true,
        }
    } else {
        LabelStyle {
            ink: [1.0, 1.0, 1.0, 1.0],
            glow: [0.0, 0.0, 0.0, 1.0],
            glow_intensity: 0.9,
            on_light: false,
        }
    }
}

/// Cache key for a measured grid: same wallpaper at a new screen size
/// re-measures.
pub fn luma_cache_key(path: &Path, screen_w: f32, screen_h: f32) -> String {
    format!(
        "{}:{}x{}",
        path.to_string_lossy(),
        screen_w.round(),
        screen_h.round()
    )
}

/// Tiny stamp of everything a rescan depends on, for cheap change
/// detection by the shell tick (desktop dir + trash listings).
pub fn scan_stamp(home: &Path, data_dir: &Path) -> u64 {
    fn stamp_of(map: &mut HashMap<PathBuf, (u64, u64)>, path: &Path) {
        if let Ok(meta) = fs::metadata(path) {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0);
                map.insert(
                    path.to_path_buf(),
                    (meta.mtime_nsec().max(0) as u64 ^ modified, meta.len()),
                );
                return;
            }
            #[allow(unreachable_code)]
            map.insert(path.to_path_buf(), (0, meta.len()));
        }
    }
    let mut map: HashMap<PathBuf, (u64, u64)> = HashMap::new();
    stamp_of(&mut map, &desktop_dir(home));
    if let Ok(entries) = fs::read_dir(desktop_dir(home)) {
        for entry in entries.flatten() {
            if !entry.file_name().to_string_lossy().starts_with('.') {
                stamp_of(&mut map, &entry.path());
            }
        }
    }
    if let Ok(entries) = fs::read_dir(data_dir.join("Trash/files")) {
        for entry in entries.flatten() {
            stamp_of(&mut map, &entry.path());
        }
    }
    let mut keys: Vec<&PathBuf> = map.keys().collect();
    keys.sort();
    let mut acc: u64 = 0xcbf29ce484222325;
    for key in keys {
        let (a, b) = map[key];
        for byte in key.to_string_lossy().as_bytes() {
            acc ^= *byte as u64;
            acc = acc.wrapping_mul(0x100000001b3);
        }
        acc ^= a;
        acc = acc.wrapping_mul(0x100000001b3);
        acc ^= b.rotate_left(23);
        acc = acc.wrapping_mul(0x100000001b3);
    }

    acc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "bwliss-desktop-icons-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Desktop")).unwrap();
        root
    }

    #[test]
    fn scan_lists_specials_then_folders_first_and_skips_hidden() {
        let home = temp_home("scan");
        let data = home.join(".local/share");
        fs::create_dir_all(data.join("Trash/files")).unwrap();
        fs::write(data.join("Trash/files/item"), b"x").unwrap();
        fs::write(home.join("Desktop/zeta.txt"), b"z").unwrap();
        fs::create_dir(home.join("Desktop/alpha")).unwrap();
        fs::write(home.join("Desktop/.secret"), b"s").unwrap();
        fs::write(
            home.join("Desktop/editor.desktop"),
            b"[Desktop Entry]\nName=My Editor\nExec=ed\n",
        )
        .unwrap();
        let items = scan_icons(&home, &data);
        assert_eq!(items[0].kind, IconKind::Home);
        assert_eq!(items[1].kind, IconKind::Trash);
        assert_eq!(items[1].trash_count, 1);
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Home", "Trash", "alpha", "My Editor", "zeta.txt"]);
        assert!(items[2].folder);
        assert_eq!(items[2].glyph, "folder");
        assert_eq!(items[3].glyph, "apps");
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn layout_is_column_major_and_skips_blocked_cells() {
        let keys: Vec<String> = (0..5).map(|i| format!("k{i}")).collect();
        // 400x400 at scale 1: tile ~74x~95, several cols/rows.
        let placed = layout_icons(&keys, 400.0, 400.0, 1.0, 0.0, 0.0, &[]);
        assert_eq!(placed.len(), 5);
        let m = tile_metrics(1.0);
        assert_eq!(placed[0].x, m.pad);
        assert!(placed[1].y > placed[0].y, "second icon below the first");
        assert_eq!(placed[1].x, placed[0].x);
        // Block the first cell: everything shifts down one.
        let first = (placed[0].x, placed[0].y, placed[0].w, placed[0].h);
        let shifted = layout_icons(&keys, 400.0, 400.0, 1.0, 0.0, 0.0, &[first]);
        assert_eq!(shifted.len(), 5);
        assert_eq!(shifted[0].y, placed[1].y);
    }

    #[test]
    fn positioned_layout_keeps_dragged_cell_and_fills_the_rest() {
        let keys: Vec<String> = (0..3).map(|i| format!("k{i}")).collect();
        let m = tile_metrics(1.0);
        // Drag k0 to the bottom-right cell; k1/k2 auto-arrange from top.
        let mut pos = IconPositions::new();
        pos.insert("k0".into(), (0.9, 0.9));
        let placed = layout_icons_positioned(&keys, 400.0, 400.0, 1.0, 0.0, 0.0, &[], &pos);
        assert_eq!(placed.len(), 3);
        assert_eq!(placed[1].x, m.pad);
        assert_eq!(placed[1].y, m.pad);
        assert!(
            placed[0].x > placed[1].x && placed[0].y > placed[1].y + m.tile_h,
            "dragged icon stays at its cell: {:?}",
            placed[0]
        );
        // Two icons dropped on the same cell never overlap.
        pos.insert("k1".into(), (0.9, 0.9));
        let placed = layout_icons_positioned(&keys, 400.0, 400.0, 1.0, 0.0, 0.0, &[], &pos);
        assert_ne!((placed[0].x, placed[0].y), (placed[1].x, placed[1].y));
        // Positions round-trip through the JSON file.
        let home = temp_home("positions");
        let file = home.join("desktop-icons.json");
        save_positions(&file, &pos).unwrap();
        let back = load_positions(&file);
        assert_eq!(back.get("k1"), Some(&(0.9, 0.9)));
        assert!(load_positions(&home.join("missing.json")).is_empty());
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn luma_grid_and_label_style_follow_the_wallpaper() {
        // Solid white 4x4 -> L* 100 everywhere; solid black -> 0.
        let white = vec![255u8; 4 * 4 * 3];
        let grid = luma_grid_from_rgb(&white, 4, 4, 800.0, 600.0).unwrap();
        assert_eq!(
            luma_at(Some(&grid), 0.0, 0.0, 800.0, 600.0, 800.0, 600.0),
            100.0
        );
        let black = vec![0u8; 4 * 4 * 3];
        let grid = luma_grid_from_rgb(&black, 4, 4, 800.0, 600.0).unwrap();
        assert_eq!(
            luma_at(Some(&grid), 0.0, 0.0, 800.0, 600.0, 800.0, 600.0),
            0.0
        );
        assert_eq!(luma_at(None, 0.0, 0.0, 10.0, 10.0, 800.0, 600.0), -1.0);
        // Half white (left) / half black (right) at 8x2.
        let mut px = Vec::new();
        for _ in 0..2 {
            for x in 0..8 {
                let v = if x < 4 { 255 } else { 0 };
                px.extend([v, v, v]);
            }
        }
        let grid = luma_grid_from_rgb(&px, 8, 2, 800.0, 600.0).unwrap();
        let left = luma_at(Some(&grid), 0.0, 0.0, 300.0, 600.0, 800.0, 600.0);
        let right = luma_at(Some(&grid), 500.0, 0.0, 300.0, 600.0, 800.0, 600.0);
        assert!(left > 90.0 && right < 10.0, "left={left} right={right}");
        assert!(label_style(left).on_light);
        assert!(!label_style(right).on_light);
        assert!(label_style(-1.0).on_light == false);
        assert_eq!(label_style(66.0).on_light, false, "threshold is exclusive");
        assert!(label_style(67.0).on_light);
    }

    #[test]
    fn scan_stamp_changes_with_desktop_and_trash() {
        let home = temp_home("stamp");
        let data = home.join(".local/share");
        fs::create_dir_all(data.join("Trash/files")).unwrap();
        let a = scan_stamp(&home, &data);
        fs::write(home.join("Desktop/new.txt"), b"n").unwrap();
        let b = scan_stamp(&home, &data);
        assert_ne!(a, b);
        fs::write(data.join("Trash/files/junk"), b"j").unwrap();
        let c = scan_stamp(&home, &data);
        assert_ne!(b, c);
        fs::remove_dir_all(&home).unwrap();
    }
}
