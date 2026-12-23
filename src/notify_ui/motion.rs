//! Notification pill entry geometry and timing.
// SPDX-License-Identifier: LicenseRef-Unknown

use bwliss_shell::look::LookConfig;

use crate::render::paint::cubic_bezier_ease;
use crate::render::Scene;

use super::HitBox;

pub(super) fn entry_frame(
    settled: &Scene,
    anchor: HitBox,
    shade: bool,
    elapsed_ms: f32,
    look: &LookConfig,
) -> Option<Scene> {
    let face = settled.rects.first()?;
    // The dynamic Control Centre morph: 360ms entry with a slight
    // overshoot past the settled rect, content fading in behind a
    // short delay (popups fade immediately).
    let morph_ms = look.bar_ms(360.0);
    let delay_ms = if shade { look.bar_ms(70.0) } else { 0.0 };
    let fade_ms = look.bar_ms(180.0);
    if elapsed_ms >= morph_ms.max(delay_ms + fade_ms) {
        return None;
    }

    let morph = cubic_bezier_ease(fraction(elapsed_ms, morph_ms), 0.05, 0.7, 0.1, 1.12).max(0.0);
    let opacity = 1.0 - (1.0 - fraction(elapsed_ms - delay_ms, fade_ms)).powi(3);
    let mix = |from, to| from + (to - from) * morph;
    let w = mix(anchor.w, face.w);
    let h = mix(anchor.h, face.h);
    let x = mix(anchor.x + anchor.w, face.x + face.w) - w;
    let y = mix(anchor.y, face.y);
    let radius = mix(anchor.h * 0.5, face.radii[0]);

    let mut frame = Scene::new(settled.clear);
    if let Some((width, ink)) = face.border {
        frame.outlined_round_rect(x, y, w, h, radius, width, face.fill, ink);
    } else {
        frame.round_rect(x, y, w, h, radius, face.fill);
    }
    if opacity > 0.0 {
        let mut content = settled.clone();
        content.rects.remove(0);
        frame.append_transformed(&content, (0.0, 0.0), opacity);
    }
    // Clip to the morphing rect for the whole flight, overshoot
    // included, so unscaled content never spills past the panel.
    frame.clip = Some([x, y, w, h]);
    Some(frame)
}

/// Close animation: blurred emphasized-accel shrink back toward the bar pill.
/// Returns `None` once the exit timeline has finished.
pub(super) fn exit_frame(
    settled: &Scene,
    anchor: HitBox,
    shade: bool,
    elapsed_ms: f32,
    look: &LookConfig,
) -> Option<Scene> {
    let face = settled.rects.first()?;
    let duration_ms = look.bar_ms(200.0);
    if elapsed_ms >= duration_ms {
        return None;
    }
    let t = fraction(elapsed_ms.max(0.0), duration_ms);
    let accel = cubic_bezier_ease(t, 0.3, 0.0, 0.8, 0.15);
    let mix = |from: f32, to: f32| from + (to - from) * accel;
    let w = mix(face.w, anchor.w);
    let h = mix(face.h, anchor.h);
    let x = mix(face.x + face.w, anchor.x + anchor.w) - w;
    let y = mix(face.y, anchor.y);
    let radius = mix(face.radii[0], anchor.h * 0.5);
    let alpha = (1.0 - accel).powf(1.4);

    let mut frame = Scene::new(settled.clear);
    if let Some((width, ink)) = face.border {
        frame.outlined_round_rect(x, y, w, h, radius, width, face.fill, ink);
    } else {
        frame.round_rect(x, y, w, h, radius, face.fill);
    }
    if alpha > 0.0 {
        let mut content = settled.clone();
        if !content.rects.is_empty() {
            content.rects.remove(0);
        }
        frame.append_transformed(&content, (0.0, 0.0), alpha);
    }
    // Shade exit clips content to the shrinking panel, like the
    // shared panel morphs; popup stacks keep their full-card fade.
    if shade {
        frame.clip = Some([x, y, w, h]);
    }
    let blur = look.dp(16.0) * accel;
    if blur > 0.05 {
        frame = frame.blurred(blur);
    }
    Some(frame)
}

fn fraction(elapsed: f32, duration: f32) -> f32 {
    if duration <= 0.0 {
        return if elapsed >= 0.0 { 1.0 } else { 0.0 };
    }
    (elapsed / duration).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::FontFamily;

    #[test]
    fn shade_starts_at_the_pill_and_holds_content_until_its_delay() {
        let look = LookConfig::default();
        let mut settled = Scene::default();
        settled.round_rect(500.0, 40.0, 380.0, 200.0, 24.0, [1.0; 4]);
        settled.text(
            520.0,
            60.0,
            "Notifications",
            16.0,
            600,
            [1.0; 4],
            FontFamily::Sans,
        );
        let anchor = HitBox {
            x: 810.0,
            y: 4.0,
            w: 30.0,
            h: 28.0,
        };

        let start = entry_frame(&settled, anchor, true, 0.0, &look).unwrap();
        assert_eq!(start.clip, Some([810.0, 4.0, 30.0, 28.0]));
        assert_eq!(start.rects.len(), 1);
        assert!(start.texts.is_empty());
        let delayed = entry_frame(&settled, anchor, true, look.bar_ms(70.0), &look).unwrap();
        assert!(delayed.texts.is_empty());
        let entering = entry_frame(&settled, anchor, true, look.bar_ms(120.0), &look).unwrap();
        assert!(entering.texts[0].color[3] > 0.0 && entering.texts[0].color[3] < 1.0);
        assert!(entry_frame(&settled, anchor, true, 2_000.0, &look).is_none());
    }

    #[test]
    fn exit_morphs_back_towards_the_pill_and_finishes() {
        let look = LookConfig::default();
        let mut settled = Scene::default();
        settled.round_rect(500.0, 40.0, 380.0, 200.0, 24.0, [1.0; 4]);
        let anchor = HitBox {
            x: 810.0,
            y: 4.0,
            w: 30.0,
            h: 28.0,
        };
        let start = exit_frame(&settled, anchor, true, 0.0, &look).unwrap();
        assert_eq!(start.rects.len(), 1);
        assert!((start.rects[0].w - 380.0).abs() < 0.01);
        let mid = exit_frame(&settled, anchor, true, look.bar_ms(110.0), &look);
        assert!(mid.is_some());
        assert!(exit_frame(&settled, anchor, true, 2_000.0, &look).is_none());
    }
}
