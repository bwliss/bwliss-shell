// SPDX-License-Identifier: LicenseRef-Unknown
//! Interactive calendar month state, scroll paging and today-shape motion.

use super::{cubic_bezier_ease, spatial_duration_secs, LookConfig, WidgetDrawList};
use bwliss_shell::widget_paint::{CalendarAction, CalendarTarget, CalendarView};

#[derive(Clone, Copy, Debug)]
struct CurveAnim {
    start: f32,
    end: f32,
    value: f32,
    elapsed: f32,
    active: bool,
}

impl CurveAnim {
    fn new(value: f32) -> Self {
        Self {
            start: value,
            end: value,
            value,
            elapsed: 0.0,
            active: false,
        }
    }

    fn restart(&mut self, from: f32, to: f32) {
        self.start = from;
        self.end = to;
        self.value = from;
        self.elapsed = 0.0;
        self.active = (to - from).abs() > 1e-4;
        if !self.active {
            self.value = to;
        }
    }

    fn retarget(&mut self, to: f32) {
        if (self.end - to).abs() <= 1e-4 {
            return;
        }
        self.start = self.value;
        self.end = to;
        self.elapsed = 0.0;
        self.active = true;
    }

    fn advance(&mut self, dt: f32, duration: f32, ease: impl FnOnce(f32) -> f32) -> bool {
        if !self.active {
            return false;
        }
        if duration <= 1e-5 {
            self.value = self.end;
            self.active = false;
            return true;
        }
        self.elapsed += dt.max(0.0);
        if self.elapsed >= duration {
            self.value = self.end;
            self.active = false;
        } else {
            let t = (self.elapsed / duration).clamp(0.0, 1.0);
            self.value = self.start + (self.end - self.start) * ease(t);
        }
        true
    }
}

pub struct CalendarInput {
    targets: Vec<CalendarTarget>,
    hovered: bool,
    hover_action: Option<CalendarAction>,
    pressed_action: Option<CalendarAction>,
    month_offset: i32,
    selected_day: Option<(i32, u8, u8)>,
    slide: CurveAnim,
    today_scale: CurveAnim,
    today_rotation: CurveAnim,
    wheel_accum: f64,
}

impl Default for CalendarInput {
    fn default() -> Self {
        Self {
            targets: Vec::new(),
            hovered: false,
            hover_action: None,
            pressed_action: None,
            month_offset: 0,
            selected_day: None,
            slide: CurveAnim::new(0.0),
            today_scale: CurveAnim::new(1.0),
            today_rotation: CurveAnim::new(0.0),
            wheel_accum: 0.0,
        }
    }
}

impl CalendarInput {
    pub fn animating(&self) -> bool {
        self.slide.active || self.today_scale.active || self.today_rotation.active
    }

    pub fn view(&self) -> CalendarView {
        CalendarView {
            month_offset: self.month_offset,
            slide_x: self.slide.value,
            slide_opacity: (1.0 - self.slide.value.abs() / 60.0).clamp(0.0, 1.0),
            hovered: self.hovered,
            hover_prev: self.hover_action == Some(CalendarAction::Prev),
            hover_next: self.hover_action == Some(CalendarAction::Next),
            hover_reset: self.hover_action == Some(CalendarAction::Reset),
            today_scale: self.today_scale.value,
            today_rotation: self.today_rotation.value,
            selected_day: self.selected_day,
        }
    }

    pub fn update_targets(&mut self, lists: &[&WidgetDrawList]) {
        self.targets = lists
            .iter()
            .flat_map(|list| list.calendar_targets.iter().copied())
            .collect();
    }

    pub fn regions(&self) -> Vec<[i32; 4]> {
        self.targets
            .iter()
            .filter(|t| t.action == CalendarAction::Card)
            .map(|t| {
                let b = t.bounds;
                let x = b.x.floor();
                let y = b.y.floor();
                [
                    x as i32,
                    y as i32,
                    ((b.x + b.w).ceil() - x) as i32,
                    ((b.y + b.h).ceil() - y) as i32,
                ]
            })
            .collect()
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.targets
            .iter()
            .any(|t| t.action == CalendarAction::Card && t.bounds.contains(x, y))
    }

    fn hit_at(&self, x: f32, y: f32) -> Option<CalendarAction> {
        self.targets
            .iter()
            .rev()
            .find(|t| t.action != CalendarAction::Card && t.bounds.contains(x, y))
            .map(|t| t.action)
    }

    pub fn motion(&mut self, x: f32, y: f32) -> bool {
        let hovered = self.contains(x, y);
        let action = if hovered { self.hit_at(x, y) } else { None };
        let changed = hovered != self.hovered || action != self.hover_action;
        self.hovered = hovered;
        self.hover_action = action;
        changed
    }

    pub fn leave(&mut self) -> bool {
        let changed = self.hovered || self.hover_action.is_some() || self.pressed_action.is_some();
        self.hovered = false;
        self.hover_action = None;
        self.pressed_action = None;
        self.wheel_accum = 0.0;
        changed
    }

    pub fn press(&mut self, x: f32, y: f32) -> bool {
        let moved = self.motion(x, y);
        let next = self.hover_action;
        let changed = moved || next != self.pressed_action;
        self.pressed_action = next;
        changed
    }

