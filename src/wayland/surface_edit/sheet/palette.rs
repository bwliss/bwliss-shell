// SPDX-License-Identifier: MPL-2.0

use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Format {
    Hex,
    Rgb,
    Hsl,
}

#[derive(Clone)]
pub(super) struct ColorEditor {
    pub(super) original: [u8; 3],
    pub(super) hsl: [f32; 3],
    pub(super) format: Format,
    pub(super) field: Option<(usize, glint::text_input::TextEdit)>,
    pub(super) error: bool,
    pub(super) outline: bool,
    pub(super) indicator: bool,
}

impl ColorEditor {
    pub(super) fn new(rgb: [u8; 3], outline: bool) -> Self {
        Self {
            original: rgb,
            hsl: rgb_to_hsl(rgb),
            format: Format::Hex,
            field: None,
            error: false,
            outline,
            indicator: false,
        }
    }

    pub(super) fn rgb(&self) -> [u8; 3] {
        hsl_to_rgb(self.hsl)
    }

    pub(super) fn values(&self) -> Vec<String> {
        match self.format {
            Format::Hex => vec![hex(self.rgb())],
            Format::Rgb => self.rgb().map(|v| v.to_string()).into(),
            Format::Hsl => [
                format!("{:.0}", self.hsl[0]),
                format!("{:.0}", self.hsl[1] * 100.0),
                format!("{:.0}", self.hsl[2] * 100.0),
            ]
            .into(),
        }
    }

