// SPDX-License-Identifier: LicenseRef-Unknown
//! Dedicated native Lucid-style media dialog.
//!
//! Wayland integration points added for parity (all additive):
//! - Lyrics: call `load_lyrics(path)` (`.lrc` sidecar or embedded metadata),
//!   keep a `LyricsState`, update it with the live position, and pass
//!   `MediaDialogExtras { page: MediaDialogPage::Lyrics, lyrics: Some(state), .. }`
//!   to `media_dialog_scene_with_extras`.
//! - Wheel controls: feed vertical scroll deltas (in notches) into
//!   `status::MediaWheelAccumulator` via `status::wheel_volume_step` /
//!   `status::wheel_seek_step`, then execute `status::send_wheel_command` (or
//!   `StatusService::seek`). `MediaDialogExtras::volume_percent` /
//!   `seek_preview_ms` render feedback.
//! - Multi-player/queue: `status::collect_players()` + `PlayerSwitcher`,
//!   `StatusService::select_player(Some(instance))`, and
//!   `status::query_mpris_queue(instance)` (off the render thread) feed
//!   `MediaDialogExtras::{players, active_player, queue}` with
//!   `MediaDialogPage::Queue`; clicks route through `hit_media_dialog_extras`.
//! - Visualiser: `status::shared_visualizer()` is the single sampler handle;
//!   call `set_active(playing)` and attach `shared.snapshot()` via
//!   `MediaDialogExtras::with_shared_visualizer`. The same snapshot can feed
//!   the desktop visualiser widget.
//! - Remote covers: `MediaArtResolver::resolve` now transparently looks up and
//!   asynchronously fills the bounded XDG cache for `http(s)` URLs.

use std::sync::Arc;

use bwliss_shell::design::{STATE_HOVER, STATE_PRESSED};
use bwliss_shell::icons::IconAsset;
use bwliss_shell::look::{js_round, LookConfig};
use bwliss_shell::status::{self, MediaStatus, PlaybackState};
use bwliss_shell::theme::ThemePalette;

/// Re-exported integration APIs for wayland/widget callers.
#[allow(unused_imports)]
pub use bwliss_shell::status::lyrics::{
    extract_embedded_lyrics, interlude_dot_fill, interlude_dot_swell, load_lyrics,
    lyric_interludes, lyric_line_bg_words, lyric_line_words, lyrics_scroll_start, parse_lrc,
    word_glow_pulse, word_long_weight, word_sung_fraction, LyricLine, LyricWord, Lyrics,
    LyricsState,
};
#[allow(unused_imports)]
pub use bwliss_shell::status::{
    shared_visualizer, wheel_seek_step, wheel_volume_step, LoopStatus, MediaControls,
    MediaWheelAccumulator, MediaWheelRegion, PlayerSummary, PlayerSwitcher, QueueEntry, QueueModel,
    SharedVisualizer, VisualizerFrame, WheelCommand,
};

use crate::render::paint::{cubic_bezier_ease, lucid_default_spatial_curve, lucid_out_cubic, Rect};
use crate::render::slider::{Slider, WaveSpec};
use crate::render::{line_height, text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor};

mod layout;
mod model;
mod paint;

pub use layout::*;
pub use model::*;
pub use paint::*;

/// Widest dialog body, matching Lucid's `Theme.dp(400)` media panel cap.
pub const PANEL_MAX_WIDTH: f32 = 400.0;
/// Album cover tile size in Lucid toolkit pixels (96 dp).
const ART_SIZE: f32 = 96.0;
const SOURCE_PAD_X: f32 = 6.0;
const SOURCE_ICON_GAP: f32 = 4.0;
const SOURCE_ICON_SIZE: f32 = 14.0;

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn color_alpha(color: Rgba, alpha: f32) -> Rgba {
    with_alpha(color, (color[3] * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0))
}

fn glass_alpha(look: &LookConfig) -> f32 {
    if look.glass_alpha.is_finite() {
        look.glass_alpha.clamp(0.0, 1.0)
    } else {
        0.32
    }
}

fn finite_positive(value: f32) -> Option<f32> {
    (value.is_finite() && value > 0.0).then_some(value)
}

fn text_width_weighted(text: &str, size: f32, weight: u16) -> f32 {
    if text.is_empty() || !size.is_finite() || size <= 0.0 {
        return 0.0;
    }
    glint::desktop_widgets::text_width(text, size, weight)
}

fn text_width(text: &str, size: f32) -> f32 {
    text_width_weighted(text, size, 500)
}

/// Keeps single-line labels inside their column using real glyph advances,
/// ending with an ellipsis.
fn capped_text_weighted(text: &str, max_width: f32, size: f32, weight: u16) -> String {
    if max_width <= 0.0 || text.is_empty() {
        return String::new();
    }
    if text_width_weighted(text, size, weight) <= max_width {
        return text.to_owned();
    }
    let ellipsis = '…';
    let ellipsis_w = text_width_weighted("…", size, weight);
    if ellipsis_w > max_width {
        return "…".to_owned();
    }
    let mut out = String::new();
    let mut width = 0.0;
    for ch in text.chars() {
        let mut buf = [0u8; 4];
        let w = text_width_weighted(ch.encode_utf8(&mut buf), size, weight);
        if width + w + ellipsis_w > max_width {
            break;
        }
        out.push(ch);
        width += w;
    }
    if out.is_empty() {
        return "…".to_owned();
    }
    out.push(ellipsis);
    out
}

fn capped_text(text: &str, max_width: f32, size: f32) -> String {
    capped_text_weighted(text, max_width, size, 500)
}

