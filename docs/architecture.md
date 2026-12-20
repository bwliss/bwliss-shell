# Bwliss repository architecture

Bwliss is split into independent repositories under the private Forgejo
organization `bwliss` (`https://git.buwryy.net/bwliss/<repo>`). The expected
local layout is sibling checkouts:

| Repository | Role | Depends on |
|---|---|---|
| `libglint` | Material 3 Expressive UI/graphics library: wgpu/Vulkan scene renderer, cold shapes/morphs, typography, icons, themes, springs, widgets, layout/constraints, input/focus/hit testing, accessibility, headless PNG snapshots, `libglint.so` C ABI | crates.io deps (optional Smithay for `compositor`) |
| `libsystematics` | Local async system services: battery, network, Wi-Fi, power profiles, Bluetooth, audio, brightness, parsers, plus the freedesktop/KDE StatusNotifier tray host | `async-trait`, `zbus` |
| `bwliss-core` | Shared platform protocol code: private Unix-datagram IPC, KitWM instance client, date/time helpers | `serde_json` |
| `configure-system` | Configure System preferences model (`LookConfig`, atomic `Preferences`, declarative `PAGES`) and standalone CLI/preview renderer | `libglint`, `fontdb`, `serde_json` |
| `bwliss-files` | Standalone Bwliss Files application | `libglint`, `configure-system`, `bwliss-core`, Wayland client stack |
| `bwliss-screenshot` | Screenshot capture core (frozen frames, targeting, annotations, OCR/pins, recording, overlay draw lists) and standalone CLI | `libglint`, `configure-system`, `bwliss-core`, `cosmic-text` |
| `bwliss-shell` | Integrated native shell: bar, dock, launcher, overlays, widgets, notifications, tray UI, lockscreen, idle, polkit, media, integrated Configure System window and live capture overlay | `libglint`, `libsystematics`, `configure-system`, `bwliss-core`, `bwliss-screenshot` |
| `kitwm` | KitWM Rust/Vulkan Wayland compositor (existing history preserved); shared effect geometry comes from `libglint`. Nested host windowing uses SDL3 + Vulkan; the legacy Smithay/winit GLES fallback is opt-in via `--features winit-gles` | `libglint` (`compositor` feature), SDL3, Smithay pinned rev |

Online integrations (GitHub fetch, weather download, media artwork URLs) stay
in `bwliss-shell`; `libsystematics` only handles local system interactions.

## What is extracted and integrated

- `libglint` owns the renderer, shapes, typography, icons, themes, motion,
  design tokens, widgets, layout and input/accessibility systems used by all
  Bwliss apps. The shell consumes it via path dependency and re-exports the
  modules for existing composition code. The headless `glint-render` tool
  exercises real fonts/icons/shapes and interaction snapshots.
- `libsystematics` owns the tray backend (D-Bus StatusNotifier host/client)
  used by the shell, the battery/audio/network/Bluetooth/brightness parsers
  used by shell status/OSD, and async service traits (`BatteryService`,
  `NetworkService`, `WifiService`, `PowerProfileService`, `BluetoothService`,
  `AudioService`, `BrightnessService`). The shell OSD writes brightness through
  `BrightnessService::set_display`.
- `bwliss-core` owns the shell's IPC and KitWM client; shell and Files both
  consume it.
- `configure-system` owns `look`, `preferences` and `prefs_schema`; the shell
  re-exports these modules, and the standalone CLI edits the same preferences
  file and renders real page previews with Glint.
- `bwliss-files` builds and tests from its own repository without depending
  on `bwliss-shell`.
- `bwliss-screenshot` owns the reusable capture/overlay-state core; the shell
  re-exports it (`bwliss_screenshot::screenshot`) and keeps the Wayland overlay
  surface host.

## Remaining extraction work (exact next steps)

1. **Configure System standalone window**: move the Wayland xdg-toplevel
   host (`wayland/settings.rs`), scene composition (`render/paint/settings_*`,
   `pref_page.rs`, `preferences` interactions) and its tests from
   `bwliss-shell` into the `configure-system` binary; keep the library as the
   shared config API. The CLI and preferences model already work independently.
2. **Bwliss Screenshot standalone overlay**: move the Wayland overlay surface
   host (`src/screenshot_view.rs`, `src/wayland/capture.rs`) into
   `bwliss-screenshot`, wiring the CLI capture path to the interactive overlay
   and pins. The core state machine, annotations, OCR and draw lists already
   build and test in the separate repository.
3. **KitWM SDL3 nested verification**: the default nested backend now opens
   an SDL3 window and presents through Vulkan WSI without winit; the old
   Smithay winit/GLES backend remains behind the `winit-gles` feature for
   machines without hardware Vulkan. Verify a full nested Wayland session
   (input, resize, first frame) and DRM session, then update any stale
   local install scripts outside the repository.
4. **Shell-specific system services**: `status.rs` media/lyrics/visualiser and
   polkit/notification daemons remain in the shell; later split local media
   status into `libsystematics` only if it stays local, while online metadata
   stays out.