    pub(super) fn commit_field(&mut self) -> bool {
        let Some((index, value)) = self.field.as_ref() else {
            return true;
        };
        let value = value.text().trim();
        let valid = match self.format {
            Format::Hex => {
                if let Some(rgb) = parse_hex(value) {
                    self.hsl = rgb_to_hsl(rgb);
                    true
                } else {
                    false
                }
            }
            Format::Rgb => {
                if let Ok(channel) = value.parse::<u8>() {
                    let mut rgb = self.rgb();
                    rgb[*index] = channel;
                    self.hsl = rgb_to_hsl(rgb);
                    true
                } else {
                    false
                }
            }
            Format::Hsl => {
                let max = if *index == 0 { 360.0 } else { 100.0 };
                if let Ok(channel) = value.parse::<f32>() {
                    if (0.0..=max).contains(&channel) {
                        self.hsl[*index] = if *index == 0 {
                            channel % 360.0
                        } else {
                            channel / max
                        };
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
        };
        self.error = !valid;
        if valid {
            self.field = None;
        }
        valid
    }
}

pub(super) fn parse_hex(value: &str) -> Option<[u8; 3]> {
    let value = value.strip_prefix('#').unwrap_or(value);
    if !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = u32::from_str_radix(value, 16).ok()?;
    match value.len() {
        3 => Some([
            (rgb >> 8) as u8 * 17,
            ((rgb >> 4) & 15) as u8 * 17,
            (rgb & 15) as u8 * 17,
        ]),
        6 => Some([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]),
        _ => None,
    }
}

pub(super) fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn hsl_to_rgb([h, s, l]: [f32; 3]) -> [u8; 3] {
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        let channel = l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (channel * 255.0).round() as u8
    })
}

pub(super) fn rgb_to_hsl(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(|v| f32::from(v) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let l = (max + min) * 0.5;
    if delta <= f32::EPSILON {
        return [0.0, 0.0, l];
    }
    let sector = if max == r {
        (g - b) / delta
    } else if max == g {
        2.0 + (b - r) / delta
    } else {
        4.0 + (r - g) / delta
    };
    [
        (sector * 60.0).rem_euclid(360.0),
        delta / (1.0 - (2.0 * l - 1.0).abs()),
        l,
    ]
}

impl ColorEditor {
    pub(super) fn focus_field(&mut self, index: usize) {
        let mut editor = glint::text_input::TextEdit::with_text(self.values()[index].clone());
        editor.select_all();
        self.field = Some((index, editor));
    }

    /// Returns whether the field handled the key and any selected text to copy.
    pub(super) fn edit_key(
        &mut self,
        key: crate::widget_layer::DesktopKey,
        paste: Option<&str>,
    ) -> Option<Option<String>> {
        use crate::widget_layer::DesktopKey::*;
        let (index, input) = self.field.as_mut()?;
        let accept = |ch: char| match self.format {
            Format::Hex => ch.is_ascii_hexdigit() || ch == '#',
            Format::Rgb => ch.is_ascii_digit(),
            Format::Hsl => ch.is_ascii_digit() || ch == '.',
        };
        let mut copy = None;
        let mut changed = false;
        match key {
            Escape => {
                self.field = None;
                self.error = false;
            }
            Enter => {
                self.commit_field();
            }
            Tab { back } => {
                let index = *index;
                if !self.commit_field() {
                    return Some(None);
                }
                let len = self.values().len();
                // At the end of the component fields, return focus to the sheet.
                let next = if back {
                    index.checked_sub(1)
                } else {
                    (index + 1 < len).then_some(index + 1)
                };
                if let Some(next) = next {
                    self.focus_field(next);
                } else {
                    return None;
                }
            }
            CtrlA => input.select_all(),
            CtrlC | CtrlX => {
                if input.has_selection() {
                    copy = Some(input.selected_text().to_owned());
                    if key == CtrlX {
                        changed = input.delete_selection();
                    }
                }
            }
            CtrlZ => changed = input.undo(),
            CtrlY => changed = input.redo(),
            Backspace => changed = input.backspace(),
            Delete => changed = input.delete(),
            WordBackspace => changed = input.delete_word_left(),
            WordDelete => changed = input.delete_word_right(),
            Home | HomeShift => input.home(key == HomeShift),
            End | EndShift => input.end(key == EndShift),
            Left | LeftShift | Right | RightShift | WordLeft | WordLeftShift | WordRight
            | WordRightShift => {
                let left = matches!(key, Left | LeftShift | WordLeft | WordLeftShift);
                let extend = matches!(key, LeftShift | RightShift | WordLeftShift | WordRightShift);
                let word = matches!(key, WordLeft | WordRight | WordLeftShift | WordRightShift);
                input.move_cursor(if left { -1 } else { 1 }, extend, word);
            }
            Char(ch) if accept(ch) && input.text().len() - input.selected_text().len() < 12 => {
                changed = input.insert_text(&ch.to_string());
            }
            CtrlV => {
                if let Some(value) = paste.map(str::trim) {
                    if value.chars().all(accept)
                        && value.len() + input.text().len() - input.selected_text().len() <= 12
                    {
                        changed = input.insert_text(value);
                    }
                }
            }
            _ => {}
        }
        if changed {
            self.error = false;
        }
        Some(copy)
    }
}

impl Form<'_> {
    pub(super) fn color(&mut self, color: &ColorEditor, copied: bool) {
        let rgb = color.rgb();
        let preview = self.take(74.0, 12.0);
        let old = rect(preview.x, preview.y, preview.w * 0.27, preview.h);
        let next = rect(
            old.right() + self.dp(4.0),
            preview.y,
            preview.w - old.w - self.dp(4.0),
            preview.h,
        );
        if self.visible(preview) {
            chip(
                self.scene,
                old,
                self.look.rad(22.0),
                ink(color.original, self.alpha),
            );
            chip(self.scene, next, self.look.rad(22.0), ink(rgb, self.alpha));
            centered(
                self.scene,
                old,
                "Current",
                self.dp(12.0),
                ink(contrast_ink(color.original), self.alpha),
            );
            centered(
                self.scene,
                next,
                &hex(rgb),
                self.dp(26.0),
                ink(contrast_ink(rgb), self.alpha),
            );
            self.interactive(old, Action::Swatch(color.original));
        }

        let room = self.viewport.h / self.look.ui_scale.max(0.01);
        let plane = self.take((room - 375.0).clamp(90.0, 174.0), 12.0);
        if self.visible(plane) {
            let hue = color.hsl[0].round() as u16;
            COLOR_PLANE.with(|cache| {
                let mut cache = cache.borrow_mut();
                if cache.as_ref().is_none_or(|(key, _)| *key != hue) {
                    const SIZE: u32 = 64;
                    let mut data = Vec::with_capacity((SIZE * SIZE * 4) as usize);
                    for y in 0..SIZE {
                        for x in 0..SIZE {
                            let [r, g, b] = hsl_to_rgb([
                                hue as f32,
                                x as f32 / (SIZE - 1) as f32,
                                1.0 - y as f32 / (SIZE - 1) as f32,
                            ]);
                            data.extend([r, g, b, 255]);
                        }
                    }
                    *cache = IconAsset::from_premultiplied_rgba(SIZE, SIZE, data)
                        .ok()
                        .map(|asset| (hue, Arc::new(asset)));
                }
                if let Some((_, asset)) = cache.as_ref() {
                    self.scene.image_rounded(
                        plane.x,
                        plane.y,
                        plane.w,
                        plane.h,
                        self.look.rad(18.0),
                        Arc::clone(asset),
                        self.alpha,
                    );
                }
            });
            let radius = self.dp(10.0).min(plane.w * 0.5).min(plane.h * 0.5);
            let cx =
                (plane.x + plane.w * color.hsl[1]).clamp(plane.x + radius, plane.right() - radius);
            let cy = (plane.y + plane.h * (1.0 - color.hsl[2]))
                .clamp(plane.y + radius, plane.bottom() - radius);
            let thumb = rect(cx - radius, cy - radius, radius * 2.0, radius * 2.0);
            glyph(
                self.scene,
                thumb,
                "radio_button_unchecked",
                radius * 2.0,
                ink(contrast_ink(rgb), self.alpha),
            );
            self.interactive(plane, Action::ColorPlane);
        }

        let hue_bar = self.take(24.0, 13.0);
        if self.visible(hue_bar) {
            let h = self.dp(10.0);
            if let Some(gradient) = hue_gradient() {
                self.scene.image_rounded(
                    hue_bar.x,
                    hue_bar.cy() - h * 0.5,
                    hue_bar.w,
                    h,
                    h * 0.5,
                    gradient,
                    self.alpha,
                );
            }
            let size = self.dp(18.0);
            let cx = hue_bar.x + color.hsl[0] / 360.0 * hue_bar.w;
            glyph(
                self.scene,
                rect(cx - size * 0.5, hue_bar.cy() - size * 0.5, size, size),
                "radio_button_unchecked",
                size,
                ink(self.theme.on_surface, self.alpha),
            );
            self.interactive(hue_bar, Action::ColorHue);
        }
        let modes = self.take(36.0, 10.0);
        let values = color.values();
        let fields = self.take(49.0, 6.0);
        if self.visible(modes) {
            chip(
                self.scene,
                modes,
                modes.h * 0.5,
                ink(self.theme.surface_container_high, self.alpha),
            );
            for (i, (format, title)) in [
                (Format::Hex, "Hex"),
                (Format::Rgb, "RGB"),
                (Format::Hsl, "HSL"),
            ]
            .into_iter()
            .enumerate()
            {
                let r = rect(
                    modes.x + modes.w * i as f32 / 3.0,
                    modes.y,
                    modes.w / 3.0,
                    modes.h,
                );
                if color.format == format {
                    chip(
                        self.scene,
                        r,
                        r.h * 0.5,
                        ink(self.theme.secondary_container, self.alpha),
                    );
                }
                centered(
                    self.scene,
                    r,
                    title,
                    self.dp(13.0),
                    ink(self.theme.on_surface, self.alpha),
                );
                self.interactive(r, Action::ColorMode(format));
            }
        }
        if self.visible(fields) {
            let names = match color.format {
                Format::Hex => ["Hex colour", "", ""],
                Format::Rgb => ["Red", "Green", "Blue"],
                Format::Hsl => ["Hue °", "Saturation %", "Lightness %"],
            };
            let n = values.len() as f32;
            let gap = self.dp(5.0);
            let width = (fields.w - (n - 1.0) * gap) / n;
            for (i, value) in values.iter().enumerate() {
                let r = rect(
                    fields.x + (width + gap) * i as f32,
                    fields.y,
                    width,
                    fields.h,
                );
                let editing = color.field.as_ref().filter(|(active, _)| *active == i);
                let border = if color.error && editing.is_some() {
                    self.theme.error
                } else if editing.is_some() {
                    self.theme.primary
                } else {
                    self.theme.outline_variant
                };
                self.scene.outlined_round_rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    self.look.rad(12.0),
                    if editing.is_some() { 2.0 } else { 1.0 },
                    ink(self.theme.surface_container_low, self.alpha),
                    ink(border, self.alpha),
                );
                label(
                    self.scene,
                    r.x + self.dp(12.0),
                    r.y + self.dp(12.0),
                    names[i],
                    self.dp(10.0),
                    530,
                    ink(self.theme.on_surface_variant, self.alpha),
                    r.w - self.dp(20.0),
                );
                let value = editing.map_or(value.as_str(), |(_, draft)| draft.text());
                let size = self.dp(15.0);
                let measure = |text: &str| glint::desktop_widgets::text_width(text, size, 640);
                let start = r.x + self.dp(12.0);
                let right = r.right() - self.dp(7.0);
                if let Some((_, input)) = editing {
                    let (a, b) = input.selection();
                    if a != b {
                        let x = (start + measure(&value[..a])).min(right);
                        let end = (start + measure(&value[..b])).min(right);
                        chip(
                            self.scene,
                            rect(x, r.y + self.dp(20.0), end - x, self.dp(22.0)),
                            self.dp(4.0),
                            ink(self.theme.secondary_container, self.alpha),
                        );
                    } else {
                        let x = (start + input.caret_x(measure)).min(right);
                        chip(
                            self.scene,
                            rect(x, r.y + self.dp(23.0), self.dp(1.5), self.dp(18.0)),
                            self.dp(1.0),
                            ink(self.theme.primary, self.alpha),
                        );
                    }
                }
                label(
                    self.scene,
                    start,
                    r.y + self.dp(32.0),
                    value,
                    size,
                    640,
                    ink(self.theme.on_surface, self.alpha),
                    r.w - self.dp(18.0),
                );
                self.interactive(r, Action::ColorField(i));
            }
        }
        if color.error {
            let message = self.take(22.0, 0.0);
            let text = match color.format {
                Format::Hex => "Enter 3 or 6 hexadecimal digits.",
                Format::Rgb => "Enter a whole number from 0 to 255.",
                Format::Hsl => "Hue takes 0–360°. Saturation and lightness take 0–100%.",
            };
            label(
                self.scene,
                message.x,
                message.cy(),
                text,
                self.dp(11.0),
                540,
                ink(self.theme.error, self.alpha),
                message.w,
            );
        }
        self.heading("Theme colours");
        let swatches = self.take(34.0, 15.0);
        if self.visible(swatches) {
            let colors = [
                self.theme.primary,
                self.theme.secondary,
                self.theme.tertiary,
                self.theme.error,
                self.theme.on_surface,
                self.theme.outline,
                [255; 3],
                [0; 3],
            ];
            let step = swatches.w / colors.len() as f32;
            for (i, candidate) in colors.into_iter().enumerate() {
                let r = rect(
                    swatches.x + i as f32 * step,
                    swatches.y,
                    step - self.dp(3.0),
                    swatches.h,
                );
                let action = Action::Swatch(candidate);
                let selected = candidate == rgb;
                chip(
                    self.scene,
                    r,
                    self.look.rad(if selected { 11.0 } else { 17.0 }),
                    ink(candidate, self.alpha),
                );
                if selected || self.hover == Some(&action) {
                    glyph(
                        self.scene,
                        r,
                        if selected { "check" } else { "colorize" },
                        self.dp(16.0),
                        ink(contrast_ink(candidate), self.alpha),
                    );
                }
                self.interactive(r, action);
            }
        }
        let foot = self.take(43.0, 8.0);
        if self.visible(foot) {
            let gap = self.dp(8.0);
            let pick_w = foot.h;
            let pick_rect = rect(foot.x, foot.y, pick_w, foot.h);
            let rest_x = pick_rect.right() + gap;
            let rest_w = (foot.right() - rest_x).max(0.0);
            let copy = rect(rest_x, foot.y, (rest_w - gap) * 0.44, foot.h);
            let apply = rect(
                copy.right() + gap,
                foot.y,
                foot.right() - copy.right() - gap,
                foot.h,
            );
            chip(
                self.scene,
                pick_rect,
                pick_rect.h * 0.5,
                ink(self.theme.surface_container_highest, self.alpha),
            );
            if self.hover == Some(&Action::PickFromScreen) {
                chip(
                    self.scene,
                    pick_rect,
                    pick_rect.h * 0.5,
                    ink(self.theme.on_surface, self.alpha * 0.12),
                );
            }
            glyph(
                self.scene,
                pick_rect,
                "colorize",
                self.dp(18.0),
                ink(self.theme.on_surface, self.alpha),
            );
            self.interactive(pick_rect, Action::PickFromScreen);
            for (r, title, action, fill, text) in [
                (
                    copy,
                    if copied { "Copied" } else { "Copy colour" },
                    Action::Copy,
                    self.theme.secondary_container,
                    self.theme.on_secondary_container,
                ),
                (
                    apply,
                    if color.outline {
                        "Apply outline"
                    } else {
                        "Save colour"
                    },
                    Action::Apply,
                    self.theme.primary,
                    self.theme.on_primary,
                ),
            ] {
                chip(self.scene, r, r.h * 0.5, ink(fill, self.alpha));
                if self.hover == Some(&action) {
                    chip(self.scene, r, r.h * 0.5, ink(text, self.alpha * 0.12));
                }
                centered(self.scene, r, title, self.dp(13.0), ink(text, self.alpha));
                self.interactive(r, action);
            }
        }
    }
}

