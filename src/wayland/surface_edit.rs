// SPDX-License-Identifier: MPL-2.0
//! Direct manipulation of the bar and dock from desktop edit mode.

use super::*;

mod sheet;
use crate::render::paint::{
    bar_module_notch_outline_geometry, dock_notch_flares, dock_notch_outline_geometry,
    full_bar_layout_animated, module_radii, BarZone, FullModuleKey,
};
pub(super) use sheet::SettingsColour;

#[derive(Default)]
pub(super) struct SurfaceEdit {
    pub drag: Option<Drag>,
    sheet: sheet::SurfaceSheet,
    snapshot: Option<SurfaceSnapshot>,
    steps: Vec<(Instant, SurfaceSnapshot)>,
    replaying: bool,
    join_hover: Option<(FullModuleKey, FullModuleKey)>,
    join_pressed: Option<(FullModuleKey, FullModuleKey)>,
    join_press_t: f32,
}

#[derive(Clone)]
struct SurfaceSnapshot {
    prefs: serde_json::Map<String, serde_json::Value>,
    dock_order: Vec<String>,
}

pub(super) enum Drag {
    Bar {
        key: FullModuleKey,
        start: (f32, f32),
        current: (f32, f32),
    },
    Dock {
        start_y: f32,
        margin: f32,
        style: String,
        current_y: f32,
        moved: bool,
    },
    DockItem,
    Join {
        a: FullModuleKey,
        b: FullModuleKey,
    },
}

#[derive(Default)]
pub(super) struct Marks {
    modules: Vec<(FullModuleKey, Rect, BarZone, [f32; 4], (f32, f32, f32, f32))>,
    joins: Vec<(FullModuleKey, FullModuleKey, Rect, bool)>,
    join_hover: Option<(FullModuleKey, FullModuleKey)>,
    join_pressed: Option<(FullModuleKey, FullModuleKey)>,
    dock_handle: Option<Rect>,
    dock_outline: Option<(Rect, f32, (f32, f32, f32))>,
    held: Option<FullModuleKey>,
    ghost: Option<Rect>,
    drop_indicator: Option<Rect>,
    hide_preview: bool,
}

impl App {
    fn surface_snapshot(&self) -> SurfaceSnapshot {
        SurfaceSnapshot {
            prefs: surface_preferences(&self.prefs),
            dock_order: self
                .dock_items
                .iter()
                .map(|item| item.key.clone())
                .collect(),
        }
    }

    pub(super) fn begin_surface_edit(&mut self) {
        if self.surface_edit.snapshot.is_none() {
            self.surface_edit.snapshot = Some(self.surface_snapshot());
            self.surface_edit.steps.clear();
        }
    }

    pub(super) fn record_surface_preferences(&mut self, next: &Preferences) {
        if !self.surface_edit_active() || self.surface_edit.replaying {
            return;
        }
        self.begin_surface_edit();
        let previous = self.surface_snapshot();
        if previous.prefs != surface_preferences(next) {
            let steps = &mut self.surface_edit.steps;
            steps.push((Instant::now(), previous));
            if steps.len() > 60 {
                steps.remove(0);
            }
        }
    }