/// Formats milliseconds as Lucid's `m:ss`.
pub fn format_time_ms(ms: u64) -> String {
    let secs = ms / 1000;
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn display_fields(media: Option<&MediaStatus>) -> (String, String, String) {
    display_fields_for(media, None)
}

fn display_fields_for(
    media: Option<&MediaStatus>,
    identity_override: Option<&str>,
) -> (String, String, String) {
    match media {
        Some(media) => {
            let title = media.title.trim();
            let title = if title.is_empty() { "Unknown" } else { title };
            let artist = media.artist.trim();
            let identity = identity_override.map(str::trim).filter(|s| !s.is_empty());
            let player = identity.unwrap_or_else(|| media.player.trim());
            let player = if player.is_empty() {
                "Media player"
            } else {
                player
            };
            (title.to_owned(), artist.to_owned(), player.to_owned())
        }
        None => (
            "Nothing playing".to_owned(),
            "Start something and it lands here".to_owned(),
            String::new(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::icons::IconAsset;

    fn sample_media() -> MediaStatus {
        MediaStatus {
            player: "Spotify".to_owned(),
            status: PlaybackState::Playing,
            title: "Song".to_owned(),
            artist: "Artist".to_owned(),
            art_url: None,
            position_ms: Some(65_000),
            length_ms: Some(180_000),
        }
    }

    fn sample_model() -> MediaDialogModel {
        MediaDialogModel::new(
            1280.0,
            800.0,
            Some(Rect {
                x: 300.0,
                y: 22.0,
                w: 200.0,
                h: 35.0,
            }),
            Some(sample_media()),
            None,
        )
    }

    #[test]
    fn vinyl_ring_dots_keep_gaps_at_multiple_sizes() {
        for scale in [0.75, 1.0, 1.5, 2.0] {
            let mut look = LookConfig::default();
            look.ui_scale = scale;
            for size in [48.0, 96.0, 192.0, 384.0] {
                let dots = vinyl_ring_dots(
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        w: size * scale,
                        h: size * scale,
                    },
                    &look,
                );
                assert!(dots.len() > 2);
                for i in 0..dots.len() {
                    let (x, y, r) = dots[i];
                    let (nx, ny, nr) = dots[(i + 1) % dots.len()];
                    assert!((x - nx).hypot(y - ny) > r + nr + 0.4);
                }
            }
        }
    }

    #[test]
    fn panel_variants_have_distinct_geometry_and_cover_hits() {
        let look = LookConfig::default();
        let mut model = sample_model();
        let side = media_dialog_layout(&model, &look);
        model.panel_style = MediaPanelStyle::Mini;
        let mini = media_dialog_layout(&model, &look);
        assert!(mini.panel.w < side.panel.w);
        assert_eq!(mini.cover.w, 0.0);
        assert_eq!(mini.info_x, mini.panel.x + mini.pad);
        model.panel_style = MediaPanelStyle::Cover;
        let cover = media_dialog_layout(&model, &look);
        assert!((cover.cover.h / cover.content_w - 0.56).abs() < 0.01);
        assert!(cover.header_y >= cover.cover.bottom());
        let (lyrics, queue) = player_page_buttons(&cover, &look);
        assert!(lyrics.right() <= queue.x && queue.right() <= cover.close.x);
        assert_eq!(lyrics.y, cover.close.y);
        assert!(queue.bottom() <= cover.progress.y);
        model.panel_style = MediaPanelStyle::Vinyl;
        let vinyl = media_dialog_layout(&model, &look);
        let area = vinyl.hero_area.unwrap();
        assert!((area.h / vinyl.content_w - 0.62).abs() < 0.01);
        assert!((vinyl.cover.cx() - area.cx()).abs() < 0.01);
        assert!(vinyl.progress.y > vinyl.cover.bottom());
        let mut controls = MediaControls::default();
        controls.can_raise = true;
        assert_eq!(
            hit_media_dialog_with_controls(
                &vinyl,
                &controls,
                &look,
                vinyl.cover.cx(),
                vinyl.cover.cy()
            ),
            MediaDialogAction::Noop
        );
        controls.can_control = true;
        controls.can_play = true;
        assert_eq!(
            hit_media_dialog_with_controls(
                &vinyl,
                &controls,
                &look,
                vinyl.cover.cx(),
                vinyl.cover.cy()
            ),
            MediaDialogAction::Cover
        );
        assert_eq!(
            hit_media_dialog_with_controls(
                &cover,
                &MediaControls {
                    can_raise: true,
                    ..MediaControls::default()
                },
                &look,
                cover.cover.cx(),
                cover.cover.cy()
            ),
            MediaDialogAction::Cover
        );
        assert_eq!(
            MediaPanelStyle::from_preference("unknown"),
            MediaPanelStyle::Side
        );
    }

    #[test]
    fn layout_anchors_below_pill_and_stays_on_screen() {
        let look = LookConfig::default();
        let model = sample_model();
        let layout = media_dialog_layout(&model, &look);
        // Left-aligned to the pill's left edge (Lucid popupX default).
        assert!((layout.panel.x - 300.0).abs() <= 1.0);
        assert!(layout.panel.y >= 22.0 + 35.0);
        assert!(layout.panel.x >= 0.0);
        assert!(layout.panel.right() <= 1280.0);
        assert!(layout.panel.bottom() <= 800.0);

        let far_right = MediaDialogModel::new(
            800.0,
            600.0,
            Some(Rect {
                x: 680.0,
                y: 15.0,
                w: 100.0,
                h: 30.0,
            }),
            Some(sample_media()),
            None,
        );
        let clamped = media_dialog_layout(&far_right, &look);
        assert!(clamped.panel.right() <= 800.0);
        assert!(clamped.panel.x >= 0.0);
        assert!(clamped.panel.w <= look.dp(PANEL_MAX_WIDTH));
        assert!(clamped.close.x + clamped.close.w <= clamped.panel.right());
        assert!(clamped.previous.x >= clamped.panel.x);
        assert!(clamped.next.right() <= clamped.panel.right());

        let tiny = MediaDialogModel::new(
            220.0,
            360.0,
            Some(Rect {
                x: 80.0,
                y: 22.0,
                w: 80.0,
                h: 35.0,
            }),
            Some(sample_media()),
            None,
        );
        let compact = media_dialog_layout(&tiny, &look);
        assert!(compact.panel.x >= 0.0 && compact.panel.right() <= 220.0);
        assert!(compact.panel.bottom() <= 360.0);
        assert!(compact.previous.x >= compact.panel.x);
        assert!(compact.next.right() <= compact.panel.right());
        assert!(compact.close.right() <= compact.panel.right());
        assert!(compact.cover.right() < compact.panel.right());
    }

    #[test]
    fn layout_stands_above_the_pill_on_a_bottom_bar() {
        let mut look = LookConfig::default();
        look.bar.position = "bottom".to_owned();
        look.bar.popup_mode = true;
        look.bar.popup_gap = 10.0;
        let model = MediaDialogModel::new(
            1280.0,
            800.0,
            Some(Rect {
                x: 300.0,
                y: 743.0,
                w: 200.0,
                h: 35.0,
            }),
            Some(sample_media()),
            None,
        );
        let layout = media_dialog_layout(&model, &look);
        assert!(
            (layout.panel.bottom() - (743.0 - look.bar_popup_gap_px())).abs() <= 1.0,
            "panel bottom {} should sit the popup gap above the pill top",
            layout.panel.bottom()
        );
        assert!(layout.panel.y >= 0.0);
    }

    #[test]
    fn hit_testing_routes_controls_panel_background_and_outside() {
        let look = LookConfig::default();
        let model = sample_model();
        let layout = media_dialog_layout(&model, &look);
        let center = |rect: Rect| hit_media_dialog(&layout, rect.cx(), rect.cy());
        assert_eq!(center(layout.previous), MediaDialogAction::Previous);
        assert_eq!(center(layout.play), MediaDialogAction::PlayPause);
        assert_eq!(center(layout.next), MediaDialogAction::Next);
        assert_eq!(center(layout.close), MediaDialogAction::Close);
        assert_eq!(
            hit_media_dialog(
                &layout,
                layout.panel.x + layout.pad,
                layout.panel.bottom() - 2.0
            ),
            MediaDialogAction::Noop
        );
        assert_eq!(
            hit_media_dialog(&layout, 2.0, 2.0),
            MediaDialogAction::Outside
        );
        assert_eq!(
            hit_media_dialog(&layout, 1278.0, 798.0),
            MediaDialogAction::Outside
        );
    }

    #[test]
    fn page_slide_uses_native_slide_view() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let extras = MediaDialogExtras::default().with_page(MediaDialogPage::Lyrics);
        let mut slides =
            glint::SlideView::horizontal(MediaDialogPage::ALL.len()).with_duration(0.32);
        assert!(slides.set_page(MediaDialogPage::Lyrics.index()));
        assert!(slides.advance(0.16));
        let (_, sliding) = media_dialog_scene_with_slide(&model, &theme, &look, &extras, &slides);
        let content = sliding.expect("mid-slide content layer");
        let layout = media_dialog_layout(&model, &look);
        assert_eq!(
            content.clip,
            Some([
                layout.panel.x + 1.0,
                layout.panel.y + 1.0,
                (layout.panel.w - 2.0).max(1.0),
                (layout.panel.h - 2.0).max(1.0),
            ])
        );
        assert!(!content.rects.is_empty());
        slides.snap();
        let (_, settled) = media_dialog_scene_with_slide(&model, &theme, &look, &extras, &slides);
        assert!(
            settled.is_none(),
            "settled view paints only the target page"
        );
    }

    #[test]
    fn scene_shows_track_player_cover_progress_and_transport() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let asset = Arc::new(IconAsset::from_premultiplied_rgba(2, 2, vec![255; 16]).unwrap());
        let mut model = sample_model();
        model.art = Some(Arc::clone(&asset));
        let scene = media_dialog_scene(&model, &theme, &look);
        assert!(scene.texts.iter().any(|text| text.text == "Song"));
        assert!(scene.texts.iter().any(|text| text.text == "Artist"));
        assert!(scene.texts.iter().any(|text| text.text == "Spotify"));
        assert!(scene.texts.iter().any(|text| text.text == "1:05"));
        assert!(scene.texts.iter().any(|text| text.text == "3:00"));
        assert!(scene.texts.iter().any(|text| text.text == "pause"));
        assert!(scene.texts.iter().any(|text| text.text == "skip_previous"));
        assert!(scene.texts.iter().any(|text| text.text == "skip_next"));
        assert!(scene.texts.iter().any(|text| text.text == "close"));
        assert!(scene
            .images
            .iter()
            .any(|image| Arc::ptr_eq(&image.asset, &asset)));
        assert!(scene
            .rects
            .iter()
            .any(|rect| (rect.fill[0] - rgba(theme.primary, 1.0)[0]).abs() < 1e-6));

        model.media.as_mut().unwrap().status = PlaybackState::Paused;
        let paused = media_dialog_scene(&model, &theme, &look);
        assert!(paused.texts.iter().any(|text| text.text == "play_arrow"));
    }

    fn sample_snapshot(art: Option<Arc<IconAsset>>, playing: bool) -> TrackSnapshot {
        TrackSnapshot {
            title: "Old Song".to_owned(),
            artist: "Old Artist".to_owned(),
            player: "OldPlayer".to_owned(),
            art,
            palette: None,
            seed: None,
            playing,
            fraction: 0.8,
            position_ms: 144_000,
            length_ms: 180_000,
        }
    }

    #[test]
    fn track_transition_paints_both_tracks_mid_crossfade() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let new_art = Arc::new(IconAsset::from_premultiplied_rgba(2, 2, vec![255; 16]).unwrap());
        let old_art = Arc::new(IconAsset::from_premultiplied_rgba(2, 2, vec![128; 16]).unwrap());
        let mut model = sample_model();
        model.art = Some(Arc::clone(&new_art));
        model.track_transition = Some(TrackTransitionView {
            t: 0.5,
            from: sample_snapshot(Some(Arc::clone(&old_art)), false),
        });
        let scene = media_dialog_scene(&model, &theme, &look);

        let alpha_of = |text: &str| {
            scene
                .texts
                .iter()
                .find(|item| item.text == text)
                .map(|item| item.color[3])
                .unwrap_or_else(|| panic!("text {text} missing"))
        };
        // Both halves of the header are on screen, half faded each.
        assert!((alpha_of("Old Song") - 0.5).abs() < 1e-4);
        assert!((alpha_of("Song") - 0.5).abs() < 1e-4);
        assert!(scene.texts.iter().any(|text| text.text == "Old Artist"));
        assert!(scene.texts.iter().any(|text| text.text == "OldPlayer"));
        // Both covers are painted (outgoing beneath incoming).
        assert!(scene
            .images
            .iter()
            .any(|image| Arc::ptr_eq(&image.asset, &old_art)));
        assert!(scene
            .images
            .iter()
            .any(|image| Arc::ptr_eq(&image.asset, &new_art)));
        // Progress label blends old position (2:24) into new (1:05).
        assert!(scene.texts.iter().any(|text| text.text == "1:44"));
        // Play-state flipped with the track: both glyphs crossfade.
        assert!((alpha_of("play_arrow") - 0.5).abs() < 1e-4);
        assert!((alpha_of("pause") - 0.5).abs() < 1e-4);
    }

    #[test]
    fn track_transition_anim_advances_and_clears() {
        let look = LookConfig::default();
        let mut anim = MediaDialogAnim::new(true);
        anim.begin_track_transition(sample_snapshot(None, true), &look, false);
        let first = anim.track.clone().expect("transition begun");
        assert_eq!(first.t, 0.0);
        assert!(anim.is_animating());
        assert!(anim.advance(0.1));
        let mid = anim.track.clone().expect("transition mid-flight");
        assert!(mid.t > 0.0 && mid.t < 1.0, "eased t mid-flight: {}", mid.t);
        assert!(anim.advance(1.0));
        assert!(anim.track.is_none(), "transition clears at completion");
        assert!(!anim.track_transition_active());

        anim.begin_track_transition(sample_snapshot(None, true), &look, true);
        assert!(anim.track.is_none(), "reduced motion snaps instantly");
    }

    #[test]
    fn cover_fallback_and_unknown_metadata_are_graceful() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = MediaDialogModel::new(
            960.0,
            600.0,
            None,
            Some(MediaStatus {
                player: String::new(),
                status: PlaybackState::Paused,
                title: String::new(),
                artist: "  ".to_owned(),
                art_url: None,
                position_ms: None,
                length_ms: None,
            }),
            None,
        );
        let scene = media_dialog_scene(&model, &theme, &look);
        assert!(scene.texts.iter().any(|text| text.text == "Unknown"));
        assert!(scene.texts.iter().any(|text| text.text == "Media player"));
        assert!(scene.texts.iter().any(|text| text.text == "music_note"));
        assert!(scene.images.is_empty());

        let empty = MediaDialogModel::new(960.0, 600.0, None, None, None);
        let scene = media_dialog_scene(&empty, &theme, &look);
        assert!(scene
            .texts
            .iter()
            .any(|text| text.text == "Nothing playing"));
        assert!(scene
            .texts
            .iter()
            .any(|text| text.text == "Start something and it lands here"));
    }

    #[test]
    fn long_labels_are_truncated_and_timeless_tracks_show_live() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut media = sample_media();
        media.title = "A very long song title ".repeat(30);
        media.artist = "A very long artist name ".repeat(30);
        media.length_ms = None;
        let model = MediaDialogModel::new(1280.0, 800.0, None, Some(media), None);
        let scene = media_dialog_scene(&model, &theme, &look);
        let title = scene
            .texts
            .iter()
            .find(|text| text.text.starts_with("A very long song title"))
            .expect("title text missing");
        assert!(title.text.ends_with('…'));
        let artist = scene
            .texts
            .iter()
            .find(|text| text.text.starts_with("A very long artist name"))
            .expect("artist text missing");
        assert!(artist.text.ends_with('…'));
        assert!(scene.texts.iter().any(|text| text.text.contains("Live")));
        assert!(scene.texts.iter().any(|text| text.text.contains("1:05")));
    }

    #[test]
    fn format_time_and_bar_play_button_geometry() {
        assert_eq!(format_time_ms(0), "0:00");
        assert_eq!(format_time_ms(65_000), "1:05");
        assert_eq!(format_time_ms(3_599_999), "59:59");

        let mut look = LookConfig::default();
        look.bar.style = "full".to_owned();
        let pill = Rect {
            x: 100.0,
            y: 0.0,
            w: 200.0,
            h: look.full_strip_height(),
        };
        let play = full_bar_media_play_rect(pill, &look).expect("full bar play button");
        assert!(play.x >= pill.x && play.right() <= pill.right());
        assert!(play.y >= pill.y && play.bottom() <= pill.bottom());
        assert!(play.w < pill.w * 0.5);

        // The play button paints in every bar style, so its rect is
        // style-independent (island included).
        let mut compact = look.clone();
        compact.bar.style = "island".to_owned();
        assert_eq!(full_bar_media_play_rect(pill, &compact), Some(play));
        let mut no_button = look.clone();
        no_button.bar.media_play_button = false;
        assert!(full_bar_media_play_rect(pill, &no_button).is_none());
    }

    #[test]
    fn media_dialog_anim_flattens_wave_and_morphs_play_pill() {
        let look = LookConfig::default();
        let mut anim = MediaDialogAnim::new(true);
        assert!((anim.wave_amp - 3.5).abs() < 1e-4);
        anim.sync(false, false, false, true, &look, false);
        assert!(anim.is_animating());
        for _ in 0..8 {
            anim.advance(0.025);
        }
        assert!(anim.wave_amp > 0.0 && anim.wave_amp < 3.5);
        assert!(anim.play_radius_t > 0.5);
        assert!(anim.play_scale < 1.0);
        for _ in 0..30 {
            anim.advance(0.025);
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.wave_amp, 0.0);
        assert!((anim.play_radius_t - 1.0).abs() < 1e-4);
        assert!((anim.play_scale - 0.96).abs() < 1e-4);

        anim.sync(true, true, true, false, &look, false);
        for _ in 0..30 {
            anim.advance(0.025);
        }
        assert!((anim.wave_amp - 4.5).abs() < 1e-4);
        assert!((anim.handle_h - 18.0).abs() < 1e-4);
        assert!((anim.play_scale - 1.05).abs() < 1e-4);
        assert_eq!(anim.play_radius_t, 0.0);
    }

    #[test]
    fn lyrics_geometry_tracks_current_line_and_scrolls() {
        let look = LookConfig::default();
        let mut state = LyricsState::new(parse_lrc(
            "[00:01.00]One\n[00:02.00]Two\n[00:03.00]Three\n[00:04.00]Four\n[00:05.00]Five\n[00:06.00]Six\n",
        ));
        state.update(4_200);
        assert_eq!(state.current_index, Some(3));
        let area = Rect {
            x: 10.0,
            y: 20.0,
            w: 200.0,
            h: 90.0,
        };
        let geometry = lyrics_view_geometry(area, &state, None, &look);
        assert!(geometry.rows >= 1);
        assert!(geometry.start_index > 0);
        assert!(geometry.lines.len() <= geometry.rows);
        let current = geometry
            .lines
            .iter()
            .find(|line| line.current)
            .expect("current lyric visible");
        assert_eq!(current.index, 3);
        assert!(geometry
            .lines
            .iter()
            .all(|line| line.rect.x >= area.x && line.rect.right() <= area.right() + 1e-3));
        assert!(
            geometry
                .lines
                .iter()
                .all(|line| line.rect.y >= area.y - 1e-3
                    && line.rect.bottom() <= area.bottom() + 1e-3)
        );

        // Plain lyrics scroll manually without a highlight.
        let mut plain_state = LyricsState::new(parse_lrc("a\nb\nc\nd\ne\nf\ng\n"));
        plain_state.update(500);
        let plain_geom = lyrics_view_geometry(area, &plain_state, Some(2), &look);
        assert_eq!(plain_geom.start_index, 2);
        assert!(plain_geom.lines.iter().all(|line| !line.current));
    }

    #[test]
    fn lyrics_and_queue_pages_render_and_route_extra_actions() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let layout = media_dialog_layout(&model, &look);

        let mut lyrics_state = LyricsState::new(parse_lrc(
            "[00:01.00]Line one\n[00:02.00]Line two\n[00:03.00]Line three\n",
        ));
        lyrics_state.update(2_100);
        let extras = MediaDialogExtras::default()
            .with_page(MediaDialogPage::Lyrics)
            .with_lyrics(lyrics_state);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &extras);
        assert!(scene.texts.iter().any(|text| text.text == "arrow_back"));
        assert!(scene.texts.iter().any(|text| text.text == "Line"));
        assert!(scene.texts.iter().any(|text| text.text == "two"));
        let layout_now = media_dialog_layout(&model, &look);
        let back = back_button_rect(&layout_now, &look);
        assert_eq!(
            hit_media_dialog_extras(&layout, &extras, &look, back.cx(), back.cy()),
            MediaDialogExtraAction::Back
        );
        let body = page_body_rect(&layout, &look);
        let geometry = lyrics_view_geometry(body, extras.lyrics.as_ref().unwrap(), None, &look);
        let current = geometry.lines.iter().find(|line| line.current).unwrap();
        assert_eq!(
            hit_media_dialog_extras(
                &layout,
                &extras,
                &look,
                current.rect.cx(),
                current.rect.cy()
            ),
            MediaDialogExtraAction::SeekLyricMs(2_000)
        );

        let players = vec![
            PlayerSummary {
                instance: "spotify".to_owned(),
                name: "Spotify".to_owned(),
                status: Some(PlaybackState::Playing),
                ..PlayerSummary::default()
            },
            PlayerSummary {
                instance: "vlc".to_owned(),
                name: "VLC".to_owned(),
                status: Some(PlaybackState::Paused),
                ..PlayerSummary::default()
            },
        ];
        let mut queue = QueueModel::default();
        queue.set_entries(vec![
            QueueEntry {
                title: "First track".to_owned(),
                artist: "Artist".to_owned(),
                ..QueueEntry::default()
            },
            QueueEntry {
                title: "Second track".to_owned(),
                artist: "Artist".to_owned(),
                ..QueueEntry::default()
            },
        ]);
        queue.current = Some(1);
        let extras = MediaDialogExtras::default()
            .with_page(MediaDialogPage::Queue)
            .with_players(players)
            .with_queue(queue);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &extras);
        assert!(scene.texts.iter().any(|text| text.text == "Spotify"));
        assert!(scene
            .texts
            .iter()
            .any(|text| text.text.contains("Second track")));
        assert!(scene.texts.iter().any(|text| text.text == "swap_horiz"));
        let queue_layout = queue_view_layout(
            page_body_rect(&layout, &look),
            extras.players.len(),
            extras.queue.as_ref().unwrap().len(),
            Some(1),
            &look,
        );
        assert!(!queue_layout.player_rows.is_empty());
        assert!(!queue_layout.queue_rows.is_empty());
        let player_row = queue_layout.player_rows[0];
        assert_eq!(
            hit_media_dialog_extras(&layout, &extras, &look, player_row.cx(), player_row.cy()),
            MediaDialogExtraAction::SelectPlayer(0)
        );
    }

    #[test]
    fn visualizer_bars_and_player_extras_are_additive() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let area = Rect {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 20.0,
        };
        let bars = visualizer_bar_rects(area, &[0.0, 0.5, 1.0, 0.25], 4);
        assert!(!bars.is_empty());
        assert!(bars
            .iter()
            .all(|bar| bar.x >= area.x - 1e-3 && bar.right() <= area.right() + 1e-3));
        assert!(bars
            .iter()
            .all(|bar| bar.y >= area.y - 1e-3 && bar.bottom() <= area.bottom() + 1e-3));
        assert!(visualizer_bar_rects(area, &[], 4).is_empty());

        let mut extras = MediaDialogExtras::default();
        extras.visualizer = Some(Arc::new(VisualizerFrame {
            levels: Arc::from(vec![0.5f32; 16]),
            active: true,
            source: status::VisualizerSource::Cava,
        }));
        extras.volume_percent = Some(45);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &extras);
        assert!(scene.texts.iter().any(|text| text.text == "Vol 45%"));
        // Existing player controls are still painted.
        assert!(scene.texts.iter().any(|text| text.text == "Song"));

        let players = vec![
            PlayerSummary {
                instance: "a".to_owned(),
                name: "A".to_owned(),
                status: Some(PlaybackState::Playing),
                ..PlayerSummary::default()
            },
            PlayerSummary {
                instance: "b".to_owned(),
                name: "B".to_owned(),
                ..PlayerSummary::default()
            },
        ];
        let extras = MediaDialogExtras::default().with_players(players);
        assert_eq!(extras.active_player_index(), Some(0));
    }

    #[test]
    fn header_text_clears_action_buttons_and_matches_button_size() {
        let look = LookConfig::default();
        let model = sample_model();
        let layout = media_dialog_layout(&model, &look);
        let (lyrics, queue) = player_page_buttons(&layout, &look);
        assert_eq!(lyrics.w, layout.close.w);
        assert_eq!(queue.w, layout.close.w);
        let leftmost = layout.close.x.min(lyrics.x).min(queue.x);
        assert!(layout.info_x + layout.header_w <= leftmost - look.dp(4.0) + 1e-3);
        assert!(queue.bottom() <= layout.cover.bottom() + 1e-3);

        let tiny = MediaDialogModel::new(
            220.0,
            360.0,
            Some(Rect {
                x: 80.0,
                y: 22.0,
                w: 80.0,
                h: 35.0,
            }),
            Some(sample_media()),
            None,
        );
        let compact = media_dialog_layout(&tiny, &look);
        let (c_lyrics, c_queue) = player_page_buttons(&compact, &look);
        for btn in [compact.close, c_lyrics, c_queue] {
            assert!(btn.right() <= compact.panel.right() + 1e-3);
            assert!(btn.x >= compact.cover.right() - 1e-3);
        }
    }

    #[test]
    fn source_chip_aligns_label_and_clears_swap_icon() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut media = sample_media();
        media.player = "Mixtapes".to_owned();
        let model = MediaDialogModel::new(
            1280.0,
            800.0,
            Some(Rect {
                x: 300.0,
                y: 22.0,
                w: 200.0,
                h: 35.0,
            }),
            Some(media),
            None,
        );
        let layout = media_dialog_layout(&model, &look);
        let players = vec![
            PlayerSummary {
                instance: "mixtapes".to_owned(),
                name: "Mixtapes".to_owned(),
                status: Some(PlaybackState::Playing),
                ..PlayerSummary::default()
            },
            PlayerSummary {
                instance: "vlc".to_owned(),
                name: "VLC".to_owned(),
                status: Some(PlaybackState::Paused),
                ..PlayerSummary::default()
            },
        ];
        let extras = MediaDialogExtras::default().with_players(players);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &extras);
        let label = scene
            .texts
            .iter()
            .find(|text| text.text == "Mixtapes")
            .expect("source label missing");
        let swap = scene
            .texts
            .iter()
            .find(|text| text.text == "swap_horiz")
            .expect("swap icon missing");
        let source_size = look.fs(12.0).max(9.5);
        let icon_size = look.dp(SOURCE_ICON_SIZE).max(10.0);
        let label_right = label.x + text_width_weighted(&label.text, source_size, 560);
        let swap_left = swap.x - icon_size * 0.5;
        assert!((label.x - layout.info_x).abs() < 0.5);
        assert!(label_right + look.dp(SOURCE_ICON_GAP) <= swap_left + 0.5);
        assert!(swap.x + icon_size * 0.5 <= layout.close.x - look.dp(4.0) + 0.5);

        let mut long_media = sample_media();
        long_media.player = "A very long media player name for testing truncation".to_owned();
        let long_model = MediaDialogModel::new(1280.0, 800.0, None, Some(long_media), None);
        let long_layout = media_dialog_layout(&long_model, &look);
        let long_scene = media_dialog_scene_with_extras(&long_model, &theme, &look, &extras);
        let long_swap = long_scene
            .texts
            .iter()
            .find(|text| text.text == "swap_horiz")
            .expect("swap icon missing for long label");
        let long_label = long_scene
            .texts
            .iter()
            .find(|text| text.text.starts_with("A very long"))
            .expect("long label missing");
        assert!(long_label.text.ends_with('…'));
        assert!(long_swap.x + icon_size * 0.5 <= long_layout.close.x - look.dp(4.0) + 0.5);
    }

    #[test]
    fn viz_strip_bars_are_centered_dots_at_rest() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let area = Rect {
            x: 16.0,
            y: 120.0,
            w: 368.0,
            h: 24.0,
        };
        let idle = visualizer_centered_bar_rects(area, &[0.0; 24], 24, 5.0);
        assert_eq!(idle.len(), 24);
        assert!((idle[0].x - area.x).abs() < 1e-3);
        assert!((idle[23].right() - area.right()).abs() < 1e-3);
        for bar in &idle {
            assert!((bar.w - 5.0).abs() < 1e-3);
            assert!((bar.h - 5.0).abs() < 1e-3);
            assert!((bar.cy() - area.cy()).abs() < 1e-3);
        }
        let active = visualizer_centered_bar_rects(area, &[0.0, 0.5, 1.0, 0.25], 4, 5.0);
        assert_eq!(active.len(), 4);
        assert!(active.iter().all(|bar| (bar.cy() - area.cy()).abs() < 1e-3));
        assert!(
            active[2].h > active[1].h && active[1].h > active[3].h && active[3].h > active[0].h
        );

        let mut model = sample_model();
        model.show_viz_strip = true;
        let scene =
            media_dialog_scene_with_extras(&model, &theme, &look, &MediaDialogExtras::default());
        let strip = media_dialog_layout(&model, &look)
            .viz_strip
            .expect("viz_strip missing");
        let dot_count = scene
            .rects
            .iter()
            .filter(|rect| {
                let cy = rect.y + rect.h * 0.5;
                (cy - strip.cy()).abs() < 0.5
                    && (rect.w - look.dp(5.0)).abs() < 0.5
                    && (rect.fill[3] - 0.3).abs() < 0.05
            })
            .count();
        assert_eq!(dot_count, 24);
    }

    #[test]
    fn icon_buttons_carry_continuous_icon_fill_axis() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let scene =
            media_dialog_scene_with_extras(&model, &theme, &look, &MediaDialogExtras::default());
        let fill = |glyph: &str| {
            scene
                .texts
                .iter()
                .find(|text| text.text == glyph)
                .and_then(|text| text.icon_fill)
                .unwrap_or(-1.0)
        };
        // Static filled transport icons stay exact 1.0, outlined chrome 0.0.
        assert_eq!(fill("skip_previous"), 1.0);
        assert_eq!(fill("skip_next"), 1.0);
        assert_eq!(fill("close"), 0.0);
        assert_eq!(fill("lyrics"), 0.0);
        assert_eq!(fill("list"), 0.0);
        // Intermediate tween values reach the glyph's FILL axis without clamping.
        let mut test_scene = Scene::new([0.0; 4]);
        draw_icon_button(
            &mut test_scene,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 40.0,
                h: 40.0,
            },
            "repeat",
            20.0,
            [1.0; 4],
            &theme,
            false,
            false,
            0.35,
        );
        let icon = test_scene.texts.last().unwrap();
        assert_eq!(icon.text, "repeat");
        assert!((icon.icon_fill.unwrap() - 0.35).abs() < 1e-6);
        assert!(!icon.symbol_filled);
    }

    #[test]
    fn press_ripple_is_baked_into_parent_button() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let layout = media_dialog_layout(&model, &look);

        // No ripple by default.
        let scene =
            media_dialog_scene_with_extras(&model, &theme, &look, &MediaDialogExtras::default());
        assert!(scene
            .rects
            .iter()
            .all(|r| !matches!(r.mask, glint::render::RectMask::Circle { .. })));

        // Play press: ripple rect sits on the play button, mask centred on
        // the local press point.
        let mut extras = MediaDialogExtras::default();
        extras.start_ripple(
            MediaRippleHit::Action(MediaDialogAction::PlayPause),
            (12.0, 9.0),
            false,
            1.0,
        );
        assert!(extras.ripple_active());
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &extras);
        let ripple = scene
            .rects
            .iter()
            .find(|r| matches!(r.mask, glint::render::RectMask::Circle { center, .. } if center == (12.0, 9.0)))
            .expect("baked play ripple");
        assert!(
            (ripple.x - layout.play.x).abs() < 61.0 && ripple.w <= layout.play.w + 1.0,
            "ripple rect {ripple:?} must lie on the play button {layout:?}",
        );
        assert!((ripple.y - layout.play.y).abs() < 61.0);

        // The tween advances in real time and clears; reduced snaps it off.
        assert!(extras.advance_ripple(0.05, false));
        assert!(extras.ripple_active());
        assert!(!extras.advance_ripple(0.05, true));
        assert!(!extras.ripple_active());
        extras.start_ripple(
            MediaRippleHit::Action(MediaDialogAction::Close),
            (3.0, 3.0),
            true,
            1.0,
        );
        assert!(
            !extras.ripple_active(),
            "reduced press must not start a ripple"
        );
    }

    #[test]
    fn extra_buttons_render_hover_and_pressed_state_layers() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let layout = media_dialog_layout(&model, &look);
        let (lyrics, queue) = player_page_buttons(&layout, &look);

        let mut hover_lyrics = MediaDialogExtras::default();
        hover_lyrics.hover_extra = Some(MediaDialogExtraAction::OpenLyrics);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &hover_lyrics);
        assert!(scene.rects.iter().any(|rect| {
            (rect.x - lyrics.x).abs() < 0.5
                && (rect.y - lyrics.y).abs() < 0.5
                && (rect.fill[3] - STATE_HOVER).abs() < 1e-4
        }));

        let mut press_queue = MediaDialogExtras::default();
        press_queue.pressed_extra = Some(MediaDialogExtraAction::OpenQueue);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &press_queue);
        assert!(scene.rects.iter().any(|rect| {
            (rect.x - queue.x).abs() < 0.5
                && (rect.y - queue.y).abs() < 0.5
                && (rect.fill[3] - STATE_PRESSED).abs() < 1e-4
        }));

        let mut single_hover = MediaDialogExtras::default();
        single_hover.hover_extra = Some(MediaDialogExtraAction::CyclePlayer);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &single_hover);
        assert!(!scene.rects.iter().any(|rect| {
            (rect.y - layout.source_chip.y).abs() < 0.5 && (rect.fill[3] - STATE_HOVER).abs() < 1e-4
        }));

        let players = vec![
            PlayerSummary {
                instance: "a".to_owned(),
                name: "A".to_owned(),
                status: Some(PlaybackState::Playing),
                ..PlayerSummary::default()
            },
            PlayerSummary {
                instance: "b".to_owned(),
                name: "B".to_owned(),
                status: Some(PlaybackState::Paused),
                ..PlayerSummary::default()
            },
        ];
        let multi_hover = single_hover.with_players(players);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &multi_hover);
        assert!(scene.rects.iter().any(|rect| {
            (rect.y - layout.source_chip.y).abs() < 0.5 && (rect.fill[3] - STATE_HOVER).abs() < 1e-4
        }));
    }

    #[test]
    fn shuffle_and_repeat_honour_capabilities_state_and_hit_testing() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let layout = media_dialog_layout(&model, &look);
        assert!(layout.shuffle.right() <= layout.previous.x - look.dp(2.0) + 1e-3);
        assert!(layout.repeat.x >= layout.next.right() + look.dp(2.0) - 1e-3);
        assert!(layout.volume_slider.right() <= layout.close.x - look.dp(6.0) + 1e-3);

        // Unsupported capabilities stay hidden and non-interactive.
        let mut unsupported = MediaControls::pending();
        unsupported.shuffle = None;
        unsupported.loop_status = None;
        unsupported.volume = None;
        unsupported.loaded = true;
        let scene_none = media_dialog_scene_with_extras(
            &model,
            &theme,
            &look,
            &MediaDialogExtras::default().with_controls(unsupported.clone()),
        );
        assert!(!scene_none.texts.iter().any(|t| t.text == "shuffle"));
        assert!(!scene_none
            .texts
            .iter()
            .any(|t| t.text == "repeat" || t.text == "repeat_one"));
        assert_eq!(
            hit_media_dialog_with_controls(
                &layout,
                &unsupported,
                &look,
                layout.shuffle.cx(),
                layout.shuffle.cy()
            ),
            MediaDialogAction::Noop
        );
        assert_eq!(
            hit_media_dialog_with_controls(
                &layout,
                &unsupported,
                &look,
                layout.repeat.cx(),
                layout.repeat.cy()
            ),
            MediaDialogAction::Noop
        );

        // Full controls: shuffle on, repeat track -> repeat_one filled + accent tint.
        let full = MediaControls {
            identity: Some("Spotify Desktop".to_owned()),
            can_control: true,
            can_play: true,
            can_pause: true,
            can_go_next: true,
            can_go_previous: true,
            can_seek: true,
            can_raise: true,
            volume: Some(0.65),
            shuffle: Some(true),
            loop_status: Some(LoopStatus::Track),
            loaded: true,
        };
        let scene_full = media_dialog_scene_with_extras(
            &model,
            &theme,
            &look,
            &MediaDialogExtras::default().with_controls(full.clone()),
        );
        let shuffle = scene_full
            .texts
            .iter()
            .find(|t| t.text == "shuffle")
            .expect("shuffle missing");
        let repeat = scene_full
            .texts
            .iter()
            .find(|t| t.text == "repeat_one")
            .expect("repeat_one missing");
        assert_eq!(shuffle.icon_fill, Some(1.0));
        assert_eq!(repeat.icon_fill, Some(1.0));
        assert!((shuffle.color[0] - rgba(theme.primary, 1.0)[0]).abs() < 1e-4);
        assert!((repeat.color[0] - rgba(theme.primary, 1.0)[0]).abs() < 1e-4);
        assert!(scene_full.texts.iter().any(|t| t.text == "Spotify Desktop"));
        assert!(scene_full.texts.iter().any(|t| t.text == "volume_up"));
        assert_eq!(
            hit_media_dialog_with_controls(
                &layout,
                &full,
                &look,
                layout.shuffle.cx(),
                layout.shuffle.cy()
            ),
            MediaDialogAction::Shuffle
        );
        assert_eq!(
            hit_media_dialog_with_controls(
                &layout,
                &full,
                &look,
                layout.repeat.cx(),
                layout.repeat.cy()
            ),
            MediaDialogAction::Repeat
        );
        assert_eq!(
            hit_media_dialog_with_controls(
                &layout,
                &full,
                &look,
                layout.volume_mute.cx(),
                layout.volume_mute.cy()
            ),
            MediaDialogAction::VolumeMute
        );

        // Read-only player keeps supported icons visible but dimmed and inert.
        let mut ro = full;
        ro.can_control = false;
        let scene_ro = media_dialog_scene_with_extras(
            &model,
            &theme,
            &look,
            &MediaDialogExtras::default().with_controls(ro.clone()),
        );
        let ro_shuffle = scene_ro.texts.iter().find(|t| t.text == "shuffle").unwrap();
        assert!((ro_shuffle.color[3] - 0.38).abs() < 1e-3);
        assert_eq!(
            hit_media_dialog_with_controls(
                &layout,
                &ro,
                &look,
                layout.shuffle.cx(),
                layout.shuffle.cy()
            ),
            MediaDialogAction::Noop
        );
        assert_eq!(
            hit_media_dialog_with_controls(
                &layout,
                &ro,
                &look,
                layout.repeat.cx(),
                layout.repeat.cy()
            ),
            MediaDialogAction::Noop
        );
        assert_eq!(
            hit_media_dialog_with_controls(
                &layout,
                &ro,
                &look,
                layout.volume_mute.cx(),
                layout.volume_mute.cy()
            ),
            MediaDialogAction::Noop
        );

        // Active shuffle/repeat show a tonal pill container so state reads on muted palettes.
        assert!(scene_full.rects.iter().any(|r| {
            (r.x - layout.shuffle.x).abs() < 0.5
                && (r.y - layout.shuffle.y).abs() < 0.5
                && (r.fill[3] - 0.16).abs() < 1e-3
        }));
        assert!(scene_full.rects.iter().any(|r| {
            (r.x - layout.repeat.x).abs() < 0.5
                && (r.y - layout.repeat.y).abs() < 0.5
                && (r.fill[3] - 0.16).abs() < 1e-3
        }));

        // Cover hover darkens the cover image in-shader and draws open_in_new.
        let mut hover_cover = model.clone();
        hover_cover.art = Some(Arc::new(
            IconAsset::from_premultiplied_rgba(2, 2, vec![255; 16]).unwrap(),
        ));
        hover_cover.hover = Some(MediaDialogAction::Cover);
        let cover_scene = media_dialog_scene_with_extras(
            &hover_cover,
            &theme,
            &look,
            &MediaDialogExtras::default().with_controls(MediaControls {
                can_raise: true,
                can_control: true,
                can_play: true,
                loaded: true,
                ..MediaControls::default()
            }),
        );
        assert!(cover_scene.texts.iter().any(|t| t.text == "open_in_new"));
        assert!(!cover_scene.images.is_empty());
    }

    #[test]
    fn remaining_time_and_icon_button_anim_match_lucid() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let scene = media_dialog_scene_with_extras(
            &model,
            &theme,
            &look,
            &MediaDialogExtras::default().with_show_remaining(true),
        );
        assert!(scene.texts.iter().any(|t| t.text == "-1:55"));

        let mut anim = MediaDialogAnim::new(true);
        let controls = MediaControls {
            can_control: true,
            can_play: true,
            can_pause: true,
            can_go_next: true,
            can_go_previous: true,
            can_seek: true,
            shuffle: Some(true),
            loop_status: Some(LoopStatus::Playlist),
            volume: Some(0.5),
            loaded: true,
            ..MediaControls::default()
        };
        anim.sync_controls(
            &controls,
            Some(MediaDialogAction::Shuffle),
            Some(MediaDialogAction::Shuffle),
            None,
            None,
            false,
            Some((0.5, false)),
            &look,
            false,
        );
        assert!(anim.is_animating());
        for _ in 0..8 {
            anim.advance(0.025);
        }
        assert!(anim.shuffle.fill > 0.2 && anim.shuffle.fill <= 1.0);
        assert!(anim.shuffle.radius_t > 0.3);
        assert!(anim.shuffle.icon_scale < 1.0);
        assert!(anim.shuffle.jelly_stretch.abs() > 0.001);
        for _ in 0..40 {
            anim.advance(0.025);
        }
        assert!((anim.shuffle.fill - 1.0).abs() < 1e-4);
        assert!((anim.repeat.fill - 1.0).abs() < 1e-4);
        assert!((anim.shuffle.icon_scale - 0.92).abs() < 1e-3);

        // Reduced motion snaps immediately with zero jelly.
        anim.sync_controls(
            &controls,
            None,
            None,
            None,
            None,
            false,
            Some((0.8, true)),
            &look,
            true,
        );
        assert_eq!(anim.shuffle.jelly_stretch, 0.0);
        assert!((anim.seek_progress - 0.8).abs() < 1e-4);
    }

    #[test]
    fn lyrics_geometry_wraps_lines_and_anchors_current_line() {
        let look = LookConfig::default();
        let area = Rect {
            x: 10.0,
            y: 20.0,
            w: 220.0,
            h: 180.0,
        };
        let mut state = LyricsState::new(parse_lrc(
            "[00:01.00]Intro\n[00:02.00]This is a very long lyric line that has to wrap across several rows inside the media dialog body\n[00:06.00]After\n",
        ));
        state.update(2_500);
        assert_eq!(state.current_index, Some(1));
        let geometry = lyrics_view_geometry(area, &state, None, &look);
        let current = geometry
            .lines
            .iter()
            .find(|line| line.current)
            .expect("current lyric visible");
        assert_eq!(current.index, 1);
        assert!(
            current.rows.len() >= 2,
            "long line must wrap: {}",
            current.rows.len()
        );
        assert!(current.rect.h > geometry.line_height);
        assert!(geometry
            .lines
            .iter()
            .all(|line| line.rect.x >= area.x - 1e-3
                && line.rect.right() <= area.right() + 1e-3
                && line.rect.y >= area.y - 1e-3
                && line.rect.bottom() <= area.bottom() + 1e-3));
        for row in &current.rows {
            assert!(row
                .words
                .iter()
                .all(|word| word.rect.x >= area.x && word.rect.right() <= area.right() + 1.0));
            assert!(row.fade >= 0.0 && row.fade <= 1.0);
        }
        let anchor = area.y + area.h * 0.42;
        assert!((current.rect.cy() - anchor).abs() < geometry.line_height * 1.5);
        let target = lyrics_scroll_target(area, &state, None, &look);
        assert!((geometry.scroll - target).abs() < 1e-3);
        let shifted =
            lyrics_view_geometry_with_scroll(area, &state, None, Some(target + 20.0), &look);
        assert!((shifted.scroll - (target + 20.0)).abs() < 1e-3);
        let shifted_current = shifted
            .lines
            .iter()
            .find(|line| line.current)
            .expect("current lyric still visible");
        assert!(shifted_current.rect.cy() < current.rect.cy() - 5.0);

        let model = sample_model();
        let layout = media_dialog_layout(&model, &look);
        let body = page_body_rect(&layout, &look);
        assert_eq!(
            lyrics_scroll_target_for(&model, &state, 0, &look),
            lyrics_scroll_target(body, &state, None, &look)
        );
    }

    #[test]
    fn lyrics_layout_handles_background_duet_and_interludes() {
        let look = LookConfig::default();
        let area = Rect {
            x: 0.0,
            y: 0.0,
            w: 360.0,
            h: 420.0,
        };
        let lyrics = Lyrics {
            lines: vec![
                LyricLine {
                    start_ms: 0,
                    end_ms: 2_000,
                    text: "Lead line".to_owned(),
                    bg_text: Some("ooh ooh".to_owned()),
                    bg_words: vec![
                        LyricWord {
                            start_ms: 500,
                            end_ms: 1_200,
                            text: "ooh".to_owned(),
                            space_after: true,
                        },
                        LyricWord {
                            start_ms: 1_200,
                            end_ms: 1_900,
                            text: "ooh".to_owned(),
                            space_after: false,
                        },
                    ],
                    ..LyricLine::default()
                },
                LyricLine {
                    start_ms: 2_000,
                    end_ms: 4_000,
                    text: "Answer".to_owned(),
                    opposite_voice: true,
                    ..LyricLine::default()
                },
                LyricLine {
                    start_ms: 2_000,
                    end_ms: 4_000,
                    text: "Together".to_owned(),
                    ..LyricLine::default()
                },
                LyricLine {
                    start_ms: 10_000,
                    end_ms: 12_000,
                    text: "Later".to_owned(),
                    ..LyricLine::default()
                },
            ],
            synced: true,
            instrumental: false,
            source: None,
        };
        let mut state = LyricsState::new(lyrics);
        state.update(1_000);
        let geometry = lyrics_view_geometry(area, &state, None, &look);
        let lead = geometry.lines.iter().find(|line| line.index == 0).unwrap();
        assert!(lead.current);
        assert!(!lead.sub_rows.is_empty());
        assert_eq!(lead.sub_rows[0].words[0].text, "ooh");
        let answer = geometry.lines.iter().find(|line| line.index == 1).unwrap();
        assert!(answer.opposite_voice);
        assert!(answer.rows[0].words[0].rect.x > lead.rows[0].words[0].rect.x);
        assert_eq!(geometry.interludes.len(), 1);
        assert!(!geometry.interludes[0].current);

        state.update(5_000);
        let geometry = lyrics_view_geometry(area, &state, None, &look);
        assert!(geometry.interludes[0].current);
        assert!(geometry.lines.iter().all(|line| !line.current));

        state.update(2_500);
        let geometry = lyrics_view_geometry(area, &state, None, &look);
        assert!(
            geometry
                .lines
                .iter()
                .find(|line| line.index == 1)
                .unwrap()
                .current
        );
        assert!(
            geometry
                .lines
                .iter()
                .find(|line| line.index == 2)
                .unwrap()
                .current
        );
    }

    #[test]
    fn lyrics_paint_uses_karaoke_word_fill_and_hover_pill() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let mut state = LyricsState::new(Lyrics {
            lines: vec![
                LyricLine {
                    start_ms: 1_000,
                    end_ms: 5_000,
                    text: "Hello world".to_owned(),
                    words: vec![
                        LyricWord {
                            start_ms: 1_000,
                            end_ms: 3_000,
                            text: "Hello".to_owned(),
                            space_after: true,
                        },
                        LyricWord {
                            start_ms: 3_000,
                            end_ms: 5_000,
                            text: "world".to_owned(),
                            space_after: true,
                        },
                    ],
                    ..LyricLine::default()
                },
                LyricLine {
                    start_ms: 5_000,
                    end_ms: 7_000,
                    text: "Later line".to_owned(),
                    words: Vec::new(),
                    ..LyricLine::default()
                },
            ],
            synced: true,
            instrumental: false,
            source: None,
        });
        state.update(2_000);
        let extras = MediaDialogExtras::default()
            .with_page(MediaDialogPage::Lyrics)
            .with_lyrics(state);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &extras);
        let hello: Vec<_> = scene
            .texts
            .iter()
            .filter(|text| text.text == "Hello")
            .collect();
        assert_eq!(hello.len(), 2, "base plus bright karaoke layer");
        let bright = hello
            .iter()
            .find(|text| text.color[3] > 0.9)
            .expect("bright karaoke layer");
        assert!(
            bright.fade_right.is_some(),
            "mid-word karaoke masks the right edge"
        );
        let glow = bright
            .glow
            .expect("held word glows through the libglint glow shader");
        assert!(glow.radius > 0.0 && glow.intensity > 0.0);
        let dim = hello
            .iter()
            .find(|text| text.color[3] < 0.7)
            .expect("unsung base layer");
        assert!(dim.fade_right.is_none());
        let world: Vec<_> = scene
            .texts
            .iter()
            .filter(|text| text.text == "world")
            .collect();
        assert_eq!(world.len(), 1, "unsung word only paints its base");
        assert!(world[0].color[3] < 0.7);
        let later: Vec<_> = scene
            .texts
            .iter()
            .filter(|text| text.text == "Later")
            .collect();
        assert_eq!(later.len(), 1);
        assert!(later[0].color[3] < 0.5);

        let base_rects = scene.rects.len();
        let mut hovered = extras.clone();
        hovered.hover_extra = Some(MediaDialogExtraAction::SeekLyricMs(5_000));
        let hover_scene = media_dialog_scene_with_extras(&model, &theme, &look, &hovered);
        assert!(
            hover_scene.rects.len() > base_rects,
            "hovered line gets a highlight pill"
        );
        assert!(hover_scene
            .rects
            .iter()
            .any(|rect| (rect.fill[3] - 0.055).abs() < 0.01));
    }

    #[test]
    fn lyrics_without_word_timings_paint_whole_line_not_karaoke() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let mut state = LyricsState::new(Lyrics {
            lines: vec![LyricLine {
                start_ms: 1_000,
                end_ms: 5_000,
                text: "Hello world again".to_owned(),
                words: Vec::new(),
                ..LyricLine::default()
            }],
            synced: true,
            instrumental: false,
            source: None,
        });
        state.update(3_000);
        let extras = MediaDialogExtras::default()
            .with_page(MediaDialogPage::Lyrics)
            .with_lyrics(state);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &extras);
        for word in ["Hello", "world", "again"] {
            let items: Vec<_> = scene
                .texts
                .iter()
                .filter(|text| text.text == word)
                .collect();
            assert_eq!(items.len(), 1, "{word} paints once (no sweep layers)");
            assert!(items[0].color[3] > 0.9, "{word} current line reads bright");
            assert!(items[0].fade_right.is_none(), "{word} has no karaoke mask");
            assert!(items[0].glow.is_none(), "{word} has no word glow");
        }
    }

    #[test]
    fn lyrics_scene_uses_cover_art_palette() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let mut state = LyricsState::new(parse_lrc("[00:01.00]Line one\n"));
        state.update(1_100);
        let extras = MediaDialogExtras::default()
            .with_page(MediaDialogPage::Lyrics)
            .with_lyrics(state);
        let base = media_dialog_scene_with_extras(&model, &theme, &look, &extras);
        let mut tinted = model.clone();
        tinted.art_palette = Some(bwliss_shell::media_art::media_palette(
            &theme,
            [30, 60, 220],
        ));
        let scene = media_dialog_scene_with_extras(&tinted, &theme, &look, &extras);
        assert_ne!(base.rects[0].fill, scene.rects[0].fill);
    }

    #[test]
    fn lyrics_empty_and_instrumental_states_are_centred() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let layout = media_dialog_layout(&model, &look);
        let body = page_body_rect(&layout, &look);
        let extras = MediaDialogExtras::default().with_page(MediaDialogPage::Lyrics);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &extras);
        let label = scene
            .texts
            .iter()
            .find(|text| text.text == "No lyrics found")
            .expect("empty label");
        assert_eq!(label.anchor, TextAnchor::Center);
        assert!((label.x - body.cx()).abs() < 1.0);

        let instrumental = LyricsState::new(Lyrics {
            lines: Vec::new(),
            synced: false,
            instrumental: true,
            source: None,
        });
        let extras = MediaDialogExtras::default()
            .with_page(MediaDialogPage::Lyrics)
            .with_lyrics(instrumental);
        let scene = media_dialog_scene_with_extras(&model, &theme, &look, &extras);
        let label = scene
            .texts
            .iter()
            .find(|text| text.text == "Instrumental")
            .expect("instrumental label");
        assert_eq!(label.anchor, TextAnchor::Center);
        assert!(scene.texts.iter().any(|text| text.text == "graphic_eq"));
    }

    #[test]
    fn lyrics_scroll_spring_snaps_then_glides() {
        let look = LookConfig::default();
        let mut anim = MediaDialogAnim::new(true);
        anim.sync_lyrics_scroll(120.0, false, &look);
        assert_eq!(anim.lyrics_scroll, 120.0);
        anim.sync_lyrics_scroll(260.0, false, &look);
        assert!((anim.lyrics_scroll - 120.0).abs() < 1e-3);
        assert!(anim.is_animating());
        assert!(anim.advance(0.016));
        assert!(anim.lyrics_scroll > 120.0 && anim.lyrics_scroll < 260.0);
        let mut steps = 0;
        let mut max_scroll = anim.lyrics_scroll;
        while anim.is_animating() && steps < 400 {
            anim.advance(0.016);
            max_scroll = max_scroll.max(anim.lyrics_scroll);
            steps += 1;
        }
        assert!(!anim.is_animating(), "spring must settle");
        assert!((anim.lyrics_scroll - 260.0).abs() < 0.5);
        assert!(
            max_scroll <= 260.5,
            "lyrics scroll must not bounce past its target: {max_scroll}"
        );
        anim.sync_lyrics_scroll(50.0, true, &look);
        assert_eq!(anim.lyrics_scroll, 50.0);
        assert!(!anim.is_animating());
    }

    #[test]
    fn plain_lyrics_scroll_target_clamps_to_content() {
        let look = LookConfig::default();
        let area = Rect {
            x: 0.0,
            y: 0.0,
            w: 240.0,
            h: 200.0,
        };
        let mut short = LyricsState::new(parse_lrc("one\ntwo\nthree\n"));
        short.update(0);
        assert_eq!(lyrics_scroll_target(area, &short, Some(2), &look), 0.0);
        let many: String = (0..30).map(|index| format!("line {index}\n")).collect();
        let mut long = LyricsState::new(parse_lrc(&many));
        long.update(0);
        let target = lyrics_scroll_target(area, &long, Some(2), &look);
        assert!(target > 0.0);
        let last = lyrics_scroll_target(area, &long, Some(99), &look);
        let geometry = lyrics_view_geometry_with_scroll(area, &long, Some(99), Some(last), &look);
        let last_line = geometry.lines.last().expect("visible lines");
        assert!(last_line.rect.bottom() <= area.bottom() + 0.5);
        assert!(geometry.lines[0].index > 0);
    }
}
