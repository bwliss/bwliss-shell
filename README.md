<p align="center">
  <img src="assets/branding/bwliss-icon.svg" width="128" height="128" alt="">
</p>
<h1 align="center">Bwliss</h1>
<p align="center">a native Wayland shell for KitWM, inspired by Lucid</p>

Bwliss is a native Rust/wgpu Vulkan shell for KitWM. The bar, dock, launcher,
overlays, desktop widgets and Configure System are first-party Rust clients
with no QML runtime involved.

## Requirements

- KitWM with wlr-layer-shell, xdg-shell, xdg-activation and the pinned
  `KIT_INSTANCE_SIGNATURE` IPC socket.
- Linux with a hardware Vulkan adapter. CPU and software adapters are
  rejected instead of silently used.
- Rust 1.89+ and sibling checkouts of the Bwliss libraries:
  `libglint` (UI/graphics + shared effect-geometry ABI), `libsystematics`
  (local system services), `configure-system` (preferences model/pages),
  `bwliss-core` (IPC/KitWM client/date-time), `bwliss-files`,
  `bwliss-screenshot`, and `kitwm`/KitWM. See `docs/architecture.md`.

## Build and run

```sh
cargo build --release
cargo build --release -p glint --manifest-path ../libglint/Cargo.toml

export BWLISS_GLINT_LIBRARY="$PWD/../libglint/target/release/libglint.so"
./target/release/bwliss-shell
```

`BWLISS_GLINT_LIBRARY` must be an absolute path to `libglint.so`.
When unset, Bwliss uses `/usr/local/lib/libglint.so`. A missing library,
wrong ABI or relative path fails at startup with a diagnostic; there is no
fallback to a private copy of the geometry math.

Control the running instance for the current `WAYLAND_DISPLAY`:

```sh
bwlissctl settings toggle|open|close
bwlissctl settings show <page>
bwlissctl launcher toggle|open|close
bwlissctl wallpaper next|prev
bwlissctl screenshot
bwliss-files [directory]
bwlissctl files open|close
bwlissctl overview toggle|close
bwlissctl session toggle|open|close
bwlissctl switcher next|prev
bwlissctl lock|unlock
```

Configure System pages are `general`, `appearance`, `bar`, `dock`,
`launcher`, `compositor`, `notifications` and `about`. Bwliss stores its
preferences in `$XDG_CONFIG_HOME/bwliss/preferences.json` (or
`$HOME/.config/bwliss/preferences.json`). Values written there overlay the
read-only Lucid configuration instead of modifying Lucid's files. An
unreadable preferences file is left untouched while the process runs with
defaults.

## What works now

- Lucid full-width translucent glass bar (with the compact/island fallback)
  on the top layer for one display: start mark, live KitWM workspaces,
  media capsule, system tray pile, stacked clock/date/weather, notification
  bell with count/dot and DND state, keyboard layout and Wi-Fi, Bluetooth,
  volume, microphone and battery modules. Workspaces stream from Kit's
  `watch all-tags` stream with a polling fallback, use Lucid focus shape
  morphs, per-slot hover growth and wheel cycling.
- Liquid glass follows Lucid's `1 - blur * 0.85` alpha over KitWM's live
  layer backdrop blur for the bar, dock, launcher and Configure System.
- Floating dock with themed SVG/PNG icons, independent pinned/running row
  magnification, cumulative reflow, 140 ms energy fades, hover swell/lift,
  press squash, running indicators, launch bounce and click-through outside
  its visible shell. Configure System > Dock controls dock visibility,
  island/notch style, icon size/padding/spacing/radius/bottom margin, hover
  strength, magnification amount/reach, icon tiles and accent tinting.
- Native Spotlight-style launcher: dock-origin 480 ms morph, mode bar for
  Apps, Commands, Clipboard, Wallpapers, Themes and Power, prefixes for web
  search (`?`), shell commands (`$`) and emoji (`:`), Recent/Frequent/All
  grouping, clipboard/cliphist, wallpaper and theme pickers, web/URL rows,
  power confirmation, keyboard/pointer navigation and structured Configure
  System > Launcher panel controls.
- Configure System xdg-toplevel with General, Appearance, Glass, Bar, Dock,
  Launcher, Compositor, Notifications and About pages: logo tint, wallpaper
  cycling, UI/font size, corner rounding, motion speed, bar layout and
  module switches, notification card/popup controls, and KitWM/Hyprland
  compositor guidance. Pages use Material 3 Expressive controls and scroll
  with the wheel. Knobs persist atomically and apply without restarting.
- Wallpaper cycling from Configure System > General or `bwlissctl wallpaper
  next|prev`. Bwliss honours `wallpaperFolder` overrides, scans
  `~/Pictures/Wallpapers` and `~/Pictures/wallpapers` by default, then runs
  the Lucid `set-wallpaper.sh` script (`$BWLISS_WALLPAPER_SCRIPT` or
  `~/.config/hypr/scripts/wallpaper/set-wallpaper.sh`). The script applies
  awww transitions and regenerates matugen colours; Bwliss reads the full
  role palette from `quickshell/matugen.json` and the `bwliss/matugen.json`
  override, keeping the last valid palette across torn writes.