    pub(super) fn sync_surface_edit_history(&mut self) {
        let current = surface_preferences(&self.prefs);
        let changed = self
            .surface_edit
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.prefs != current);
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.surface_undo_at =
                self.surface_edit.steps.last().map(|(at, _)| *at);
            widgets.adapter.input.surface_changed = changed;
        }
    }

    pub(super) fn restore_surface_edit(&mut self, revert: bool) {
        let target = if revert {
            self.surface_edit.steps.clear();
            self.surface_edit.snapshot.clone()
        } else {
            self.surface_edit.steps.pop().map(|(_, step)| step)
        };
        if let Some(target) = target {
            let mut prefs = self.prefs_to_edit();
            prefs.extra.retain(|key, _| !is_surface_preference(key));
            prefs.extra.extend(target.prefs);
            self.surface_edit.replaying = true;
            self.save_preferences_direct(prefs);
            self.surface_edit.replaying = false;
            self.dock_items.sort_by_key(|item| {
                target
                    .dock_order
                    .iter()
                    .position(|key| *key == item.key)
                    .unwrap_or(usize::MAX)
            });
            self.dirty_dock = true;
        }
        self.sync_surface_edit_history();
        self.mark_widgets_dirty();
    }

    pub(super) fn end_surface_edit(&mut self) {
        if let Some(Drag::Dock {
            margin, ref style, ..
        }) = self.surface_edit.drag
        {
            self.look.dock.bottom_margin = margin;
            self.look.dock.style = style.clone();
        }
        self.surface_edit = SurfaceEdit::default();
        self.sync_surface_edit_history();
    }

    /// Leaves Settings and turns on the edit mode where bar parts are dragged.
    pub(super) fn arrange_bar_on_screen(&mut self) {
        self.close_settings();
        if !self.surface_edit_active() {
            let (Some(widgets), Some(surface)) =
                (self.widgets.as_mut(), self.widget_surface.as_ref())
            else {
                return;
            };
            widgets.adapter.enable_edit_mode(
                &widgets.board,
                surface.logical_w as f32,
                surface.logical_h as f32,
            );
            self.sync_widget_surface_mode();
        }
        if !self.surface_edit.sheet.is_open() {
            self.open_surface_edit_options("bar");
        }
        self.mark_widgets_dirty();
    }

    pub(super) fn surface_edit_active(&self) -> bool {
        self.widgets
            .as_ref()
            .is_some_and(|w| w.adapter.input.edit_active())
    }

    fn bar_drag_drop_target(
        &self,
        key: FullModuleKey,
        start: (f32, f32),
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> Option<(BarZone, String, bool)> {
        if (x - start.0).hypot(y - start.1) <= self.look.dp(8.0) {
            return None;
        }
        let outside = if self.look.bar.position == "bottom" {
            start.1 - y
        } else {
            y - start.1
        };
        if outside > self.look.dp(self.look.bar.height * 1.2) {
            return None;
        }
        let mut rest_look = self.look.clone();
        let layout =
            full_bar_layout_animated(&self.bar_model(), &rest_look, &self.motion.bar.snapshot());
        rest_look.bar.enabled = true;
        let _ = height;
        let others: Vec<_> = layout
            .placements
            .iter()
            .filter(|p| p.key != key && p.rect.w > 1.0)
            .collect();
        let candidate = if x < width / 3.0 {
            BarZone::Left
        } else if x < width * 2.0 / 3.0 {
            BarZone::Center
        } else {
            BarZone::Right
        };
        let empty_zone = !others.iter().any(|p| p.zone == candidate);
        if empty_zone {
            return Some((candidate, String::new(), true));
        }
        if let Some(other) = others
            .iter()
            .min_by(|a, b| (a.rect.cx() - x).abs().total_cmp(&(b.rect.cx() - x).abs()))
        {
            return Some((other.zone, other.key.id().to_owned(), x >= other.rect.cx()));
        }
        Some((candidate, String::new(), true))
    }

    fn preview_bar_look(&self, base: &LookConfig, width: f32, height: f32) -> (LookConfig, bool) {
        let mut look = base.clone();
        let mut hiding = false;
        if let Some(Drag::Bar {
            key,
            start,
            current,
        }) = self.surface_edit.drag
        {
            if (current.0 - start.0).hypot(current.1 - start.1) > self.look.dp(8.0) {
                let outside = if self.look.bar.position == "bottom" {
                    start.1 - current.1
                } else {
                    current.1 - start.1
                };
                if outside > self.look.dp(self.look.bar.height * 1.2) {
                    hiding = true;
                } else if let Some((zone, neighbor, after)) =
                    self.bar_drag_drop_target(key, start, current.0, current.1, width, height)
                {
                    move_module(&mut look.bar.layout, key.id(), zone, &neighbor, after);
                }
            }
        }
        (look, hiding)
    }

    pub(super) fn surface_edit_foreground(&self, width: f32, height: f32) -> Scene {
        let mut scene = Scene::new([0.0; 4]);
        if !self.surface_edit_active() {
            return scene;
        }
        let preview = self.outline_preview().map(|[r, g, b]| {
            let mut look = self.look.clone();
            look.bar.outline_mode = "custom".into();
            look.bar.outline_color = format!("#{r:02X}{g:02X}{b:02X}");
            if look.bar.outline_width <= 0.0 {
                look.bar.outline_width = 1.0;
            }
            look
        });
        let base_look = preview.as_ref().unwrap_or(&self.look);
        let (bar_preview_look, _) = self.preview_bar_look(base_look, width, height);
        let bar_enabled_val = self.bar.enabled_spring.value.clamp(0.0, 1.0);
        if self.look.bar.enabled || bar_enabled_val > 0.005 {
            let model = self.bar_model();
            let mut bar_look = bar_preview_look;
            bar_look.bar.enabled = true;
            let bar = bar_scene_animated_with_look(
                &model,
                self.motion.theme(),
                &self.motion.bar.snapshot(),
                &bar_look,
            );
            let metrics = bar_surface_metrics(base_look);
            let slide = (1.0 - bar_enabled_val).max(if self.look.bar.auto_hide {
                self.bar.hide_progress.clamp(0.0, 1.0)
            } else {
                0.0
            });
            let slide_dist = self.bar.logical_h as f32 + metrics.top_margin;
            let base_y = if self.look.bar.position == "bottom" {
                height - metrics.top_margin - self.bar.logical_h as f32 + slide * slide_dist
            } else {
                metrics.top_margin - slide * slide_dist
            };
            scene.append_scaled_transformed(&bar, (0.0, 0.0), 1.0, (0.0, base_y), 1.0);
        }
        if let Some(model) = self.dock_model() {
            let dock = dock_scene_animated_rows_with_look(
                &model,
                self.motion.theme(),
                &self.motion.dock.snapshot(),
                self.motion.dock_row_energies(),
                base_look,
            );
            let dock_slide = self.dock_surface.as_ref().map_or(0.0, |d| {
                (1.0 - d.enabled_spring.value.clamp(0.0, 1.0)).max(if self.look.dock.auto_hide {
                    d.hide_progress.clamp(0.0, 1.0)
                } else {
                    0.0
                })
            });
            let shift_y = dock_slide
                * (model.height + self.look.dp(24.0) + self.look.dock_bottom_margin_px());
            scene.append_scaled_transformed(
                &dock,
                (0.0, 0.0),
                1.0,
                (0.0, height - model.height + shift_y),
                1.0,
            );
        }
        scene
    }

    pub(super) fn surface_edit_marks(&self, width: f32, height: f32) -> Marks {
        if !self.surface_edit_active() {
            return Marks::default();
        }
        let mut marks = Marks::default();
        let (preview_look, hiding) = self.preview_bar_look(&self.look, width, height);
        marks.hide_preview = hiding;
        let bar_enabled_val = self.bar.enabled_spring.value.clamp(0.0, 1.0);
        if self.look.bar.enabled || bar_enabled_val > 0.005 {
            let mut bar_look = preview_look;
            bar_look.bar.enabled = true;
            let layout =
                full_bar_layout_animated(&self.bar_model(), &bar_look, &self.motion.bar.snapshot());
            let metrics = bar_surface_metrics(&self.look);
            let slide = (1.0 - bar_enabled_val).max(if self.look.bar.auto_hide {
                self.bar.hide_progress.clamp(0.0, 1.0)
            } else {
                0.0
            });
            let slide_dist = self.bar.logical_h as f32 + metrics.top_margin;
            let bar_y = if self.look.bar.position == "bottom" {
                height - metrics.top_margin - self.bar.logical_h as f32 + slide * slide_dist
            } else {
                metrics.top_margin - slide * slide_dist
            };
            let notch = bar_look.bar.style == "notch";
            for p in layout.placements.iter().filter(|p| p.rect.w > 1.0) {
                let y = if self.look.bar.position == "bottom" {
                    bar_y + self.bar.logical_h as f32 - p.rect.bottom()
                } else {
                    bar_y + p.rect.y
                };
                let radii = module_radii(p, &bar_look);
                let (mut lf_w, mut lf_d, mut rf_w, mut rf_d) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
                if notch {
                    for spec in &layout.notch_flares {
                        if spec.owner == p.key {
                            if spec.x < p.rect.x {
                                lf_w = spec.size;
                                lf_d = spec.depth;
                            } else {
                                rf_w = spec.size;
                                rf_d = spec.depth;
                            }
                        }
                    }
                }
                marks.modules.push((
                    p.key,
                    Rect { y, ..p.rect },
                    p.zone,
                    radii,
                    (lf_w, lf_d, rf_w, rf_d),
                ));
            }
            if let Some(Drag::Bar {
                key,
                start,
                current,
            }) = self.surface_edit.drag
            {
                marks.held = Some(key);
                let moved = (current.0 - start.0).hypot(current.1 - start.1) > self.look.dp(8.0);
                if let Some((_, r, _, _, _)) = marks.modules.iter().find(|(k, ..)| *k == key) {
                    if moved && !hiding {
                        marks.drop_indicator = Some(*r);
                    }
                }

                let orig_layout = full_bar_layout_animated(
                    &self.bar_model(),
                    &{
                        let mut l = self.look.clone();
                        l.bar.enabled = true;
                        l
                    },
                    &self.motion.bar.snapshot(),
                );
                if let Some(p) = orig_layout.placements.iter().find(|p| p.key == key) {
                    let orig_y = if self.look.bar.position == "bottom" {
                        bar_y + self.bar.logical_h as f32 - p.rect.bottom()
                    } else {
                        bar_y + p.rect.y
                    };
                    if moved {
                        marks.ghost = Some(Rect {
                            x: p.rect.x + current.0 - start.0,
                            y: orig_y + current.1 - start.1,
                            ..p.rect
                        });
                    }
                }
            }
            if self.surface_edit.drag.is_none()
                || matches!(self.surface_edit.drag, Some(Drag::Join { .. }))
            {
                for pair in marks.modules.windows(2) {
                    let (a, ar, az, ..) = pair[0];
                    let (b, br, bz, ..) = pair[1];
                    if az != bz || ar.w <= 1.0 || br.w <= 1.0 {
                        continue;
                    }
                    let size = self.look.dp(20.0).max(16.0);
                    let rect = Rect {
                        x: (ar.right() + br.x) * 0.5 - size * 0.5,
                        y: ar.cy() - size * 0.5,
                        w: size,
                        h: size,
                    };
                    marks
                        .joins
                        .push((a, b, rect, self.look.bar.joined(a.id(), b.id())));
                }
            }
            marks.join_hover = self.surface_edit.join_hover;
            marks.join_pressed = self.surface_edit.join_pressed;
        }
        if let Some(model) = self.dock_model() {
            let layout = dock_layout_animated_rows(
                model.width,
                model.height,
                &model.entries,
                &self.look,
                model.pointer_x,
                self.motion.dock_row_energies(),
            );
            let dock_slide = self.dock_surface.as_ref().map_or(0.0, |d| {
                (1.0 - d.enabled_spring.value.clamp(0.0, 1.0)).max(if self.look.dock.auto_hide {
                    d.hide_progress.clamp(0.0, 1.0)
                } else {
                    0.0
                })
            });
            let shift_y = dock_slide
                * (model.height + self.look.dp(24.0) + self.look.dock_bottom_margin_px());
            let w = self.look.dp(58.0).max(40.0);
            let h = self.look.dp(22.0).max(18.0);
            let y =
                (height - model.height + shift_y + layout.panel.y - h - self.look.dp(4.0)).max(0.0);
            marks.dock_handle = Some(Rect {
                x: layout.panel.cx() - w * 0.5,
                y,
                w,
                h,
            });
            if let Some((left, right)) = dock_notch_flares(&layout, &self.look) {
                marks.dock_outline = Some((
                    Rect {
                        y: height - model.height + shift_y + layout.panel.y,
                        ..layout.panel
                    },
                    layout.panel_radii[0],
                    (left.w, right.w, left.h.max(right.h)),
                ));
            }
        }
        marks
    }

    fn toggle_surface_join(&mut self, a: &str, b: &str) {
        let mut joins: Vec<String> = serde_json::from_str(&self.look.bar.joins).unwrap_or_default();
        let forward = format!("{a}+{b}");
        let reverse = format!("{b}+{a}");
        let joined = joins.iter().any(|p| p == &forward || p == &reverse);
        joins.retain(|p| p != &forward && p != &reverse);
        if !joined {
            joins.push(forward);
        }
        self.save_look_preference(
            "barJoins",
            serde_json::to_string(&joins).unwrap_or_default().into(),
        );
    }

    fn surface_edit_dock_hit(&self, x: f32, y: f32, height: f32) -> bool {
        let Some(model) = self.dock_model() else {
            return false;
        };
        let layout = dock_layout_animated_rows(
            model.width,
            model.height,
            &model.entries,
            &self.look,
            model.pointer_x,
            self.motion.dock_row_energies(),
        );
        dock_hit(&layout, x, y - (height - model.height)).is_some()
    }

    pub(super) fn surface_edit_pointer(
        &mut self,
        event: &PointerEventKind,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> bool {
        if !self.surface_edit_active() {
            self.surface_edit.drag = None;
            return false;
        }
        let blocked = self.widgets.as_ref().is_some_and(|w| {
            let i = &w.adapter.input;
            i.panel_up() || i.menu.is_some() || i.desktop_menu.open || i.text_editing()
        });
        if blocked {
            return false;
        }

        if let PointerEventKind::Motion { .. } = event {
            match self.surface_edit.drag.as_mut() {
                Some(Drag::DockItem) => {
                    let local_y = self
                        .dock_model()
                        .map_or(y, |model| y - (height - model.height));
                    self.dock_pointer(event, (x as f64, local_y as f64));
                    return true;
                }
                Some(Drag::Bar { current, .. }) => {
                    *current = (x, y);
                    self.mark_widgets_dirty();
                    return true;
                }
                Some(Drag::Dock {
                    start_y,
                    current_y,
                    margin,
                    style,
                    moved,
                }) => {
                    *current_y = y;
                    let delta = (*start_y - y) / self.look.ui_scale.max(0.01);
                    if !*moved && delta.abs() <= 2.0 {
                        return true;
                    }
                    *moved = true;
                    self.look.dock.bottom_margin = (*margin + delta).clamp(0.0, 100.0);
                    self.look.dock.style = if y > height - self.look.dp(8.0) {
                        "notch".into()
                    } else if style == "notch" {
                        "island".into()
                    } else {
                        style.clone()
                    };
                    self.mark_widgets_dirty();
                    return true;
                }
                Some(Drag::Join { .. }) => return true,
                None => {}
            }
        }
        let marks = self.surface_edit_marks(width, height);
        if let PointerEventKind::Motion { .. } = event {
            let next_join = marks
                .joins
                .iter()
                .find(|(_, _, r, _)| r.contains(x, y))
                .map(|(a, b, _, _)| (*a, *b));
            if next_join != self.surface_edit.join_hover {
                self.surface_edit.join_hover = next_join;
                self.mark_widgets_dirty();
            }
        }
        match event {
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some((a, b, _, _)) = marks.joins.iter().find(|(_, _, r, _)| r.contains(x, y))
                {
                    self.surface_edit.drag = Some(Drag::Join { a: *a, b: *b });
                    self.surface_edit.join_pressed = Some((*a, *b));
                    self.surface_edit.join_press_t = 1.0;
                    self.mark_widgets_dirty();
                } else if marks.dock_handle.is_some_and(|r| r.contains(x, y)) {
                    self.surface_edit.drag = Some(Drag::Dock {
                        start_y: y,
                        current_y: y,
                        margin: self.look.dock.bottom_margin,
                        style: self.look.dock.style.clone(),
                        moved: false,
                    });
                } else if let Some((key, ..)) = marks
                    .modules
                    .iter()
                    .rev()
                    .find(|(_, r, ..)| r.contains(x, y))
                {
                    self.surface_edit.drag = Some(Drag::Bar {
                        key: *key,
                        start: (x, y),
                        current: (x, y),
                    });
                } else if self.surface_edit_dock_hit(x, y, height) {
                    self.surface_edit.drag = Some(Drag::DockItem);
                    let local_y = self
                        .dock_model()
                        .map_or(y, |model| y - (height - model.height));
                    self.dock_pointer(event, (x as f64, local_y as f64));
                } else {
                    return false;
                }
                self.mark_widgets_dirty();
                true
            }
            PointerEventKind::Motion { .. } if self.surface_edit.drag.is_some() => true,
            PointerEventKind::Release { button, .. }
                if *button == BTN_LEFT && self.surface_edit.drag.is_some() =>
            {
                let drag = self.surface_edit.drag.take().unwrap();
                match drag {
                    Drag::DockItem => {
                        let local_y = self
                            .dock_model()
                            .map_or(y, |model| y - (height - model.height));
                        self.dock_pointer(event, (x as f64, local_y as f64));
                    }
                    Drag::Bar { key, start, .. } => {
                        if (x - start.0).hypot(y - start.1) > self.look.dp(8.0) {
                            let outside = if self.look.bar.position == "bottom" {
                                start.1 - y
                            } else {
                                y - start.1
                            };
                            if outside > self.look.dp(self.look.bar.height * 1.2) {
                                if let Some(pref) = module_visibility_key(key) {
                                    self.save_look_preference(pref, false.into());
                                }
                            } else if let Some((zone, neighbor, after)) =
                                self.bar_drag_drop_target(key, start, x, y, width, height)
                            {
                                let mut zones = self.look.bar.layout.clone();
                                move_module(&mut zones, key.id(), zone, &neighbor, after);
                                let value = bwliss_shell::shell_prefs::layout_value(&zones);
                                self.save_look_preference("barLayout", value);
                            }
                        } else {
                            let local_y = if self.look.bar.position == "bottom" {
                                height - self.look.bar_top_margin_px() - y
                            } else {
                                y - self.look.bar_top_margin_px()
                            };
                            if let Some(hit) =
                                bar_hit_with_look(&self.bar_hover_model(), x, local_y, &self.look)
                            {
                                self.activate_bar_hit(hit, x, local_y);
                            }
                        }
                    }
                    Drag::Dock {
                        start_y,
                        margin,
                        style,
                        moved,
                        ..
                    } => {
                        let delta = (start_y - y) / self.look.ui_scale.max(0.01);
                        self.look.dock.bottom_margin = margin;
                        self.look.dock.style = style.clone();
                        self.dirty_dock = true;
                        if moved || delta.abs() > 2.0 {
                            let next = (margin + delta).clamp(0.0, 100.0);
                            let mut prefs = self.prefs_to_edit();
                            prefs
                                .extra
                                .insert("dockBottomMargin".into(), serde_json::json!(next.round()));
                            let next_style = if y > height - self.look.dp(8.0) {
                                "notch"
                            } else if style == "notch" {
                                "island"
                            } else {
                                &style
                            };
                            prefs.extra.insert("dockStyle".into(), next_style.into());
                            self.save_preferences_direct(prefs);
                        }
                    }
                    Drag::Join { a, b } => {
                        self.surface_edit.join_pressed = None;
                        self.surface_edit.join_press_t = 0.0;
                        if marks
                            .joins
                            .iter()
                            .any(|(ma, mb, r, _)| *ma == a && *mb == b && r.contains(x, y))
                        {
                            self.toggle_surface_join(a.id(), b.id());
                            self.dirty_bar = true;
                        }
                    }
                }
                self.mark_widgets_dirty();
                true
            }
            PointerEventKind::Press { button, .. } if *button == BTN_RIGHT => {
                if self.surface_edit_dock_hit(x, y, height) {
                    let local_y = self
                        .dock_model()
                        .map_or(y, |model| y - (height - model.height));
                    self.dock_pointer(event, (x as f64, local_y as f64));
                    return true;
                }
                if let Some((key, ..)) = marks.modules.iter().find(|(_, r, ..)| r.contains(x, y)) {
                    self.open_bar_module_editor(*key);
                    return true;
                }
                if marks.dock_handle.is_some_and(|r| r.contains(x, y)) {
                    self.open_surface_edit_options("dock");
                    return true;
                }
                false
            }
            _ => false,
        }
    }
}

