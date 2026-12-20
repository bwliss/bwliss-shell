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
    extract_embedded_lyrics, load_lyrics, lyrics_scroll_start, parse_lrc, LyricLine, LyricWord,
    Lyrics, LyricsState,
};
#[allow(unused_imports)]
pub use bwliss_shell::status::{
    shared_visualizer, wheel_seek_step, wheel_volume_step, MediaWheelAccumulator,
    MediaWheelRegion, PlayerSummary, PlayerSwitcher, QueueEntry, QueueModel, SharedVisualizer,
    VisualizerFrame, WheelCommand,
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
const TEXT_CHAR_WIDTH: f32 = 0.56;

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

fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * TEXT_CHAR_WIDTH
}

/// Keeps single-line labels inside their column, ending with an ellipsis.
fn capped_text(text: &str, max_width: f32, size: f32) -> String {
    if max_width <= 0.0 || text.is_empty() {
        return String::new();
    }
    if text_width(text, size) <= max_width {
        return text.to_owned();
    }
    let char_w = (size * TEXT_CHAR_WIDTH).max(1.0);
    let max_chars = ((max_width / char_w).floor() as usize).max(1);
    if max_chars == 1 {
        return "…".to_owned();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// Formats milliseconds as Lucid's `m:ss`.
pub fn format_time_ms(ms: u64) -> String {
    let secs = ms / 1000;
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn display_fields(media: Option<&MediaStatus>) -> (String, String, String) {
    match media {
        Some(media) => {
            let title = media.title.trim();
            let title = if title.is_empty() { "Unknown" } else { title };
            let artist = media.artist.trim();
            let player = media.player.trim();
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
    fn layout_anchors_below_pill_and_stays_on_screen() {
        let look = LookConfig::default();
        let model = sample_model();
        let layout = media_dialog_layout(&model, &look);
        assert!((layout.panel.cx() - 400.0).abs() <= 1.0);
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

        let mut compact = look.clone();
        compact.bar.style = "island".to_owned();
        assert!(full_bar_media_play_rect(pill, &compact).is_none());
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
        assert!(geometry
            .lines
            .iter()
            .all(|line| line.rect.y >= area.y - 1e-3 && line.rect.bottom() <= area.bottom() + 1e-3));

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
        assert!(scene.texts.iter().any(|text| text.text == "Line two"));
        let layout_now = media_dialog_layout(&model, &look);
        let back = back_button_rect(&layout_now, &look);
        assert_eq!(
            hit_media_dialog_extras(&layout, &extras, &look, back.cx(), back.cy()),
            MediaDialogExtraAction::Back
        );
        let body = page_body_rect(&layout, &look);
        let geometry = lyrics_view_geometry(
            body,
            extras.lyrics.as_ref().unwrap(),
            None,
            &look,
        );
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
        assert!(scene.texts.iter().any(|text| text.text.contains("Second track")));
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
            hit_media_dialog_extras(
                &layout,
                &extras,
                &look,
                player_row.cx(),
                player_row.cy()
            ),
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
}
