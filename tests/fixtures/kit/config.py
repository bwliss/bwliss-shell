"""Test-only Kit configuration for isolated Bwliss smoke runs.

Loaded explicitly with ``kitwm --config``. It deliberately sets no autostart
commands, no wallpaper path, no live-session socket and no absolute user path.
"""

import kitwm as kit

kit.appearance(
    workspace_count=4,
    gap_inner_horizontal=8,
    gap_inner_vertical=8,
    gap_outer_horizontal=8,
    gap_outer_vertical=8,
    border_enabled=True,
    border_width=1,
    border_radius=8,
    border_color="#5b8cff",
    border_color_unfocused="#394150",
    active_opacity=1.0,
    inactive_opacity=1.0,
)
kit.effects(open_ms=120, close_ms=100, genie_enabled=True)
# Lucid's shipped genie values (TitlebarConfig defaults): 423 ms fold is
# the original 550 ms divided by 1.3, 293 ms unfold is 480 ms divided by
# 1.64, and the funnel fractions match the shader the QML dock flies.
kit.genie(
    fold_ms=423,
    unfold_ms=293,
    lead=0.58,
    trail=0.38,
    absorb=0.60,
    curvature=0.85,
    tail_fade=0.28,
)
# Window blur off, but layer-shell glass on (matching the live config): bars,
# dock and panels must frost over the live scene beneath them in nested runs.
kit.blur(enabled=False, passes=3, radius=1.0, layers=True, noise=0.06, noise_mono=True)
kit.titlebar(
    enabled=True,
    height=32,
    radius=8,
    bg="#202631",
    fg="#f2f5fa",
    outline="#ffffff22",
    outline_width=1,
)
kit.bind("SUPER+Q", "close")
kit.apply()
