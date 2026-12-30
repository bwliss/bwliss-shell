// SPDX-License-Identifier: MPL-2.0
//! Keeps the shell in step with the display.
//!
//! Two surfaces that never draw anything carry frame callbacks. The first is asked for one
//! while something animates, so each refresh of the screen gets exactly one new frame. The
//! second one waits until KitWM has news in the shared state, so an idle shell reacts at once
//! without polling. Elsewhere the callbacks may never come, and timers take over.

use super::*;
use smithay_client_toolkit::compositor::FrameCallbackData;

/// How long to wait for a frame callback before drawing anyway.
const MISSED_FRAME: Duration = Duration::from_millis(50);

struct Beacon {
    layer: LayerSurface,
    configured: bool,
    waiting: Option<Instant>,
}

impl Beacon {
    fn new(
        compositor: &CompositorState,
        layer_shell: &LayerShell,
        qh: &QueueHandle<App>,
        namespace: &'static str,
    ) -> Self {
        let surface = compositor.create_surface(qh);
        let layer =
            layer_shell.create_layer_surface(qh, surface, Layer::Background, Some(namespace), None);
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_size(1, 1);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        Self {
            layer,
            configured: false,
            waiting: None,
        }
    }

    fn request(&mut self, qh: &QueueHandle<App>) {
        if !self.configured || self.waiting.is_some() {
            return;
        }
        let surface = self.layer.wl_surface();
        surface.frame(qh, FrameCallbackData(surface.clone()));
        surface.commit();
        self.waiting = Some(Instant::now());
    }
}

pub struct Pacer {
    frame: Beacon,
    wake: Beacon,
    /// A frame callback has come at least once, so this compositor can be relied on.
    trusted: bool,
}

impl Pacer {
    pub(super) fn new(
        compositor: &CompositorState,
        layer_shell: &LayerShell,
        qh: &QueueHandle<App>,
    ) -> Self {
        Self {
            frame: Beacon::new(compositor, layer_shell, qh, "bwliss-pacer"),
            wake: Beacon::new(compositor, layer_shell, qh, "bwliss-wake"),
            trusted: false,
        }
    }

    pub(super) fn configured(&mut self, layer: &LayerSurface) -> bool {
        for beacon in [&mut self.frame, &mut self.wake] {
            if beacon.layer.wl_surface() == layer.wl_surface() {
                beacon.configured = true;
                return true;
            }
        }
        false
    }

    /// The screen went away. Fall back to timers; the shell itself keeps running.
    pub(super) fn closed(&mut self, layer: &LayerSurface) -> bool {
        for beacon in [&mut self.frame, &mut self.wake] {
            if beacon.layer.wl_surface() == layer.wl_surface() {
                beacon.configured = false;
                beacon.waiting = None;
                self.trusted = false;
                return true;
            }
        }
        false
    }

    pub(super) fn frame_done(&mut self, surface: &wl_surface::WlSurface) {
        if self.frame.layer.wl_surface() == surface {
            self.frame.waiting = None;
            self.trusted = true;
        } else if self.wake.layer.wl_surface() == surface {
            self.wake.waiting = None;
        }
    }

    pub(super) fn request_frame(&mut self, qh: &QueueHandle<App>) {
        self.frame.request(qh);
    }

    pub(super) fn listen(&mut self, qh: &QueueHandle<App>) {
        self.wake.request(qh);
    }

    /// Time left until the next frame may be drawn, or `None` if it may be drawn now.
    pub(super) fn wait(&self, last_tick: Instant) -> Option<Duration> {
        let left = match self.frame.waiting {
            None if self.trusted => Duration::ZERO,
            Some(since) if self.trusted && since.elapsed() < MISSED_FRAME => {
                MISSED_FRAME.saturating_sub(since.elapsed())
            }
            // Nothing is being shown, for example on another virtual terminal.
            Some(_) if self.trusted => MISSED_FRAME.saturating_sub(last_tick.elapsed()),
            _ => ANIM_TICK.saturating_sub(last_tick.elapsed()),
        };
        (!left.is_zero()).then_some(left)
    }
}
