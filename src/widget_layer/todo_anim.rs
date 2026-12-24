// SPDX-License-Identifier: LicenseRef-Unknown
//! Spring-driven animations for the To-do and Up next desktop widgets:
//! - Per-task native `libglint::checkbox::ExpressiveCheckbox` state.
//! - Smooth enter/exit springs for added and dismissed tasks.
//! - Animated horizontal strikethrough draw across completed task text.
//! - Smooth progress ring spring + celebratory completion pulse.
//! - Spatial horizontal pager (chevrons + click-drag with rubber-band edges
//!   and spring snap) for the Up next (`focus`) widget.

use glint::checkbox::ExpressiveCheckbox;
use glint::motion::{MotionRole, MotionScheme, Spring};

use bwliss_shell::widget_paint::{TodoExitingTask, TodoPaintState, TodoTaskPaint};
use bwliss_shell::widgets::TodoItem;

#[derive(Clone, Debug)]
pub struct TodoTaskAnim {
    pub text: String,
    pub done: bool,
    pub checkbox: ExpressiveCheckbox,
    pub enter: Spring,
    pub strike: Spring,
    pub hover: Spring,
}

impl TodoTaskAnim {
    fn new(text: String, done: bool, animate_enter: bool) -> Self {
        let enter_start = if animate_enter { 0.0 } else { 1.0 };
        let mut enter = Spring::spatial(
            enter_start,
            MotionScheme::Expressive,
            MotionRole::DefaultSpatial,
        );
        if animate_enter {
            enter.retarget(1.0);
        }
        let strike_v = if done { 1.0 } else { 0.0 };
        Self {
            text,
            done,
            checkbox: ExpressiveCheckbox::new(done),
            enter,
            strike: Spring::effects(
                strike_v,
                MotionScheme::Expressive,
                MotionRole::DefaultEffects,
            ),
            hover: Spring::effects(0.0, MotionScheme::Expressive, MotionRole::DefaultEffects),
        }
    }

    fn advance(&mut self, dt: f32, reduced: bool) -> bool {
        if reduced {
            self.checkbox.snap(self.done);
            self.enter.target_snap(1.0);
            self.strike.target_snap(if self.done { 1.0 } else { 0.0 });
            self.hover.snap();
            return false;
        }
        let mut active = self.checkbox.advance(dt, false);
        self.enter.step(dt);
        self.strike.step(dt);
        self.hover.step(dt);
        active |= !self.enter.is_settled() || !self.strike.is_settled() || !self.hover.is_settled();
        active
    }
}

trait SpringSnap {
    fn target_snap(&mut self, v: f32);
}

impl SpringSnap for Spring {
    fn target_snap(&mut self, v: f32) {
        self.retarget(v);
        self.snap();
    }
}

#[derive(Clone, Debug)]
pub struct TodoExitingAnim {
    pub text: String,
    pub done: bool,
    pub enter: Spring,
    pub strike: f32,
}

#[derive(Clone, Debug)]
pub struct TodoWidgetAnim {
    pub initialized: bool,
    pub tasks: Vec<TodoTaskAnim>,
    pub exiting: Vec<TodoExitingAnim>,
    pub ring: Spring,
    pub focus_index: usize,
    pub focus_offset: Spring,
    pub focus_dragging: bool,
    pub focus_drag_start_x: f32,
    pub focus_drag_dx: f32,
    pub focus_drag_moved: bool,
    pub pulse: f32,
}

impl Default for TodoWidgetAnim {
    fn default() -> Self {
        Self {
            initialized: false,
            tasks: Vec::new(),
            exiting: Vec::new(),
            ring: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::SlowSpatial),
            focus_index: 0,
            focus_offset: Spring::spatial(
                0.0,
                MotionScheme::Expressive,
                MotionRole::DefaultSpatial,
            ),
            focus_dragging: false,
            focus_drag_start_x: 0.0,
            focus_drag_dx: 0.0,
            focus_drag_moved: false,
            pulse: 0.0,
        }
    }
}

