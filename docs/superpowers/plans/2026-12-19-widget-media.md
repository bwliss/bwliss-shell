# Desktop media controls implementation plan

**Goal:** make the desktop player respond to clicks, drags and playback changes.

**Architecture:** emit logical hit rectangles alongside the widget display list. Route Wayland events through a small gesture state machine. Wake the status worker on player changes.

**Tech stack:** Rust, SCTK, playerctl, MPRIS, wgpu.

**Spec:** `todos.txt`, desktop widgets, and `../references/lucid-frozen/quickshell/lucidwidgets/MediaWidget.qml`.

## Global constraints

Keep Lucid read-only, use the isolated harness, and leave the live session and git index alone.

## Review focus

Check play over cover, unknown lengths, release outside a button, dragging beyond the rail and switching tracks during a drag.

### 1. Geometry and input

- [x] Test the shape widget's control bounds and missing duration in `src/widget_paint.rs`.
- [x] Transform `MediaTarget` rectangles with the same zoom as the artwork. Pass them through `src/widget_layer.rs` to `src/wayland.rs`.
- [x] Test cancellation, overlapping controls and clamped seeking in `src/widget_layer/input.rs`. Apply Lucid's 350/500/650 ms transitions and reduced motion.

### 2. Playback

- [x] Wire transport, absolute position and raise in `src/status.rs`. Test media refresh independently of the system poll.
- [x] Run `cargo test --offline --locked --lib --bin bwliss-shell --bin bwlissctl`, then `cargo build --offline --locked` and `BWLISS_TEST_MEDIA=1 scripts/test-nested.sh`. Record unverified interactions in `todos.txt`.