thread_local! {
    static COLOR_PLANE: std::cell::RefCell<Option<(u16, Arc<IconAsset>)>> = const { std::cell::RefCell::new(None) };
}

fn hue_gradient() -> Option<Arc<IconAsset>> {
    static HUE_GRADIENT: std::sync::OnceLock<Option<Arc<IconAsset>>> = std::sync::OnceLock::new();
    HUE_GRADIENT
        .get_or_init(|| {
            const WIDTH: u32 = 360;
            let mut pixels = Vec::with_capacity((WIDTH * 4) as usize);
            for degree in 0..WIDTH {
                let [r, g, b] = hsl_to_rgb([degree as f32, 0.92, 0.54]);
                pixels.extend([r, g, b, 255]);
            }
            IconAsset::from_premultiplied_rgba(WIDTH, 1, pixels)
                .ok()
                .map(Arc::new)
        })
        .clone()
}

fn contrast_ink(rgb: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = rgb.map(|value| {
        let x = f32::from(value) / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    });
    if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179 {
        [0; 3]
    } else {
        [255; 3]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget_layer::DesktopKey::*;

    #[test]
    fn colour_modes_share_one_value_and_validate_drafts() {
        let mut color = ColorEditor::new([0, 0, 0], true);
        color.focus_field(0);
        color.edit_key(CtrlV, Some("#24BFAA"));
        color.edit_key(Enter, None);
        assert_eq!(color.rgb(), [36, 191, 170]);

        color.format = Format::Rgb;
        color.focus_field(0);
        color.edit_key(CtrlV, Some("256"));
        color.edit_key(Enter, None);
        assert!(color.error);
        assert_eq!(color.rgb(), [36, 191, 170]);
        color.edit_key(Escape, None);

        color.format = Format::Hsl;
        color.focus_field(1);
        color.edit_key(CtrlV, Some("0"));
        color.edit_key(Enter, None);
        let [r, g, b] = color.rgb();
        assert_eq!([r, g], [g, b]);
        assert_eq!(parse_hex("#abc"), Some([170, 187, 204]));
    }
}