impl TodoWidgetAnim {
    /// Reconciles live animation tracks with the widget's persisted `todo_items`.
    pub fn sync_items(&mut self, items: &[TodoItem], reduced: bool) {
        let done_count = TodoItem::done_count(items);
        let frac = if items.is_empty() {
            0.0
        } else {
            done_count as f32 / items.len() as f32
        };

        if !self.initialized {
            self.initialized = true;
            self.tasks = items
                .iter()
                .map(|it| TodoTaskAnim::new(it.text.clone(), it.done, false))
                .collect();
            self.ring.target_snap(frac);
            let open_count = items.len().saturating_sub(done_count);
            self.focus_index = self.focus_index.min(open_count.saturating_sub(1));
            self.focus_offset.target_snap(self.focus_index as f32);
            return;
        }

        // Match previous tasks to incoming items by index/text so toggles,
        // additions, and deletions animate smoothly instead of resetting.
        let old = std::mem::take(&mut self.tasks);
        let mut used = vec![false; old.len()];
        let mut next = Vec::with_capacity(items.len());

        for (idx, item) in items.iter().enumerate() {
            // Prefer exact slot match with same text.
            let found = if idx < old.len() && !used[idx] && old[idx].text == item.text {
                Some(idx)
            } else {
                old.iter()
                    .enumerate()
                    .find(|(oi, o)| !used[*oi] && o.text == item.text)
                    .map(|(oi, _)| oi)
            };
            if let Some(oi) = found {
                used[oi] = true;
                let mut anim = old[oi].clone();
                if anim.done != item.done {
                    anim.done = item.done;
                    if reduced {
                        anim.checkbox.snap(item.done);
                        anim.strike.target_snap(if item.done { 1.0 } else { 0.0 });
                    } else {
                        anim.checkbox.set_checked(item.done);
                        anim.strike.retarget(if item.done { 1.0 } else { 0.0 });
                        if item.done {
                            self.pulse = 1.0;
                        }
                    }
                }
                next.push(anim);
            } else {
                next.push(TodoTaskAnim::new(item.text.clone(), item.done, !reduced));
            }
        }

        // Any unmatched old task plays a smooth exit collapse/slide.
        if !reduced {
            for (oi, anim) in old.into_iter().enumerate() {
                if !used[oi] {
                    let mut enter = anim.enter;
                    enter.retarget(0.0);
                    self.exiting.push(TodoExitingAnim {
                        text: anim.text,
                        done: anim.done,
                        enter,
                        strike: anim.strike.value,
                    });
                }
            }
            if self.exiting.len() > 8 {
                let drop = self.exiting.len() - 8;
                self.exiting.drain(0..drop);
            }
        }

        self.tasks = next;
        if reduced {
            self.ring.target_snap(frac);
        } else {
            self.ring.retarget(frac);
        }

        let open_count = items.len().saturating_sub(done_count);
        let max_idx = open_count.saturating_sub(1);
        if self.focus_index > max_idx {
            self.focus_index = max_idx;
            if reduced {
                self.focus_offset.target_snap(self.focus_index as f32);
            } else {
                self.focus_offset.retarget(self.focus_index as f32);
            }
        }
    }

    pub fn set_hovered_row(&mut self, hovered_idx: Option<usize>) {
        for (i, task) in self.tasks.iter_mut().enumerate() {
            task.hover
                .retarget(if hovered_idx == Some(i) { 1.0 } else { 0.0 });
        }
    }

    pub fn step_focus(&mut self, delta: i32, open_count: usize, reduced: bool) {
        if open_count <= 1 {
            self.focus_index = 0;
            self.focus_offset.target_snap(0.0);
            return;
        }
        let max_idx = (open_count - 1) as i32;
        let next = (self.focus_index as i32 + delta).clamp(0, max_idx) as usize;
        self.focus_index = next;
        if reduced {
            self.focus_offset.target_snap(next as f32);
        } else {
            self.focus_offset.retarget(next as f32);
        }
    }

    pub fn start_focus_drag(&mut self, x: f32) {
        self.focus_dragging = true;
        self.focus_drag_start_x = x;
        self.focus_drag_dx = 0.0;
        self.focus_drag_moved = false;
    }

    pub fn move_focus_drag(&mut self, x: f32) -> bool {
        if !self.focus_dragging {
            return false;
        }
        let dx = x - self.focus_drag_start_x;
        if dx.abs() > 4.0 {
            self.focus_drag_moved = true;
        }
        self.focus_drag_dx = dx;
        true
    }