fn module_visibility_key(key: FullModuleKey) -> Option<&'static str> {
    Some(match key {
        FullModuleKey::Start => "showStart",
        FullModuleKey::Workspaces => "showWorkspaces",
        FullModuleKey::Media => "showMedia",
        FullModuleKey::Tray => "showTray",
        FullModuleKey::Clock => "showClock",
        FullModuleKey::Notifications => "showNotifications",
        FullModuleKey::System => "showSystem",
        FullModuleKey::Window => "showWindow",
        FullModuleKey::Apps => "showApps",
        FullModuleKey::Privacy => "showPrivacy",
        FullModuleKey::Power => "showPower",
    })
}

fn move_module(
    zones: &mut bwliss_shell::look::BarZones,
    key: &str,
    target: BarZone,
    neighbor: &str,
    after: bool,
) {
    let side = match target {
        BarZone::Left => "left",
        BarZone::Center => "center",
        BarZone::Right => "right",
    };
    bwliss_shell::shell_prefs::place_module(zones, key, side, Some((neighbor, after)));
}

pub(super) fn paint_marks(scene: &mut Scene, marks: &Marks, theme: &ThemePalette) {
    let color = |alpha| {
        [
            theme.primary[0] as f32 / 255.0,
            theme.primary[1] as f32 / 255.0,
            theme.primary[2] as f32 / 255.0,
            alpha,
        ]
    };
    let error = |alpha| {
        [
            theme.error[0] as f32 / 255.0,
            theme.error[1] as f32 / 255.0,
            theme.error[2] as f32 / 255.0,
            alpha,
        ]
    };
    for (key, r, _, radii, (lf_w, lf_d, rf_w, rf_d)) in &marks.modules {
        let lw = if marks.held == Some(*key) { 2.0 } else { 1.0 };
        if *lf_w > 0.5 || *rf_w > 0.5 {
            let geom =
                bar_module_notch_outline_geometry(r.w, r.h, *radii, *lf_w, *lf_d, *rf_w, *rf_d, lw);
            scene.shape_outline_bordered(
                r.x - *lf_w,
                r.y,
                r.w + *lf_w + *rf_w,
                r.h,
                Arc::new(geom),
                [0.0; 4],
                lw,
                color(0.8),
            );
        } else {
            scene.outlined_round_rect_radii(r.x, r.y, r.w, r.h, *radii, lw, [0.0; 4], color(0.8));
        }
    }
    if let Some(r) = marks.drop_indicator {
        scene.outlined_round_rect(
            r.x - 1.0,
            r.y - 1.0,
            r.w + 2.0,
            r.h + 2.0,
            (r.h * 0.35).min(14.0),
            2.0,
            color(0.14),
            color(1.0),
        );
    }
    if let Some(r) = marks.ghost {
        let stroke = if marks.hide_preview {
            error(0.95)
        } else {
            color(1.0)
        };
        let fill = if marks.hide_preview {
            error(0.18)
        } else {
            color(0.12)
        };
        scene.outlined_round_rect(r.x, r.y, r.w, r.h, (r.h * 0.3).min(12.0), 2.0, fill, stroke);
    }
    if let Some((panel, top_r, (left_w, right_w, depth))) = marks.dock_outline {
        let geom =
            dock_notch_outline_geometry(panel.w, panel.h, top_r, left_w, right_w, depth, 1.5);
        scene.shape_outline_bordered(
            panel.x - left_w,
            panel.y,
            panel.w + left_w + right_w,
            panel.h,
            Arc::new(geom),
            [0.0; 4],
            1.5,
            color(0.75),
        );
    }
    for &(a, b, r, joined) in &marks.joins {
        let hovered = marks.join_hover == Some((a, b));
        let pressed = marks.join_pressed == Some((a, b));
        let scale = if pressed {
            0.86
        } else if hovered {
            1.12
        } else {
            1.0
        };
        let draw_w = r.w * scale;
        let draw_h = r.h * scale;
        let radius = if pressed {
            (draw_h * 0.28).max(4.0)
        } else {
            draw_h * 0.5
        };
        let fill = if joined {
            color(if hovered { 0.92 } else { 0.82 })
        } else if hovered {
            [0.18, 0.18, 0.2, 0.95]
        } else {
            [0.1, 0.1, 0.1, 0.9]
        };
        scene.outlined_round_rect(
            r.cx() - draw_w * 0.5,
            r.cy() - draw_h * 0.5,
            draw_w,
            draw_h,
            radius,
            if hovered || pressed { 1.5 } else { 1.0 },
            fill,
            color(0.95),
        );
        let icon_size = (draw_h * 0.62).max(10.0);
        let icon_ink = if joined {
            [0.08, 0.08, 0.1, 1.0]
        } else {
            color(1.0)
        };
        scene.text_anchored(
            r.cx(),
            crate::render::icon_vcenter(r.cy(), icon_size),
            if joined { "link_off" } else { "link" },
            icon_size,
            500,
            icon_ink,
            FontFamily::Icons,
            crate::render::TextAnchor::Center,
        );
    }
    if let Some(r) = marks.dock_handle {
        scene.outlined_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            r.h * 0.5,
            1.0,
            [0.1, 0.1, 0.1, 0.9],
            color(0.9),
        );
        scene.round_rect(r.cx() - 12.0, r.cy() - 1.5, 24.0, 3.0, 1.5, color(1.0));
    }
}

