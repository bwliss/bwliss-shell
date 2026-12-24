// SPDX-License-Identifier: LicenseRef-Unknown
//! Notification center transition based on the shared bar panel geometry.

use std::time::Instant;

use bwliss_shell::look::LookConfig;

use crate::render::{Rect, Scene};
use crate::wayland::{paint_panel_rect_morph, panel_rect_morph, PanelRectMorph};

use super::HitBox;

#[derive(Clone, Default)]
pub struct ShadeMotion {
    direction: Option<bool>,
    started: Option<Instant>,
    visible: Option<PanelRectMorph>,
    interrupted: Option<PanelRectMorph>,
}

impl ShadeMotion {
    /// A retained sample lets closing during entry, or reopening during exit,
    /// start at the geometry and opacity that were actually presented.
    pub fn frame(
        &mut self,
        scene: &Scene,
        anchor: HitBox,
        closing: bool,
        now: Instant,
        look: &LookConfig,
        reduced: bool,
    ) -> (Option<(Scene, PanelRectMorph)>, bool) {
        let Some(surface) = scene.rects.first() else {
            return (None, closing);
        };
        let face = Rect::new(surface.x, surface.y, surface.w, surface.h);
        let anchor = Rect::new(anchor.x, anchor.y, anchor.w, anchor.h);
        if self.direction != Some(closing) {
            self.interrupted = self.visible.filter(|frame| frame.animating);
            self.direction = Some(closing);
            self.started = Some(now);
        }
        let start = self.started.unwrap_or(now);
        let radius = surface.radii[0];
        let sample = |time| {
            panel_rect_morph(
                face,
                radius,
                Some(anchor),
                start,
                closing.then_some(start),
                time,
                look,
                reduced,
                false,
            )
        };
        let mut morph = sample(now);
        if let Some(from) = self.interrupted.filter(|_| morph.animating) {
            let (destination, radius, progress) = if closing {
                (anchor, (anchor.h * 0.5).min(radius), 1.0 - morph.openness)
            } else {
                (face, radius, morph.openness)
            };
            let mix = |start: f32, end: f32| start + (end - start) * progress;
            let w = mix(from.rect.w, destination.w);
            morph.rect = Rect::new(
                mix(from.rect.right(), destination.right()) - w,
                mix(from.rect.y, destination.y),
                w,
                mix(from.rect.h, destination.h),
            );
            morph.radius = mix(from.radius, radius);
            let max_blur = look.dp(16.0);
            if closing {
                morph.content_alpha *= from.content_alpha;
                morph.blur = mix(from.blur, max_blur);
            } else {
                morph.content_alpha += from.content_alpha * (1.0 - morph.content_alpha);
                morph.blur *= from.blur / max_blur.max(f32::EPSILON);
            }
        }
        self.visible = Some(morph);
        if !morph.animating {
            return (None, morph.done);
        }
        let (frame, blur, _, _) = paint_panel_rect_morph(scene.clone(), face, morph);
        (Some((frame.blurred(blur), morph)), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn interrupted_shade_reuses_visible_geometry_in_both_directions() {
        let look = LookConfig::default();
        let mut scene = Scene::default();
        scene.round_rect(500.0, 40.0, 380.0, 200.0, 24.0, [1.0; 4]);
        let anchor = HitBox {
            x: 810.0,
            y: 4.0,
            w: 30.0,
            h: 28.0,
        };
        let mut motion = ShadeMotion::default();
        let now = Instant::now();
        let (start, _) = motion.frame(&scene, anchor, false, now, &look, false);
        assert_eq!(start.unwrap().0.clip, Some([810.0, 4.0, 30.0, 28.0]));
        let mid = now + Duration::from_millis(85);
        motion.frame(&scene, anchor, false, mid, &look, false);
        let entering = motion.visible.unwrap();
        motion.frame(&scene, anchor, true, mid, &look, false);
        let closing = motion.visible.unwrap();
        assert!((closing.rect.y - entering.rect.y).abs() < 0.001);
        assert!((closing.rect.w - entering.rect.w).abs() < 0.001);
        assert!((closing.content_alpha - entering.content_alpha).abs() < 0.001);

        let mid = mid + Duration::from_millis(35);
        motion.frame(&scene, anchor, true, mid, &look, false);
        let closing = motion.visible.unwrap();
        assert!(closing.rect.w < entering.rect.w);
        motion.frame(&scene, anchor, false, mid, &look, false);
        let opening = motion.visible.unwrap();
        assert!((opening.rect.h - closing.rect.h).abs() < 0.001);
        assert!((opening.blur - closing.blur).abs() < 0.001);
        assert!(motion.frame(&scene, anchor, true, mid, &look, true).1);
    }
}