    pub fn end_focus_drag(&mut self, card_w: f32, open_count: usize, reduced: bool) -> bool {
        if !self.focus_dragging {
            return false;
        }
        let moved = self.focus_drag_moved;
        let dx = self.focus_drag_dx;
        self.focus_dragging = false;
        self.focus_drag_dx = 0.0;
        self.focus_drag_moved = false;
        if open_count <= 1 {
            self.focus_index = 0;
            self.focus_offset.target_snap(0.0);
            return moved;
        }
        let span = card_w.max(60.0);
        let shift = -dx / span;
        let target = if shift > 0.18 {
            self.focus_index.saturating_add(1)
        } else if shift < -0.18 {
            self.focus_index.saturating_sub(1)
        } else {
            (self.focus_index as f32 + shift).round().max(0.0) as usize
        }
        .min(open_count - 1);
        self.focus_index = target;
        // Start spring from current dragged visual position for seamless handoff.
        let drag_offset = self.focus_offset.value
            + rubber_band_offset(shift, self.focus_offset.value, open_count);
        if reduced {
            self.focus_offset.target_snap(target as f32);
        } else {
            self.focus_offset.value = drag_offset;
            self.focus_offset.velocity = -shift * 2.4;
            self.focus_offset.retarget(target as f32);
        }
        moved
    }

    pub fn advance(&mut self, dt: f32, reduced: bool) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        let mut active = false;
        for task in &mut self.tasks {
            active |= task.advance(dt, reduced);
        }
        self.exiting.retain_mut(|ex| {
            if reduced {
                return false;
            }
            ex.enter.step(dt);
            let keep = ex.enter.value > 0.02 || !ex.enter.is_settled();
            if keep {
                active = true;
            }
            keep
        });
        if reduced {
            self.ring.snap();
            self.focus_offset.snap();
            self.pulse = 0.0;
        } else {
            self.ring.step(dt);
            if !self.focus_dragging {
                self.focus_offset.step(dt);
            }
            if self.pulse > 0.001 {
                self.pulse = (self.pulse - dt * 2.2).max(0.0);
                active = true;
            } else {
                self.pulse = 0.0;
            }
            active |= !self.ring.is_settled()
                || (!self.focus_dragging && !self.focus_offset.is_settled())
                || self.focus_dragging;
        }
        active
    }

    pub fn paint_state(&self, open_count: usize, card_w: f32) -> TodoPaintState {
        let tasks = self
            .tasks
            .iter()
            .enumerate()
            .map(|(index, t)| TodoTaskPaint {
                index,
                enter: t.enter.value.clamp(0.0, 1.08),
                strike: t.strike.value.clamp(0.0, 1.0),
                hover: t.hover.value.clamp(0.0, 1.0),
                checkbox: t.checkbox.snapshot(),
            })
            .collect();
        let exiting = self
            .exiting
            .iter()
            .map(|ex| TodoExitingTask {
                text: ex.text.clone(),
                done: ex.done,
                enter: ex.enter.value.clamp(0.0, 1.0),
                strike: ex.strike.clamp(0.0, 1.0),
            })
            .collect();
        let focus_offset = if self.focus_dragging && open_count > 0 {
            let span = card_w.max(60.0);
            let raw = self.focus_offset.value - self.focus_drag_dx / span;
            let max_i = (open_count - 1) as f32;
            if raw < 0.0 {
                raw * 0.30
            } else if raw > max_i {
                max_i + (raw - max_i) * 0.30
            } else {
                raw
            }
        } else {
            self.focus_offset.value
        };
        TodoPaintState {
            tasks,
            exiting,
            ring: self.ring.value.clamp(0.0, 1.0),
            focus_index: self.focus_index.min(open_count.saturating_sub(1)),
            focus_offset,
            focus_dragging: self.focus_dragging,
            pulse: self.pulse,
        }
    }
}

fn rubber_band_offset(shift: f32, base: f32, open_count: usize) -> f32 {
    if open_count <= 1 {
        return shift * 0.25;
    }
    let raw = base + shift;
    let max_i = (open_count - 1) as f32;
    if raw < 0.0 {
        -base + raw * 0.30
    } else if raw > max_i {
        (max_i - base) + (raw - max_i) * 0.30
    } else {
        shift
    }
}