fn is_surface_preference(key: &str) -> bool {
    use bwliss_shell::shell_prefs::{BAR_PAGE, DOCK_PAGE};
    key.starts_with("bar")
        || key.starts_with("dock")
        || key.starts_with("show")
        || [&BAR_PAGE, &DOCK_PAGE]
            .iter()
            .flat_map(|page| page.sections)
            .flat_map(|section| section.rows)
            .any(|row| row.control.key() == key)
}

fn surface_preferences(prefs: &Preferences) -> serde_json::Map<String, serde_json::Value> {
    prefs
        .extra
        .iter()
        .filter(|(key, _)| is_surface_preference(key))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_modules_preserves_other_entries_and_supports_zones() {
        let mut zones = bwliss_shell::look::BarZones {
            left: vec!["start".into(), "workspaces".into(), "media".into()],
            center: vec!["clock".into()],
            right: vec!["system".into(), "notifications".into()],
        };
        move_module(&mut zones, "workspaces", BarZone::Right, "system", true);
        assert_eq!(zones.left, ["start", "media"]);
        assert_eq!(zones.right, ["system", "workspaces", "notifications"]);
        move_module(&mut zones, "workspaces", BarZone::Center, "clock", false);
        assert_eq!(zones.center, ["workspaces", "clock"]);
        assert_eq!(zones.right, ["system", "notifications"]);
    }

    #[test]
    fn preference_snapshot_only_includes_surface_settings() {
        let mut prefs = Preferences::default();
        prefs.extra.insert("barLayout".into(), "layout".into());
        prefs.extra.insert("dockBottomMargin".into(), 12.into());
        prefs.extra.insert("showClock".into(), true.into());
        prefs.extra.insert("widgetsSnap".into(), true.into());
        let snapshot = surface_preferences(&prefs);
        assert_eq!(snapshot.len(), 3);
        assert!(!snapshot.contains_key("widgetsSnap"));
    }
}