    pub fn release(&mut self, x: f32, y: f32, look: &LookConfig, reduced: bool) -> bool {
        let mut changed = self.motion(x, y);
        let Some(pressed) = self.pressed_action.take() else {
            return changed;
        };
        changed = true;
        if self.hover_action != Some(pressed) {
            return changed;
        }
        match pressed {
            CalendarAction::Prev => self.page(-1, look, reduced),
            CalendarAction::Next => self.page(1, look, reduced),
            CalendarAction::Reset => self.go_today(look, reduced),
            CalendarAction::Day {
                year,
                month,
                day,
                today: _,
            } => {
                let picked = (year, month, day);
                self.selected_day = if self.selected_day == Some(picked) {
                    None
                } else {
                    Some(picked)
                };
            }
            CalendarAction::Card => {}
        }
        changed
    }

    pub fn scroll(
        &mut self,
        x: f32,
        y: f32,
        delta_y: f64,
        look: &LookConfig,
        reduced: bool,
    ) -> bool {
        if !self.contains(x, y) || !delta_y.is_finite() || delta_y == 0.0 {
            return false;
        }
        self.hovered = true;
        self.wheel_accum += delta_y;
        let step = if delta_y.abs() >= 1.0 && self.wheel_accum.abs() >= 1.0 {
            let s = self.wheel_accum.signum() as i32;
            self.wheel_accum = 0.0;
            s
        } else {
            return false;
        };
        self.page(step, look, reduced);
        true
    }

    pub fn page(&mut self, dir: i32, look: &LookConfig, reduced: bool) {
        let dir = dir.signum();
        if dir == 0 {
            return;
        }
        self.month_offset = (self.month_offset + dir).clamp(-1200, 1200);
        if reduced {
            self.slide.restart(0.0, 0.0);
        } else {
            self.slide.restart(dir as f32 * look.dp(42.0), 0.0);
        }
    }

    pub fn go_today(&mut self, look: &LookConfig, reduced: bool) {
        if self.month_offset == 0 {
            return;
        }
        let dir = if self.month_offset > 0 { -1.0 } else { 1.0 };
        self.month_offset = 0;
        if reduced {
            self.slide.restart(0.0, 0.0);
        } else {
            self.slide.restart(dir * look.dp(42.0), 0.0);
        }
    }

    pub fn advance(&mut self, dt: f32, look: &LookConfig, reduced: bool) -> bool {
        let hover_today = matches!(
            self.hover_action,
            Some(CalendarAction::Day { today: true, .. })
        );
        let press_today = hover_today
            && matches!(
                self.pressed_action,
                Some(CalendarAction::Day { today: true, .. })
            );
        let target_scale = if press_today {
            0.92
        } else if hover_today {
            1.1
        } else {
            1.0
        };
        let target_rot = if hover_today { -12.0 } else { 0.0 };
        self.today_scale.retarget(target_scale);
        self.today_rotation.retarget(target_rot);

        let slide_dur = spatial_duration_secs(look, 500.0, reduced);
        let scale_dur = spatial_duration_secs(look, 350.0, reduced);
        let rot_dur = spatial_duration_secs(look, 500.0, reduced);
        let c1 = self.slide.advance(dt, slide_dur, |t| {
            cubic_bezier_ease(t, 0.38, 1.21, 0.22, 1.0)
        });
        let c2 = self.today_scale.advance(dt, scale_dur, |t| {
            cubic_bezier_ease(t, 0.42, 1.67, 0.21, 0.9)
        });
        let c3 = self
            .today_rotation
            .advance(dt, rot_dur, |t| cubic_bezier_ease(t, 0.38, 1.21, 0.22, 1.0));
        c1 || c2 || c3
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::widget_paint::WidgetBounds;

    fn sample_targets() -> Vec<CalendarTarget> {
        vec![
            CalendarTarget {
                action: CalendarAction::Card,
                bounds: WidgetBounds {
                    x: 10.0,
                    y: 10.0,
                    w: 240.0,
                    h: 240.0,
                },
            },
            CalendarTarget {
                action: CalendarAction::Day {
                    year: 2026,
                    month: 12,
                    day: 19,
                    today: true,
                },
                bounds: WidgetBounds {
                    x: 100.0,
                    y: 100.0,
                    w: 30.0,
                    h: 30.0,
                },
            },
            CalendarTarget {
                action: CalendarAction::Prev,
                bounds: WidgetBounds {
                    x: 170.0,
                    y: 20.0,
                    w: 24.0,
                    h: 24.0,
                },
            },
        ]
    }

    #[test]
    fn scroll_slides_with_overshoot_and_today_tilts_left() {
        let look = LookConfig::default();
        let mut cal = CalendarInput::default();
        cal.targets = sample_targets();

        assert!(cal.scroll(50.0, 50.0, 1.0, &look, false));
        assert_eq!(cal.view().month_offset, 1);
        assert!(cal.animating());
        let mut saw_overshoot = false;
        for _ in 0..50 {
            cal.advance(0.016, &look, false);
            if cal.view().slide_x < 0.0 {
                saw_overshoot = true;
            }
        }
        assert!(saw_overshoot, "expected overshoot bezier crossing past 0");
        assert!(!cal.animating());
        assert_eq!(cal.view().slide_x, 0.0);

        cal.motion(115.0, 115.0);
        for _ in 0..40 {
            cal.advance(0.016, &look, false);
        }
        assert!((cal.view().today_scale - 1.1).abs() < 1e-3);
        assert!((cal.view().today_rotation + 12.0).abs() < 1e-3);

        cal.press(115.0, 115.0);
        for _ in 0..40 {
            cal.advance(0.016, &look, false);
        }
        assert!((cal.view().today_scale - 0.92).abs() < 1e-3);
    }
}