- Native Lucid Control Centre overlay opened from the bar's system cluster:
  volume and microphone sliders with mute, Wi-Fi/Bluetooth/DND toggles,
  now-playing transport, CPU/memory/disk/battery ring gauges and quick
  actions (Configure System, lock, suspend, two-step power off) over
  allowlisted commands.
- Native on-screen display for volume, microphone and brightness changes:
  a glass level card with Lucid's emphasized enter/hold/exit motion, a
  draggable volume/microphone track wired to `wpctl`, and sysfs brightness
  tracking (display-only).
- Files runs as `bwliss-files`, with folder browsing, places, history,
  filtering and file opening. Configure System → Glass sets the shared
  background opacity and an optional Files override, reloaded while it runs.
- Native screenshot capture via `bwlissctl screenshot`: a frozen preview
  with crosshair guides, movable and resizable selections, dimensions and a
  Material 3 Save/Copy/Cancel toolbar. Saving writes timestamped PNGs into
  `~/Pictures/Screenshots` with safe exclusive creation; copying uses
  `wl-copy` when available.
- Native media dialog anchored to the bar media capsule with cover art,
  progress, time and previous/play-pause/next; the desktop media widget
  derives its cover shape from the track title/artist hash, morphs between
  shapes when the track changes, layers play controls above artwork,
  interpolates live playback position between polls and draws Lucid's
  flowing wavy progress track. Click the cover on the shape widget to
  raise the player, use the play and skip buttons, or drag the wave to
  seek. Playback and track changes wake the status worker via `playerctl
  --follow`, with periodic polling as a fallback.
- Desktop widgets on a full-screen background layer: the seven configured
  Lucid widget types (calendar month, system tiles, media shape, visualiser
  bars, glance line, GitHub year, stacked clock) with live clock, weather,
  battery, system stats, media artwork and read-only response to matugen
  palette changes. Right-click the desktop and choose Edit Desktop to drag
  bar modules between zones or pull them off, join adjacent modules, and
  move the dock with its handle. The Bar and Dock toolbar buttons open
  full sheets on the left with module, appearance, and behaviour settings.
  Use the outline picker to preview and set a shared bar and dock colour.
  The desktop Palette widget opens the same picker for mixing and copying
  colours in Hex, RGB, or HSL.
- Native `org.kde.StatusNotifierWatcher` host, SNI item client and DBusMenu
  reader: tray panel with ordered apps, attention state, expandable menus
  and submenus; bar pile with attention mark; Activate,
  SecondaryActivate, ContextMenu and horizontal/vertical Scroll dispatch.
- Native `org.freedesktop.Notifications` daemon with bounded history,
  replacement IDs, urgency/timeouts, actions, hints, DND and unread
  tracking. Popups enter from the bar pill's geometry with Lucid's
  emphasized timings; the shade supports history scrolling, relative
  timestamps, progress bars, app-icon toggles, per-card close/actions, DND
  and Clear all, and its entry hero morphs out of the bell pill.
- Material 3 Expressive system: 35 AndroidX outlines, feature-matched cubic
  morphing through a native wgpu tessellation path, bundled Material
  Symbols, design state layers and frame-time spring motion. Token research
  lives in `docs/design/m3-expressive.md`.
- Shared `libglint.so` geometry ABI: rounded-rectangle radii are fitted by
  Glint's C ABI inside the wgpu renderer; rounded image clipping runs in
  the image shader; application icons and media covers share the bounded
  image atlas. Material 3 Expressive shapes and morphology are rendered
  with 4× MSAA and cached anti-aliased masks on shape-bearing surfaces.
- Branding uses the supplied v8 artwork. The app icon keeps its original
  gradient; the standalone mark follows the selected logo color.
- Renderer performance: shaped-text cache, bounded glyph/image atlases with
  reset recovery, dynamic idle polling, scoped font database and cached
  outlined/filled Material Symbol glyphs.

## Known limits

Still missing or partial: desktop icons, lockscreen/session lock and idle
inhibiting, overview, advanced Files operations, per-window Glass rules,
palette/colour editing, brightness OSD
writes, screenshot annotation/recording tools (only capture/save/copy are
wired), image thumbnails and grouping/reply fields in notifications, media
lyrics/wheel controls, audio-driven visualiser capture, GitHub refresh
fetching, portal/polkit handling, and the remaining Lucid Configure System
pages (Monitors, Users, Audio, Bluetooth, Network, Power, Capture, Context
Menu, Idle, Lock and Titlebar). Bar auto-hide/pop-up placement, split dock
islands, dock auto-hide/tooltips, Wi-Fi scanning, Bluetooth pairing and most
Lucid block-layout preferences are not yet implemented. Control Centre uses
the fixed default block set rather than Lucid's configurable block editor.

Only one bar and one seat are handled. Integer output scaling uses
`wl_surface.set_buffer_scale`; fractional scaling is not implemented.
Launcher terminal support requires `TERMINAL` and assumes the terminal
accepts `-e <command>`; whitespace-separated terminal flags are passed
before `-e`. Legacy `qs ipc` call compatibility is not implemented; use
`bwlissctl`.

## Credits

Bwliss is inspired by Lucid and KitWM's rendering work. Google Sans Flex is
bundled under the SIL Open Font License (see `assets/fonts/`). Material
shape geometry is ported from AndroidX `androidx.graphics.shapes`
(Apache-2.0). The Bwliss v8 icon and compact glyph were supplied by the
project owner.
