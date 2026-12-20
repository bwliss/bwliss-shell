# Material 3 Expressive — design & implementation reference for Bwliss

Evidence-backed token reference derived primarily from AndroidX Compose
Material 3 source code, mapped onto the Bwliss native Rust/wgpu shell.
Written so an implementer can build tokens, components and motion without
re-deriving values from marketing pages.

> **How to read this document.** Every numeric claim is tagged by provenance:
>
> - **[TOK]** — exact value read from an AndroidX token/source file (file,
>   symbol and commit in §11). Treat as source of truth.
> - **[OFF]** — official Material guidance on m3.material.io / Android
>   Developers (accessed 2026-12-18; see §11.3 for access notes).
> - **[INF]** — inference / composition guidance for Bwliss specifically.
>   Plausible, but *not* an M3 token. Never quote these as Material values.
> - **[BWL]** — observed Bwliss code state (file inspected read-only).

---

## 0. Provenance, snapshot, and how the research was done

| Item | Value |
|---|---|
| AndroidX checkout | `androidx/androidx`, branch `androidx-main`, commit `76d3cab9d8df4fbe186c49e98319aa6c94dcd5e0`, committer date 2026-12-18T10:33:27Z [TOK] |
| Token corpus downloaded | All 132 files in `compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/tokens/` plus `MotionScheme.kt`, `ColorScheme.kt`, `Shapes.kt`, `Typography.kt`, `MaterialShapes.kt`, `Surface.kt`, `MaterialTheme.kt`, `FloatingNavigationBar.kt`, `ShortNavigationBar.kt`, `NavigationTransitions.kt`, `AlertDialog.kt`, `Snackbar.kt`, `compose-material-3-documentation.md`, `ExperimentalMaterial3ExpressiveApi.kt` [TOK] |
| Token "VERSION" stamps | Most generated token files carry `// VERSION: 41.1.19`; `ColorLightTokens.kt`/`ColorDarkTokens.kt` carry `// VERSION: v0_210` [TOK] |
| Material Color Utilities (MCU) | `material-foundation/material-color-utilities@e7dd2e6b54aa20d9a820aa11598a020e04ff9aa1` (main, 2026-12-10) for `dynamic_scheme.ts`, `color_spec_2021.ts`, `core_palette.ts` [TOK] |
| m3.material.io pages | JavaScript SPA — body text could not be scraped directly with curl; content was confirmed via official-page search excerpts dated 2026-12-18 (§11.3). Token numbers were *not* taken from these pages where source exists. |
| Git access note | `git clone https://github.com/androidx/androidx.git` failed in this environment (DNS resolution failure for git transport); all files above were fetched successfully over HTTPS raw/API from the same commit. No values were invented to fill gaps. |
| Bwliss code snapshot | Inspected read-only 2026-12-18 ≈11:03 GMT. The working tree was **actively changing during research** (`src/theme.rs` rewritten ≈10:54, `src/render/paint.rs` ≈11:03); the repo has no commits yet (`git log` fatal: branch `main` has no commits). Line numbers below are snapshot-approximate; re-grep symbol names before editing. |
| Units | `dp`/`sp` from Android tokens are treated as Bwliss *logical pixels* at output scale 1.0 [INF]. With integer Wayland buffer scale >1, Bwliss already multiplies logical→physical in the renderer [BWL]. |

License: AndroidX Compose Material 3 and MCU are **Apache-2.0** (file
headers: "Licensed under the Apache License, Version 2.0"). Short excerpts
are reproduced in §11.4 under that licence. Bwliss itself is MIT
(`Cargo.toml`) and bundles Google Sans Flex under SIL OFL 1.1
(`assets/fonts/OFL-GoogleSansFlex.txt`) [BWL].

### The 10 findings that matter most for Bwliss

1. **Expressive ≠ a new colour system.** In source, `MaterialExpressiveTheme`
   defaults to `expressiveLightColorScheme()` + `MotionScheme.expressive()`
   + the *same* `Shapes()`/`Typography()` defaults; the only colour delta vs
   baseline light is `on*Container` tone 30 instead of 10. Dark mode reuses
   `darkColorScheme()` unchanged [TOK: `MaterialTheme.kt`, `ColorScheme.kt`].
   → Bwliss gets "expressive" mostly from **motion + shape morph + emphasized
   type**, not from repainting the palette.
2. **Motion is springs now, not tweens.** Six springs (spatial/effects ×
   fast/default/slow) per scheme; effects springs are identical in both
   schemes (ζ=1.0, critically damped, k=3800/1600/800), spatial springs differ
   (expressive ζ=0.6–0.8 underdamped/overshoot; standard ζ=0.9) [TOK:
   `ExpressiveMotionTokens.kt`, `StandardMotionTokens.kt`, `MotionScheme.kt`].
3. **Bwliss's only animation today is one 160 ms cubic-out tween** for the
   settings switch at a 33 ms (~30 Hz) tick [BWL: `wayland.rs`
   `SWITCH_ANIM`/`TICK`, `App::tick`]. At a 120 Hz display this caps motion
   smoothness regardless of easing choice — raise the animation tick or drive
   springs from frame callbacks (P1, §9.4).
4. **State-layer opacities are fixed tokens:** hover 8%, focus 10%, pressed
   10%, dragged 16%, disabled content 38% [TOK: `StateLayerTokens.kt`].
   Bwliss currently uses hover 8% ✓, pressed **13%** ✗, plus an invented
   5% "soft" [BWL: `paint.rs` `Palette::state_pressed/state_soft`].
5. **Shape scale gained three radii in Expressive:** Large Increased 20dp,
   Extra-Large Increased 32dp, Extra-Extra-Large 48dp; `Full` is now
   `CornerSize(100%)`, not "50% of size" [TOK: `ShapeTokens.kt`, `Shapes.kt`;
   OFF shape page]. Bwliss's ubiquitous 26–28px radii are *between* tokens —
   snap cards/pane to 28dp (XL) or 32dp (XL-increased) deliberately.
6. **The 35-shape library is morph geometry, not squircle.** `MaterialShapes`
   are `RoundedPolygon`s (e.g. `Square` = rounded square, corner rounding
   0.15) morphable via `Morph` [TOK: `MaterialShapes.kt`]. Nothing in
   `ShapeTokens.kt` is a superellipse. A "squircle" SDF in Bwliss would be a
   Bwliss extension, not an M3 token (§4.4).
7. **Emphasized type already exists and is weight-only.** All 15 roles have
   `*Emphasized` variants identical in size/line-height/tracking; weights go
   Regular→Medium (display/headline/title-large/body) or Medium→Bold
   (label/title-medium/title-small) [TOK: `TypeScaleTokens.kt`, `Typography.kt`].
   Bwliss `TextItem` carries raw `size`+`weight` only — no role, no line-height,
   no tracking — and the renderer forces `line-height = 1.32 × size` [BWL].
8. **Bwliss's matugen wiring is now nearly complete at the data layer.**
   `ThemePalette` holds 36 roles with per-role fallback overlay from
   `quickshell/matugen.json` then `bwliss/matugen.json` [BWL: `theme.rs`].
   Missing vs the 48-role `ColorScheme`: `background`, `onBackground` and all
   12 `*Fixed*` roles; the paint-layer `Palette` struct consumes only 17
   fields (no secondary/tertiary/inverse families yet) [BWL].
9. **The renderer cannot clip, shadow, blur, or interleave.** `Scene` always
   paints rects → marks → glyphs in that fixed order; there is no per-item
   clip/scissor, transform, elevation shadow or backdrop blur [BWL:
   `render.rs` `Scene`, `render_frame`, `RECT_WGSL` rounded-box SDF only].
   Menus/sheets/tooltips that must draw *over* text, and any elevation
   shadow, are blocked until painter order + clipping exist (P2, §9.5).
10. **Text is re-shaped every frame for every item** (new cosmic-text
    `Buffer` per `TextItem` per frame) and the glyph atlas has no eviction
    [BWL: `render.rs` `prepare_frame`]. At 120 Hz this is the first perf
    cliff to fix before adding spring-driven redraws (§9.6).

---

## 1. Material 3 Expressive: philosophy and differences from baseline M3

### 1.1 What Expressive is (and is not)

- **[OFF]** "Material 3 Expressive is an evolution of the Material 3 design
  system… Expressive isn't a new version of the system. We're not deprecating
  M3, and this isn't 'M4.'" (m3.material.io blog, *Start building with
  Material 3 Expressive*, 2025-05-13).
- **[TOK]** AndroidX package doc: "Material 3 Expressive includes
  research-backed updates to theming, components, motion, typography, and
  more — all designed to help you make engaging and desirable products…
  compliments the Android 16 visual style and system UI."
  (`compose-material-3-documentation.md`).
- **[OFF]** Design intent: interfaces as "extensions of ourselves" with
  emotional impact; tactics include shape variety/tension, vibrant colour
  use, flexible typography, adaptive layout, and fluid motion. Shape and
  type are explicitly linked: "M3 shapes and Google Sans Flex share roundness
  visual attributes" (m3.material.io/styles/shape) — directly relevant to
  Bwliss, which already bundles Google Sans Flex [BWL].

### 1.2 Differences that are real in source (not marketing)

| Area | Baseline M3 (pre-Expressive) | M3 Expressive (this commit) | Evidence |
|---|---|---|---|
| Theme entry | `MaterialTheme` (colour scheme defaults to ambient; motion defaults to standard scheme in current source) | `MaterialExpressiveTheme` defaults: `expressiveLightColorScheme()`, `MotionScheme.expressive()`, `Shapes()`, `Typography()` with TODO "replace with calls to Expressive typography default" | [TOK] `MaterialTheme.kt` `MaterialExpressiveTheme` |
| Light colour scheme | `lightColorScheme()` from `ColorLightTokens` | `expressiveLightColorScheme()` = light scheme with only `onPrimaryContainer/onSecondaryContainer/onTertiaryContainer/onErrorContainer` changed to palette tone **30** (baseline: tone 10) | [TOK] `ColorScheme.kt` `expressiveLightColorScheme()` |
| Dark colour scheme | `darkColorScheme()` from `ColorDarkTokens` | Unchanged — KDoc: "For dark mode, use `darkColorScheme()`" | [TOK] `ColorScheme.kt` |
| Motion | Easing/duration token tweens (still present, now legacy) | **Motion physics**: `MotionScheme` interface with 6 spring specs; standard scheme applied by default even without expressive theme; expressive scheme = lower damping (more overshoot) | [TOK] `MotionScheme.kt`, `MotionTokens.kt`; [OFF] motion overview/how-it-works |
| Library availability | Expressive APIs were experimental/internal in 1.4.0-alpha; removed from 1.4.0 stable | `MotionScheme`, `MaterialExpressiveTheme`, emphasized Typography, increased shapes: **Added in 1.5.0** (Android Developers reference). `MaterialShapes` still carries `@ExperimentalMaterial3ExpressiveApi` in this main-branch source | [OFF] developer.android.com `MotionScheme`/`MaterialExpressiveTheme`/`MaterialShapes` reference pages; [TOK] `ExperimentalMaterial3ExpressiveApi.kt`, `MaterialShapes.kt` |
| Shapes | 5 radii (XS–XL) + Full | 10 radii (adds Large Increased, XL Increased, XXL, None as first-class) + 35-shape morph library | [TOK] `ShapeTokens.kt`, `Shapes.kt`, `MaterialShapes.kt` |
| Typography | 15 roles | 15 + 15 `*Emphasized` roles (weight bump only) | [TOK] `TypeScaleTokens.kt`, `Typography.kt` |
| Components | Baseline set | Button groups / toggle & split buttons, FAB menu, floating toolbars, short/wide navigation variants, wavy/loading indicators, segmented list items, flexible app bars | [TOK] token files §6; [OFF] 1.5.0 API-status summaries |

**Practical translation for Bwliss [INF]:** do not fork a "new expressive
palette". Keep one dark scheme (Bwliss is dark-only today), adopt the
expressive *motion scheme*, the enlarged *shape scale + morph*, emphasized
*type weights*, and the new *floating* component forms (floating toolbar /
short navigation bar / FAB menu). That is where Expressive behaviour lives
in source.

### 1.3 Colour-scheme variants (dynamic colour)

Android dynamic colour (`dynamicLight/DarkColorScheme`) builds schemes from
a wallpaper source colour via MCU variants — `SchemeTonalSpot` (default
Android 12/13), `SchemeExpressive`, `SchemeVibrant`, etc. [OFF: Android
Developers colour guide; TOK: MCU `scheme_tonal_spot.ts`/`scheme_expressive.ts`].
Tonal-spot palette construction (2021 spec) [TOK: MCU `dynamic_scheme.ts`
`DynamicSchemePalettesDelegateImpl2021`]:

| Palette | Hue | Chroma (tonal spot) |
|---|---|---|
| Primary | source hue | 36 |
| Secondary | source hue | 16 |
| Tertiary | source hue + 60° | 24 |
| Neutral | source hue | 6 |
| Neutral variant | source hue | 8 |
| Error | 25° (fixed) | 84 |

The older deprecated `CorePalette` uses chroma `max(48, c)/16/24/4/8`
[TOK: MCU `core_palette.ts`] — **do not use those numbers for new dynamic
work**; they describe the pre-DynamicScheme generation. Role→tone mapping
(primary tone 40 light / 80 dark, etc.) is given in §2. For Bwliss, matugen
already does this generation externally; Bwliss only consumes roles (§2.5,
§9.3) [BWL].

---

## 2. Colour system: roles, surfaces, elevation, state layers

### 2.1 The 48-role `ColorScheme` [TOK: `ColorScheme.kt` class `ColorScheme`]

Roles: `primary, onPrimary, primaryContainer, onPrimaryContainer,
inversePrimary, secondary, onSecondary, secondaryContainer,
onSecondaryContainer, tertiary, onTertiary, tertiaryContainer,
onTertiaryContainer, background, onBackground, surface, onSurface,
surfaceVariant, onSurfaceVariant, surfaceTint, inverseSurface,
inverseOnSurface, error, onError, errorContainer, onErrorContainer,
outline, outlineVariant, scrim, surfaceBright, surfaceDim,
surfaceContainer, surfaceContainerHigh, surfaceContainerHighest,
surfaceContainerLow, surfaceContainerLowest`, plus the 12 fixed roles
`primaryFixed, primaryFixedDim, onPrimaryFixed, onPrimaryFixedVariant,
secondaryFixed, secondaryFixedDim, onSecondaryFixed, onSecondaryFixedVariant,
tertiaryFixed, tertiaryFixedDim, onTertiaryFixed, onTertiaryFixedVariant`.

Fixed roles are identical in light and dark (they do not invert) — use them
for content that must keep its colour across modes (e.g. chips on varying
backgrounds) [TOK: `ColorLightTokens.kt` vs `ColorDarkTokens.kt`].

### 2.2 Baseline scheme values (light/dark token → palette → hex) [TOK]

Baseline palettes are the built-in purple/grey `PaletteTokens`. Hex below is
`PaletteTokens` verbatim. Expressive light `on*Container` deltas noted with †.

| Role | Light [TOK] | Dark [TOK] |
|---|---|---|
| primary | Primary40 `#6750A4` | Primary80 `#D0BCFF` |
| onPrimary | Primary100 `#FFFFFF` | Primary20 `#381E72` |
| primaryContainer | Primary90 `#EADDFF` | Primary30 `#4F378B` |
| onPrimaryContainer | Primary10 `#21005D` †expr: Primary30 `#4F378B` | Primary90 `#EADDFF` |
| inversePrimary | Primary80 `#D0BCFF` | Primary40 `#6750A4` |
| secondary | Secondary40 `#625B71` | Secondary80 `#CCC2DC` |
| onSecondary | Secondary100 `#FFFFFF` | Secondary20 `#332D41` |
| secondaryContainer | Secondary90 `#E8DEF8` | Secondary30 `#4A4458` |
| onSecondaryContainer | Secondary10 `#1D192B` †30 `#4A4458` | Secondary90 `#E8DEF8` |
| tertiary | Tertiary40 `#7D5260` | Tertiary80 `#EFB8C8` |
| onTertiary | Tertiary100 `#FFFFFF` | Tertiary20 `#492532` |
| tertiaryContainer | Tertiary90 `#FFD8E4` | Tertiary30 `#633B48` |
| onTertiaryContainer | Tertiary10 `#31111D` †30 `#633B48` | Tertiary90 `#FFD8E4` |
| error | Error40 `#B3261E` | Error80 `#F2B8B5` |
| onError | Error100 `#FFFFFF` | Error20 `#601410` |
| errorContainer | Error90 `#F9DEDC` | Error30 `#8C1D18` |
| onErrorContainer | Error10 `#410E0B` †30 `#8C1D18` | Error90 `#F9DEDC` |
| background | Neutral98 `#FEF7FF` | Neutral6 `#141218` |
| onBackground | Neutral10 `#1D1B20` | Neutral90 `#E6E0E9` |
| surface | Neutral98 `#FEF7FF` | Neutral6 `#141218` |
| onSurface | Neutral10 `#1D1B20` | Neutral90 `#E6E0E9` |
| surfaceVariant | NeutralVariant90 `#E7E0EC` | NeutralVariant30 `#49454F` |
| onSurfaceVariant | NeutralVariant30 `#49454F` | NeutralVariant80 `#CAC4D0` |
| surfaceTint | = primary | = primary |
| inverseSurface | Neutral20 `#322F35` | Neutral90 `#E6E0E9` |
| inverseOnSurface | Neutral95 `#F5EFF7` | Neutral20 `#322F35` |
| outline | NeutralVariant50 `#79747E` | NeutralVariant60 `#938F99` |
| outlineVariant | NeutralVariant80 `#CAC4D0` | NeutralVariant30 `#49454F` |
| scrim | Neutral0 `#000000` | Neutral0 `#000000` |
| surfaceBright | Neutral98 `#FEF7FF` | Neutral24 `#3B383E` |
| surfaceDim | Neutral87 `#DED8E1` | Neutral6 `#141218` |
| surfaceContainerLowest | Neutral100 `#FFFFFF` | Neutral4 `#0F0D13` |
| surfaceContainerLow | Neutral96 `#F7F2FA` | Neutral10 `#1D1B20` |
| surfaceContainer | Neutral94 `#F3EDF7` | Neutral12 `#211F26` |
| surfaceContainerHigh | Neutral92 `#ECE6F0` | Neutral17 `#2B2930` |
| surfaceContainerHighest | Neutral90 `#E6E0E9` | Neutral22 `#36343B` |
| primaryFixed / Dim | Primary90 `#EADDFF` / Primary80 `#D0BCFF` | same |
| onPrimaryFixed / Variant | Primary10 `#21005D` / Primary30 `#4F378B` | same |
| secondaryFixed / Dim | Secondary90 `#E8DEF8` / Secondary80 `#CCC2DC` | same |
| onSecondaryFixed / Variant | Secondary10 `#1D192B` / Secondary30 `#4A4458` | same |
| tertiaryFixed / Dim | Tertiary90 `#FFD8E4` / Tertiary80 `#EFB8C8` | same |
| onTertiaryFixed / Variant | Tertiary10 `#31111D` / Tertiary30 `#633B48` | same |

Source files: `tokens/ColorLightTokens.kt`, `tokens/ColorDarkTokens.kt`
(each role = `get() = PaletteTokens.<Family><Tone>`), hex from
`tokens/PaletteTokens.kt`. `lightColorScheme()`/`darkColorScheme()` in
`ColorScheme.kt` wire these token defaults 1:1.

### 2.3 Surface-container hierarchy & elevation

Dark container ladder (lowest→highest) [TOK]: `surfaceContainerLowest`
N4 `#0F0D13` < `surfaceContainerLow` N10 `#1D1B20` < `surfaceContainer`
N12 `#211F26` < `surfaceContainerHigh` N17 `#2B2930` <
`surfaceContainerHighest` N22 `#36343B`; base `surface` N6 sits between
lowest and low. Light ladder inverts: 100/96/94/92/90 around surface 98.

Elevation levels [TOK: `ElevationTokens.kt`]: **Level0=0dp, Level1=1dp,
Level2=3dp, Level3=6dp, Level4=8dp, Level5=12dp.** Elevation no longer
tints surfaces by overlay in the container-role world; the legacy helper
still exists [TOK: `ColorScheme.kt` `surfaceColorAtElevation`]:

```kotlin
val alpha = ((4.5f * ln(elevation.value + 1)) + 2f) / 100f
return surfaceTint.copy(alpha = alpha).compositeOver(surface)
```

i.e. ≈5.1% @1dp, 8.2% @3dp, 10.8% @6dp, 11.9% @8dp, 13.5% @12dp (derived
arithmetically from that formula). **Prefer explicit container roles over
computing tonal overlays** [INF] — every component token in §6 names a
container role directly. Scrim for modals: `ScrimTokens.ContainerOpacity =
0.32` over `scrim` (black) [TOK].

### 2.4 State layers, outlines, disabled [TOK]

`StateLayerTokens.kt`: `HoverOpacity=0.08`, `FocusOpacity=0.10`,
`PressedOpacity=0.10`, `DraggedOpacity=0.16`, `DisabledOpacity=0.38`.
Mechanics [OFF: m3.material.io/foundations/interaction/states/state-layers]:
a state layer is a semi-transparent overlay in the *content* ("on") colour
over the container, under the content; only one state layer at a time;
state-layer visual size is typically 40dp inside a 48dp target. Disabled
components commonly use container at 10–12% opacity and content at 38%
(see per-component tokens in §6). divider/outline widths: `DividerTokens`
thickness 1dp, colour `outlineVariant` [TOK].

On-colour pairing rule [OFF]: container `secondaryContainer` pairs with
content/state-layer colour `onSecondaryContainer`, `surface` pairs with
`onSurface`, etc. Bwliss's current `state_hover()` = `onSurface @ 8%` over
any pill is correct only where content colour is `onSurface` [BWL/INF].

### 2.5 Bwliss status [BWL]

- `ThemePalette` (`src/theme.rs`): 36 roles incl. `source_color` and
  `shadow`; defaults are a *warmed dark* scheme — e.g. `primary #FFB894`,
  `on_primary #4A2414`, `surface #141118`, `surface_container #211C28`,
  `surface_container_highest #36303D`, `on_surface #E9E0E8`,
  `on_surface_variant #CDC3CD`, `outline #978E99`,
  `outline_variant #4A434F`, `scrim #07060B`. Tones track the dark ladder
  above closely in luminance (surface #141118 ≈ Neutral6 #141218) but hue
  is shifted toward aubergine/peach — a deliberate brand variant, not the
  baseline purple. **Keep it; map by role, not by hex.**
- Matugen overlay: `refresh()` reads
  `$XDG_CACHE_HOME/quickshell/matugen.json` then `bwliss/matugen.json`,
  per-role `#RRGGBB` parse with fallback-to-previous per role, 64 KiB cap
  [BWL]. This matches the M3 role model correctly; extend the accepted key
  set with §2.1's missing roles (P0, §10).
- Paint-layer `Palette` (`src/render/paint.rs`): consumes only surface,
  5 containers, on-surface pair, outlines, primary family, error, scrim.
  Secondary/tertiary/inverse/surfaceVariant/bright/dim/tint roles exist in
  `ThemePalette` but are unused by paint code yet [BWL].
- Bar pill fill is `surface_container @ 0.96` alpha over a transparent
  layer surface [BWL: `Palette::from_theme`, `container: rgba(...,0.96)`]
  — a translucency choice with no backdrop blur behind it (§9.5).

---

## 3. Typography

### 3.1 Type scale tokens [TOK: `TypeScaleTokens.kt`]

Weights: Regular=Normal(400), Medium(500), Semibold(600), Bold(700)
[TOK: `TypefaceTokens.kt`]. Brand roles use `TypefaceTokens.Brand`, plain
roles `Plain` — both `FontFamily.SansSerif` in Android tokens, with
`VariableBrand = VariablePlain = "Roboto Flex"` constants [TOK]. Tracking
is in `sp` (Android) → treat as px at scale 1 for Bwliss [INF].

| Role | Font | Size | Line height | Tracking | Weight |
|---|---|---|---|---|---|
| displayLarge | Brand | 57sp | 64sp (−0.25 trk) | −0.25sp | Regular |
| displayMedium | Brand | 45sp | 52sp | 0 | Regular |
| displaySmall | Brand | 36sp | 44sp | 0 | Regular |
| headlineLarge | Brand | 32sp | 40sp | 0 | Regular |
| headlineMedium | Brand | 28sp | 36sp | 0 | Regular |
| headlineSmall | Brand | 24sp | 32sp | 0 | Regular |
| titleLarge | Brand | 22sp | 28sp | 0 | Regular |
| titleMedium | Plain | 16sp | 24sp | 0.15sp | Medium |
| titleSmall | Plain | 14sp | 20sp | 0.1sp | Medium |
| bodyLarge | Plain | 16sp | 24sp | 0.5sp | Regular |
| bodyMedium | Plain | 14sp | 20sp | 0.25sp | Regular |
| bodySmall | Plain | 12sp | 16sp | 0.4sp | Regular |
| labelLarge | Plain | 14sp | 20sp | 0.1sp | Medium |
| labelMedium | Plain | 12sp | 16sp | 0.5sp | Medium |
| labelSmall | Plain | 11sp | 16sp | 0.5sp | Medium |

Line-height ratios worth noting: displayLarge 64/57≈1.12, bodyLarge
24/16=1.5, labelSmall 16/11≈1.45 [derived from table above].

### 3.2 Emphasized roles [TOK]

`*Emphasized` exists for all 15 roles in both `TypeScaleTokens.kt` and the
public `Typography` class (`displayLargeEmphasized` … `labelSmallEmphasized`).
**Size, line-height and tracking are unchanged**; only weight changes:

- Regular→Medium: display*, headline*, titleLarge, body*
- Medium→Bold: titleMedium, titleSmall, label* (label emphasized = Bold 700)

[TOK: e.g. `DisplayLargeEmphasizedWeight = WeightMedium`,
`LabelLargeEmphasizedWeight = WeightBold`.] The file carries
`// TODO update with the generated tokens once available` above the
emphasized block — values are hand-maintained placeholders equal to base
metrics with bumped weight [TOK].

### 3.3 Mapping to Bwliss / Google Sans Flex [BWL→INF]

Bwliss bundles `assets/fonts/GoogleSansFlex.ttf` (557 KiB) and loads it via
cosmic-text `FontSystem` [BWL: `render.rs` `BUNDLED_SANS`, `Fonts::new`].
Verified variable-font axes in the bundled file (fontTools `fvar`):
`opsz 6–144 (default 18)`, `wght 1–1000 (default 400)`,
`ROND 0–100 (default 0)` [BWL, measured].

Current Bwliss text plumbing [BWL]: `TextItem {x,y,text,size(px),weight(u16),
color,family,anchor,max_width}`; renderer sets cosmic-text
`Metrics::new(size, size×1.32)` and `Attrs.weight(Weight(w))` — **no role,
no per-role line-height, no letter-spacing, no variation-axis selection**
is plumbed today.

Recommended mapping [INF, P0→P1]:

| M3 role group | Bwliss `size` | `weight` | Line height | opsz | ROND |
|---|---|---|---|---|---|
| display/headline/titleLarge (Brand) | role size | 400 (500 emphasized) | role LH | auto ≈ size (clamp 6–144) | experiment 40–70 for expressive roundness; 0 = neutral default |
| titleMedium/Small, body*, label* (Plain) | role size | per §3.1/3.2 | role LH | auto ≈ size | same axis policy as Brand for cohesion |

Caveats: (1) confirm whether pinned cosmic-text 0.18 exposes variation
settings / letter-spacing through `Attrs` before designing around them —
the current code path does not set them; (2) Material's own shape guidance
links Google Sans Flex roundness to M3 shapes [OFF §1.1], which supports
trying ROND>0, but **no M3 token specifies a ROND value** — any chosen value
is a Bwliss brand decision; (3) `text_vcenter` in Bwliss centres using the
1.32 factor [BWL: `render.rs` `LINE_HEIGHT_FACTOR`, `line_height()`] —
switching to per-role LH changes every centred label's baseline; do it in
one pass with the type-role struct (§9.2).

---

## 4. Shapes

### 4.1 Corner-radius scale [TOK: `ShapeTokens.kt`, `Shapes.kt`]

| Token (`Shapes` member) | Value | Typical default use (KDoc in `Shapes.kt`) |
|---|---|---|
| `none` | `RectangleShape` (0) | bottom app bar, fullscreen search view |
| `extraSmall` | `RoundedCornerShape(4dp)` | snackbars, menus, text fields, autocomplete |
| `small` | `RoundedCornerShape(8dp)` | chips, *pressed* buttons/icon-buttons |
| `medium` | `RoundedCornerShape(12dp)` | cards, small FAB |
| `large` | `RoundedCornerShape(16dp)` | FAB, extended FAB, navigation drawer |
| `largeIncreased` | `RoundedCornerShape(20dp)` | medium FAB (Expressive addition) |
| `extraLarge` | `RoundedCornerShape(28dp)` | large FAB, dialogs |
| `extraLargeIncreased` | `RoundedCornerShape(32dp)` | (Expressive addition) |
| `extraExtraLarge` | `RoundedCornerShape(48dp)` | (Expressive addition) |
| `full` | `CircleShape` / `CornerSize(100)` percent | buttons, icon buttons, badges, switches, sliders, search bars |

Directional variants [TOK]: `CornerExtraSmallTop`, `CornerLargeTop`,
`CornerExtraLargeTop` (top corners only — sheets/text-fields),
`CornerLargeStart`/`CornerLargeEnd` (drawer sides). `Shapes.fromToken`
maps `ShapeKeyTokens` → these members [TOK: `Shapes.kt`].

### 4.2 Expressive shape library & morph [TOK: `MaterialShapes.kt`]

35 normalized `RoundedPolygon`s: Circle, Square, Slanted, Arch, Fan, Arrow,
SemiCircle, Oval, Pill, Triangle, Diamond, ClamShell, Pentagon, Gem, Sunny,
VerySunny, Cookie4Sided, Cookie6Sided, Cookie7Sided, Cookie9Sided,
Cookie12Sided, Ghostish, Clover4Leaf, Clover8Leaf, Burst, SoftBurst, Boom,
SoftBoom, Flower, Puffy, PuffyDiamond, PixelCircle, PixelTriangle, Bun,
Heart. Built from `androidx.graphics.shapes` primitives (`circle()`,
`rectangle()`, `star()`, `CornerRounding(radius=)` with cached roundings
0.15/0.2/0.3/0.5/1.0) [TOK]. `Morph(start, end)` interpolates between two
polygons; `Morph.toPath(progress)` / `RoundedPolygon.toShape()` render them
[TOK]. Official guidance: morph communicates state change (selected,
loading, pressed), shapes are expressive/decorative — "shape is versatile,
not semantic"; don't make essential actions depend on exotic silhouettes
[OFF: m3.material.io/styles/shape, /shape-morph].

### 4.3 Shape-morphing components (where morph is built in)

- Buttons/icon-buttons: round↔square morph on press/select [TOK:
  `BaselineButtonTokens` `ContainerShapeRound=CornerFull`,
  `ContainerShapeSquare=CornerMedium`, `PressedContainerShape=CornerSmall`,
  `SelectedContainerShapeRound=CornerMedium`,
  `SelectedContainerShapeSquare=CornerFull` — i.e. press shrinks radius,
  select swaps round↔square]. Filled icon button example in talks:
  circle → square on press → circle on release [OFF: Android Developers
  M3 Expressive talk transcript via search].
- Chips: `ChipsTokens.PressedShape=CornerSmall` +
  `PressedShapeMotion=MotionSchemeKeyTokens.FastSpatial`, unselected
  `CornerMedium(12)`, selected `CornerFull` [TOK].
- List items (expressive): resting `CornerExtraSmall(4)`, hover
  `CornerMedium(12)`, pressed/focused/selected/dragged `CornerLarge(16)`,
  leading image `CornerSmall(8)` [TOK: `ListTokens` `*ExpressiveShape`].
- Standard button group uses shape morph to show press expansion [OFF:
  shape-morph page]; loading indicator morphs shapes to show progress
  [OFF].

### 4.4 "Squircle" — what Material does and doesn't say

**No superellipse/squircle token exists in the sources above.** The shape
scale is circular-arc `RoundedCornerShape(dp)`; the library's squarest
offering is `MaterialShapes.Square` ("a rounded square shape") whose
corners are `CornerRounding`-ed polygon corners, not a superellipse SDF
[TOK]. Bwliss's renderer likewise draws circular rounded boxes
(`rounded_box_sdf` in WGSL) [BWL]. → If Bwliss wants a squircle aesthetic
(e.g. settings pane, dock tiles), implement it as a **Bwliss extension
(P2)**: either (a) an SDF superellipse exponent in the rect shader, or
(b) a tessellated `RoundedPolygon`-style path for `Square`. Document the
choice as brand, not as "M3 token" [INF].

### 4.5 Bwliss status [BWL]

`Scene::round_rect/radii` clamps each radius to `min(w,h)/2`, then
`prepare_frame` re-fits radii through libglint's CSS-overlap rule
(`EffectsGeometry::fit_radii`, `src/effects.rs`) before scaling [BWL].
Current paint radii: pills = height/2 (full), pane 28 (= XL token ✓),
cards 26 (between L-inc 20 and XL 28 — pick one), grouped rows 26/6,
launcher panel 28, search pill full, nav-rail active pill 25/50px circles
[INF gaps in §10]. No morph exists yet — radius is a static per-item field,
so morph = animate `radii` (and rect) through the motion engine (§9.4).

---

## 5. Motion

### 5.1 Motion schemes and spring tokens [TOK]

Interface: `MotionScheme` with `default/fast/slow × spatial/effects`
`FiniteAnimationSpec<T>`; companions `MotionScheme.standard()` /
`.expressive()` [TOK: `MotionScheme.kt`]. Specs are Compose `spring(dampingRatio, stiffness)`
(mass = 1 by construction in Compose's spring spec). Official token names
(web): `md.sys.motion.spring.{fast,default,slow}.{spatial,effects}` under
the scheme chosen at product level [OFF: motion how-it-works].

| Spring | Expressive ζ / k [TOK] | Standard ζ / k [TOK] | ω₀=√k (derived) |
|---|---|---|---|
| fast spatial | **0.6 / 800** | 0.9 / 1400 | 28.3 / 37.4 rad·s⁻¹ |
| default spatial | **0.8 / 380** | 0.9 / 700 | 19.5 / 26.5 rad·s⁻¹ |
| slow spatial | **0.8 / 200** | 0.9 / 300 | 14.1 / 17.3 rad·s⁻¹ |
| fast effects | 1.0 / 3800 | 1.0 / 3800 | 61.6 rad·s⁻¹ |
| default effects | 1.0 / 1600 | 1.0 / 1600 | 40.0 rad·s⁻¹ |
| slow effects | 1.0 / 800 | 1.0 / 800 | 28.3 rad·s⁻¹ |

Files: `tokens/ExpressiveMotionTokens.kt`
(`SpringFastSpatialDamping=0.6f`, `SpringFastSpatialStiffness=800.0f`, …),
`tokens/StandardMotionTokens.kt`. ζ=1.0 ⇒ critically damped ⇒ **no
overshoot** (colour/opacity). ζ=0.6–0.8 ⇒ underdamped ⇒ overshoot/bounce
(spatial). ζ=0.9 ⇒ near-critical, minimal bounce. These are the *only*
motion numbers a Bwliss implementer needs for component animation [INF].

Usage guidance [OFF: motion how-it-works + M3 Expressive motion blog]:
most motion = default speed; small components (switches, buttons) = fast
spatial + fast effects; partially-screen-covering (bottom sheet, expanded
rail) = default spatial; full-screen = slow. "All component motion is
driven by two tokens: expressive fast spatial and expressive fast effects"
(for small interactive components) [OFF].

### 5.2 Legacy easing & duration tokens (fallback / transitions) [TOK]

`MotionTokens.kt` (still shipped; m3 site: easing/duration "can be ignored"
for new physics-system work, still used for transitions) [OFF: motion specs].

Durations (ms): Short1–4 = 50/100/150/200; Medium1–4 = 250/300/350/400;
Long1–4 = 450/500/550/600; ExtraLong1–4 = 700/800/900/1000.

Cubic-bezier easings (x1,y1,x2,y2):

| Token | Curve |
|---|---|
| Emphasized | (0.2, 0.0, 0.0, 1.0) |
| EmphasizedDecelerate | (0.05, 0.7, 0.1, 1.0) |
| EmphasizedAccelerate | (0.3, 0.0, 0.8, 0.15) |
| Standard | (0.2, 0.0, 0.0, 1.0) — identical numbers to Emphasized in source |
| StandardDecelerate | (0.0, 0.0, 0.0, 1.0) |
| StandardAccelerate | (0.3, 0.0, 1.0, 1.0) |
| Legacy | (0.4, 0.0, 0.2, 1.0); LegacyDecelerate (0,0,0.2,1); LegacyAccelerate (0.4,0,1,1) |
| Linear | (0,0,1,1) |

Note the Android `pathInterpolator` for Emphasized is a multi-segment path
approximating the same intent [OFF: easing-and-duration tokens-specs];
Compose source simply uses `CubicBezierEasing(0.2,0,0,1)` [TOK].

**Official spring→curve conversions** (for platforms without springs;
m3.material.io motion specs) [OFF]:

| Spring | Web curve (bezier) | Duration |
|---|---|---|
| Expressive fast spatial | 0.42, 1.67, 0.21, 0.90 | 350ms |
| Expressive default spatial | 0.38, 1.21, 0.22, 1.00 | 500ms |
| Expressive slow spatial | 0.39, 1.29, 0.35, 0.98 | 650ms |
| Expressive fast effects | 0.31, 0.94, 0.34, 1.00 | 150ms |
| Expressive default effects | 0.34, 0.80, 0.34, 1.00 | 200ms |
| Expressive slow effects | 0.34, 0.88, 0.34, 1.00 | 300ms |
| Standard fast spatial | 0.27, 1.06, 0.18, 1.00 | 350ms |
| Standard default spatial | 0.27, 1.06, 0.18, 1.00 | 500ms |
| Standard slow spatial | 0.27, 1.06, 0.18, 1.00 | 750ms |
| Standard fast/default/slow effects | same curves as expressive effects | 150/200/300ms |

Bwliss has real springs available (Rust integration is trivial, §5.4) —
prefer native springs; use these beziers only if a tween path must mimic
macOS-style non-interruptible animation [INF].

### 5.3 Navigation transition patterns [TOK: `NavigationTransitions.kt`]

- **Fade-through** (tab switches, no spatial relationship):
  outgoing fadeOut 90ms linear + scaleOut→1.05; incoming fadeIn 210ms
  (delay 90ms) linear + scaleIn from 0.8. Constants:
  `FadeOutDurationMillis=90`, `FadeInDurationMillis=210`,
  `InitialScale=0.8`, `TargetScale=1.05`.
- **Horizontal shared-axis** (hierarchy forward/back):
  slide ±20% of width (`SlideFraction=0.2`) + fade tween 90ms delay 50ms;
  predictive-back gesture phase drives offset/scale by drag progress,
  commit uses the same tween spec. Scrim alpha light 0.2 / dark 0.8 in
  this predictive-back helper (distinct from modal `ScrimTokens` 0.32).

### 5.4 Implementing springs in a frame-time solver (Bwliss recipe)

Physics (mass m=1): `x'' = −k(x − target) − 2ζ√k · x'`.

- **Integration:** semi-implicit (symplectic) Euler per step:
  `v += a·dt; x += v·dt`. Substep so `h ≤ 2ms` (at k=3800, ω≈61.6,
  ωh≈0.12 — accurate and stable); a 120 Hz frame (8.33ms) ⇒ 5 substeps;
  30 Hz tick (33ms) ⇒ 17 substeps — another reason to raise the tick (§9.4).
- **Exact option:** analytic damped-oscillator solution per segment
  (underdamped ζ<1: exponentially-decaying sinusoid; critical ζ=1:
  `(A+Bt)e^(−ωt)`). Use if frame-exact scrubbing is ever needed; Euler
  substeps are sufficient for UI [INF].
- **Retargeting:** change only `target`; keep `x` and `v`. This is the
  core spring advantage over tweens — interruption carries velocity
  [OFF: motion blog "Tween interruptions vs Spring interruptions"].
- **Gestures:** while dragging, drive `x` directly (1:1 tracking) and
  estimate release velocity `v` from recent pointer samples; on release,
  keep `v` and spring to the nearest anchor. Velocity thresholds are a
  Bwliss policy choice [INF] — M3 tokens specify springs, not fling
  thresholds.
- **Settle:** stop when `|x−target| < εx` **and** `|v| < εv` for a whole
  frame (ε values are implementation tuning, not M3 tokens; start
  εx=0.25px, εv=2px/s and tune visually) [INF].
- **Selection:** spatial props (x/y/w/h/radius/rotation/scale) →
  `*Spatial`; colour/opacity/elevation → `*Effects` (ζ=1, never overshoot
  below/above range — important for alpha/colour clamping) [TOK: MotionScheme KDoc].

Pseudocode and Rust API shape are in §9.4. **This section intentionally
does not present pseudocode as compiled Bwliss code.**

### 5.5 Reduced motion

No M3 token encodes reduced-motion; guidance is platform-level: honour the
user's reduced-motion preference by removing overshoot/travel (e.g. use
fast-effects (ζ=1) fades only, or instant state changes) [INF, §8]. There
is no standard Wayland "reduced motion" protocol; Bwliss must pick a
source (env/config/portal) — see §8.4. **Bwliss today has no reduced-motion
handling at all** [BWL: no matches for reduced-motion/preference keys in
`src/`].

---

## 6. Components: token blueprints

Conventions: **Container** = default container colour role; **Shape** =
`ShapeKeyTokens` → dp via §4.1; **Elev** = `ElevationTokens` level (§2.3);
all sizes dp (logical px at scale 1). "Label" = typography token.
Disabled default pattern (buttons): container `onSurface @ 10%`
(`DisabledContainerOpacity=0.1`), content/icon `@ 38%` [TOK: e.g.
`FilledButtonTokens`, `StateLayerTokens`]. Hover elevation +1 level on
elevated components; pressed returns to base [TOK, passim].

### 6.1 Buttons (all sizes share colour/elevation logic)

Baseline button (`BaselineButtonTokens.kt`) [TOK]: height **40dp**,
label `LabelLarge`, icon 20dp, icon-label space 8dp (Space100),
round shape `CornerFull`, square shape `CornerMedium(12)`, pressed shape
`CornerSmall(8)`, selected round `CornerMedium`, selected square
`CornerFull` (the round↔square morph, §4.3). Container elevation L0,
hover L1 [TOK: `FilledButtonTokens`].

| Variant | Container [TOK] | Content [TOK] | Notes |
|---|---|---|---|
| Filled (`Button`) | primary | onPrimary | hover elev L1 |
| Filled tonal | secondaryContainer | onSecondaryContainer | selected: secondary/onSecondary |
| Elevated | surfaceContainerLow | primary | elev L1, hover L2 |
| Outlined | (transparent) + outline `outlineVariant` 1dp | onSurfaceVariant | selected container inverseSurface |
| Text | (transparent) | primary | no elevation |

Sizes [TOK: `Button{XSmall,Small,Medium,Large,XLarge}Tokens.kt`]:

| Size | Height | Label | Icon | Leading/trailing pad | Square shape | Pressed shape |
|---|---|---|---|---|---|---|
| XSmall | 32 | LabelLarge | 20 | 12 | Medium | Small |
| Small | 40 | LabelLarge | 20 | 16 (Space200) | Medium | Small |
| Medium | 56 | TitleMedium | 24 | 24 (Space300) | Large | Medium |
| Large | 96 | HeadlineSmall | 32 | 48 (Space600) | ExtraLarge | Large |
| XLarge | 136 | HeadlineLarge | 40 | 64 (Space800) | ExtraLarge | Large |

Segmented/button-group [TOK]: segmented height 40dp, label LabelLarge,
icon 18dp, outline `outline` 1dp, selected container secondaryContainer,
shape Full. Connected group small: height 40, between-space 2dp
(Space25), inner corner 50%. Standard group small: between-space 12dp
(Space150), pressed item widens ×1.15. Split button medium: height 56,
between 2dp, trailing icon 26dp [TOK: `OutlinedSegmentedButtonTokens`,
`ConnectedButtonGroupSmallTokens`, `StandardButtonGroupSmallTokens`,
`SplitButtonMediumTokens`].

### 6.2 Icon buttons [TOK]

Sizes: Small 40dp container (icon 24, pads 8/4/14 narrow/default/wide),
Medium 56dp (icon 24), Large 96dp (icon 32), XLarge (icon-button family)
[TOK: `IconButton{Small,Medium,Large,XLarge}Tokens`, `IconButtonTokens`].
Shape morph identical pattern to buttons (round Full ↔ square
Medium/Large/XL by size; pressed → next-smaller radius; selected swaps).
Variants: standard (transparent, content onSurfaceVariant, selected
primary), filled (primary/onPrimary, unselected surfaceContainer),
filled tonal (secondaryContainer/onSecondaryContainer), outlined
(outlineVariant 1dp). Focus indicator colour secondary [TOK].

### 6.3 FAB & extended FAB [TOK]

| | Small | Baseline (medium FAB) | Medium | Large |
|---|---|---|---|---|
| Container | 40×40 | 56×56 | 80×80 | 96×96 |
| Shape | Medium 12 | Large 16 | LargeIncreased 20 | ExtraLarge 28 |
| Icon | 24 | 24 | 28 | 36 |

Files: `Fab{Small,Baseline,Medium,Large}Tokens`. Colour/elevation
(`FabPrimaryTokens` etc.): container primary (or primaryContainer /
secondary / tertiary variants), icon onPrimary, elevation **L3, hover
L4**. Extended FAB: Small 56h (shape Large 16, icon 24, label LabelLarge,
pads 16), Medium 80h (LargeIncreased 20, TitleLarge, icon 28, pads 26),
Large 96h (ExtraLarge 28, HeadlineSmall, icon 36, pads 28)
[TOK: `ExtendedFab{Small,Medium,Large}Tokens`]. FAB menu: items 56h Full
shape, close button 56×56 Full L3, item labels TitleMedium
[TOK: `FabMenuBaselineTokens`]. Floating-toolbar FAB: 56×56 (medium:
80×80, shape LargeIncreased, elev L2) [TOK: `FloatingToolbarFabTokens`].

### 6.4 Navigation: bar, rail, drawer, floating/short variants [TOK]

| Component | Container | Height/width | Elevation | Active indicator |
|---|---|---|---|---|
| Navigation bar (`NavigationBarTokens`) | surfaceContainer | 64 (tall 80) | L2 | secondaryContainer, Full; label secondary, icon onSecondaryContainer |
| Nav-bar vertical item | — | indicator 56×32, icon 24, gap 4 | — | LabelMedium |
| Nav-bar horizontal item | — | indicator h40, side pads 16 | — | LabelMedium |
| Navigation rail collapsed | surface | width 96 (narrow 80), top space 44 | L0 | secondaryContainer Full, indicator 56×32 (vertical item tokens) |
| Navigation rail expanded | surface (modal: surfaceContainerLow) | width 220–360, top space 44 | L0 (modal L2) | — |
| Navigation drawer | surface (modal surfaceContainerLow) | width 360 | L0 (modal L1) | secondaryContainer Full 336×56, label LabelLarge |
| Bottom app bar | surfaceContainer | 80 | L2 | — |
| Primary tabs | surface | 48 (large 64), indicator h3dp primary | L0 | TitleSmall labels |
| Secondary tabs | surface | 48, indicator h2dp primary | L0 | TitleSmall |

Active label colour note: nav-bar active label is `secondary` in tokens
(changed in 1.4.0 to improve contrast/coherence) [TOK:
`NavigationBarTokens.ItemActiveLabelTextColor=Secondary`; OFF: AndroidX
1.4.0 release notes]. Floating navigation bar item encloses icon+label in
the active indicator and supports icon-top / icon-start positions
[TOK: `FloatingNavigationBar.kt`]. **Bwliss mapping [INF]:** the island
bar is closest to a *floating toolbar / short-term floating bar* hybrid —
see §6.10; the settings rail is a collapsed/expanded navigation rail.

### 6.5 Chips [TOK]

All chips: height **32dp**, label LabelLarge, icon 18dp, leading icons
`primary` when unselected. Flat (outlined) vs elevated variants differ
only in container/elevation (elevated: surfaceContainerLow L1, hover L2,
dragged L4; flat: transparent + outlineVariant 1dp):

| Chip | Unselected | Selected | Shape [TOK: `ChipsTokens`] |
|---|---|---|---|
| Filter | onSurfaceVariant text, outlineVariant border | secondaryContainer / onSecondaryContainer | base CornerSmall(8); generic expressive: unselected Medium(12) → selected Full, pressed Small |
| Assist | onSurface text (label), primary icon | — (action, not selectable) | CornerSmall |
| Suggestion | onSurfaceVariant | — | CornerSmall |
| Input | onSurfaceVariant; avatar 24 Full | secondaryContainer | CornerSmall; avatar Full |

### 6.6 Text fields & search [TOK]

Filled text field: container surfaceContainerHighest, shape
`CornerExtraSmallTop` (top 4dp only), active indicator 1dp onSurfaceVariant
→ **2dp primary on focus**, input/label BodyLarge, supporting BodySmall,
caret primary, icons 24dp. Outlined: shape CornerExtraSmall(4), outline
`outline` 1dp → **3dp primary on focus**, same type scale
[TOK: `FilledTextFieldTokens`, `OutlinedTextFieldTokens`].

Search bar: container **surfaceContainerHigh, height 56dp, shape Full**,
elevation L3, input/supporting BodyLarge, leading icon onSurface, trailing
onSurfaceVariant, icon 24, avatar 30, side spaces 16dp; contained motion =
FastSpatial [TOK: `SearchBarTokens`]. Search view: docked shape
ExtraLarge, header 56dp docked / 72dp fullscreen, elevation L3
[TOK: `SearchViewTokens`].

### 6.7 Dialogs, sheets, snackbar, menus, tooltips, badges [TOK]

| Component | Container / shape / elevation | Type & sizes |
|---|---|---|
| Dialog (`DialogTokens`) | surfaceContainerHigh / ExtraLarge(28) / **L3** | headline HeadlineSmall onSurface; body BodyMedium onSurfaceVariant; actions LabelLarge primary; icon 24 secondary |
| Bottom sheet docked (`SheetBottomTokens`) | surfaceContainerLow / ExtraLargeTop(28 top) / L1 | drag handle 32×4, colour onSurfaceVariant (dragged: onSurface); modal elevation L1 |
| Drag handle (`DragHandleTokens`) | shape Full (pressed/dragged Medium), colour outline→onSurface | hit container 48h × 4w → dragged 52h × 12w |
| Snackbar (`SnackbarTokens`) | inverseSurface / ExtraSmall(4) / L3 | height 48 (large 68), BodyMedium inverseOnSurface, action LabelLarge inversePrimary, icon 24 |
| Menu (`MenuTokens`, `StandardMenuTokens`) | surfaceContainer / ExtraSmall(4) / L2 (standard menu: surfaceContainerLow; selected item tertiaryContainer) | item leading/trailing icons onSurfaceVariant; vibrant menu: tertiaryContainer family [TOK: `VibrantMenuTokens`] |
| Plain tooltip | inverseSurface / ExtraSmall / — | BodySmall inverseOnSurface; min 40×24, maxW 320, maxH 56, padding 8×4, gap-to-trigger 4 [TOK: `PlainTooltipTokens`] |
| Rich tooltip | surfaceContainer / Medium / L2 | subhead TitleSmall, body BodyMedium, action LabelLarge primary |
| Badge (`BadgeTokens`) | error colour, shape Full | dot 6dp; labelled 16dp, onError LabelSmall |
| Divider | outlineVariant | 1dp [TOK: `DividerTokens`] |
| Scrim | scrim @ 0.32 | [TOK: `ScrimTokens`] |

### 6.8 Selection & input controls [TOK]

- **Switch** (`SwitchTokens`): track **52×32**, shape Full, outline 2dp;
  unselected track surfaceContainerHighest + outline border, handle
  **16×16 outline**; selected track primary (no border), handle
  **24×24 onPrimary**; pressed handle 28×28; handle icons 16;
  state layer 40 Full. (Compare Bwliss §9.5 — sizes already match.)
- **Slider** (`SliderTokens`): track height **16dp** Full (active primary,
  inactive secondaryContainer); handle **4×44** primary Full (pressed/
  focused width 2dp); stop indicators 4dp; value indicator
  inverseSurface container, LabelLarge inverseOnSurface.
- **Checkbox**: box 18×18, icon 18, state layer 40; selected primary/
  onPrimary, unselected outline onSurfaceVariant 2dp [TOK].
- **Radio**: icon 20, state layer 40 [TOK].
- **Progress**: active primary Full, track secondaryContainer Full;
  linear height 4 (large 10), circular size 40 (large 48), thickness 4
  [TOK: `ProgressIndicatorTokens`, `Linear/CircularProgressIndicatorTokens`].
  Loading indicator: container 48×48 Full primaryContainer, glyph 38
  [TOK: `LoadingIndicatorTokens`]. Wavy variants reuse progress tokens
  with wave amplitude/wavelength values in the linear/circular files.

### 6.9 Cards & lists [TOK]

Cards: shape **Medium(12)** for filled/elevated/outlined. Filled:
surfaceContainerHighest L0 (hover L1, dragged L3). Elevated:
surfaceContainerLow **L1** (hover L2, dragged L4). Outlined: surface,
L0, outlineVariant 1dp [TOK: `FilledCardTokens`, `ElevatedCardTokens`,
`OutlinedCardTokens`].

List items (`ListTokens`): container surface, one-line **56dp**, two-line
**72dp**, three-line **88dp**; leading icon 24 (expressive 20), avatar 40
Full (primaryContainer/onPrimaryContainer, TitleMedium), leading/trailing
space 16 (Space200), between-items 12 (Space150), top/bottom space 10
(Space125); label BodyLarge onSurface, supporting BodyMedium
onSurfaceVariant, overline LabelSmall; selected container
secondaryContainer/onSecondaryContainer; expressive shape morph per §4.3;
dragged elevation L4 [TOK].

Toolbars [TOK]: floating toolbar — shape Full, **height/width 64dp**,
elevation L3, leading/trailing space 8, external space 16h/24v
(`FloatingToolbarTokens`); docked toolbar 64h, shape None
(`DockedToolbarTokens`); standard toolbar buttons surfaceContainer,
selected secondaryContainer (`StandardToolbarTokens`). Top app bars:
small 64h, medium 112h (headlineSmall title), large 152h (headlineMedium),
search variant 56h Full; container surface → surfaceContainer on scroll
(L2) [TOK: `AppBar*Tokens`].

### 6.10 Bwliss-priority compositions [INF — guidance, not tokens]

| Bwliss surface | Closest M3 form | Blueprint (tokens above) |
|---|---|---|
| Floating island bar (pills) | Floating toolbar + small top app bar search container | Pill islands: Full shape, surfaceContainer fill, L2–L3 semantic elevation (no shadow renderer yet — use container step instead). Interactive sub-islands are icon-buttons/buttons: apply §6.1/6.2 state layers (8%/10%) and press shape-shrink. Target height: M3 minimum interactive height is 40 (buttons) / 48 (targets, §8) — Bwliss bar 35/28px is a deliberate dense-desktop exception; keep hit rects ≥ visual and document it. |
| Pill hover/press | Button/icon-button (§6.1–6.2) | Hover: +8% on-colour overlay (effects-fast). Press: radius Full→Small(8) morph on FastSpatial + 10% overlay. Release: morph back. This is the single most "expressive" micro-interaction available cheaply. |
| Launcher modal | Docked search bar + search view ([§6.6]) | Panel: ExtraLarge(28) like dialog, surfaceContainerLow/High, L3 semantic; search field 56h Full inside; rows = list items (56 one-line; Bwliss rows are 42 — grow or accept dense mode); selected row secondaryContainer (filter-chip/list selected colours) instead of primaryContainer. Enter/exit: fade-through (§5.3) + FastSpatial scale/radius. Scrim 0.32 token available (Bwliss launcher uses custom 0.56 alpha [BWL]). |
| Settings pane/cards/rows/chips | Navigation rail (collapsed/expanded) + cards + list items + filter chips | Rail widths 80/96 collapsed, 220–360 expanded (Bwliss 88/268 sits inside the expanded range — keep, or snap to 96/280). Pane = dialog-shape XL. Cards Medium(12) grouped with 2/6dp inner radii (Bwliss grouped-row radii 26/6 already follow this *pattern* at XL scale). Rows: prefer 56dp one-line list rhythm. Logo-colour chips: filter-chip selected = secondaryContainer/onSecondaryContainer at 32h (Bwliss chips are 40h — close; snap when convenient). |
| Notifications / control centre | *No direct M3 component* — compose from Snackbar + Dialog + ListItem + Switch/Chip Slider | [INF] Notification cards: filled-card colours, Medium shape, inverseSurface for transient toast (snackbar pattern). Control centre tiles: icon-buttons (filled tonal), sliders (§6.8), switches (§6.8) in a sheet/Dialog container. Mark clearly as composition, not a token component. |
| Dock | Floating navigation bar / floating toolbar + FAB-menu items | Horizontal: 64h floating toolbar pattern (Full, L3 semantic), items = navigation-bar vertical items (indicator 56×32 Full secondaryContainer) or toolbar FABs (56, Large shape). Running-app indicator: badge dot 6dp (§6.7) or nav indicator morph. |
| Desktop widgets | Cards (§6.9) | Filled/elevated/outlined by grip level; content type per §3.1; widget chrome uses XL/XXL radii for hero widgets [INF]. |

---

## 7. Interaction & motion patterns

All [OFF] unless noted; token numbers from §5.

- **Spatial vs effects split.** Position/size/shape/rotation animate with
  spatial springs (overshoot allowed); colour/opacity/elevation with
  effects springs (ζ=1, monotonic). Mixing them (e.g. springing alpha with
  ζ=0.6) produces out-of-range flicker — clamp anyway, but prefer the
  split [TOK: `MotionScheme` KDoc, §5.1].
- **Shape morph as state communication.** Press/select/hover/drag change
  corner radius (and occasionally round↔square) on FastSpatial; examples
  in §4.3/§6. Morph should respond to interaction (tap/swipe/scroll/
  release/long-press), not loop decoratively on essential controls [OFF:
  shape pages].
- **Spatial continuity.** Related surfaces share the horizontal axis
  (shared-axis §5.3) or the same morphing container (search bar →
  search view; FAB → extended FAB). Container-transform pairs should use
  the *same* spring spec on both ends so motion reads as one object
  moving [INF from OFF guidance].
- **Gesture drag.** Sheets/drawers/dock items follow the pointer 1:1 with
  velocity tracked; release springs to nearest anchor with release
  velocity preserved (§5.4). Dragged state layer = 16% + elevation bump
  (cards L3/L4, chips L4, list items L4) [TOK §6].
- **Fade-through vs shared-axis.** Tabs/peers → fade-through (90ms out,
  210ms in, scale 1.05→0.8); hierarchy → shared-axis slide 20% + 90ms fade
  [TOK §5.3]. Full-screen changes → slow springs [OFF §5.1].
- **Retargeting/interruption.** Springs carry velocity into the new target;
  tweens restart. This is the stated reason for the physics system [OFF:
  motion blog]. Bwliss's switch tween already retargets *position*
  (`switch_from = switch_t` on toggle [BWL]) but discards velocity because
  a tween has none to keep — springs fix this structurally.
- **Overshoot budget.** Expressive spatial overshoot is the brand feel;
  standard (ζ=0.9) is the utilitarian option. Offer scheme switching at
  theme level (one enum), per §5.1 — components must not hardcode ζ [INF].
- **Reduced motion.** See §5.5/§8.4: drop spatial travel + overshoot,
  keep short effects fades or instant changes.

---

## 8. Accessibility

### 8.1 Contrast [OFF]

- Small text: **≥ 4.5:1**; large text (≥14pt bold / ≥18pt regular) and
  graphics/icons: **≥ 3:1** (W3C-based, m3.material.io/foundations/designing/color-contrast;
  Android Developers "Make apps more accessible" states the same thresholds
  in sp). Disabled states are exempt.
- Clustered containers should each reach 3:1 against the background they sit
  on; standalone hero elements (FAB) are exempt from the container rule
  [OFF: color-contrast page]. Bwliss risk area [INF]: translucent pills
  (container @0.96) over arbitrary wallpaper — verify onSurface/
  onSurfaceVariant text contrast against worst-case wallpaper luminance,
  not just against the pill colour.

### 8.2 Touch/pointer targets [OFF]

- Touch targets **≥ 48×48dp** (≈9mm; recommended 7–10mm); pointer (mouse/
  stylus) targets **≥ 44×44dp**; target spacing ≥ 8dp.
- M3 state layer visual ≈40dp inside the 48dp target [OFF: state-layers].
- Icon-button targets ≥48dp even when nested; density options must not go
  below 48dp [OFF: components/icon-buttons/accessibility].
- **Bwliss reality check [BWL/INF]:** bar height 35px (28 compact) and
  workspace hit slots 10–18px wide are below *both* thresholds. This is a
  dense desktop pointer UI, so 44dp pointer guidance is the nearer bar —
  still missed vertically. Mitigations available without growing the bar:
  extend hit rects into the 22px top margin / inter-pill gaps (gaps already
  pass through input by design [BWL: README]), or document the exemption
  as a conscious dense-mode tradeoff. Do not silently ship it.

### 8.3 Focus & keyboard [OFF/TOK]

Focus state layer = 10% on-colour overlay [TOK]; focus indicator colour in
many tokens is `secondary` (e.g. icon buttons, chips, cards, search)
[TOK]. Keyboard: Tab moves focus, Space/Enter activates (icon buttons)
[OFF]. Bwliss today: launcher is keyboard-driven (arrows/enter/esc);
settings has a single keyboard-focus outline treatment on the selected
logo chip and a search-field focus border in the launcher [BWL]. A general
focus ring (2–3dp outline in `primary`/`secondary`, offset outside the
component, §6.6/6.8 patterns) is P1.

### 8.4 Scaling & reduced motion [OFF/INF]

- Text must remain legible at large font scales; M3 roles scale from the
  §3.1 base sizes (Android `sp`). Bwliss has integer buffer scaling only —
  fractional scaling is explicitly not implemented [BWL: README]. Font-scale
  support would need a user setting multiplying role sizes; line-height
  per role (§3.3) is prerequisite.
- Reduced motion: no token; platform preference expected to suppress
  spatial springs/overshoot (§5.5). No Bwliss preference source exists yet
  [BWL]. Recommendation [INF]: honour (in order) a Bwliss config flag,
  `BWLISS_REDUCED_MOTION=1`, then XDG settings-portal/GTK
  `enable-animations` where available — and state plainly in settings UI
  when none is wired.

---

## 9. Bwliss implementation recipe (Rust/wgpu)

No source was modified for this document. Everything in §9.2–9.6 is a
**recipe**; pseudocode is labelled and does not compile against current
Bwliss APIs.

### 9.1 Current architecture (verified) [BWL]

- `src/render.rs` (2097 lines): wgpu/Vulkan renderer (hardware-only,
  software adapters rejected), `Scene {clear, rects, marks, compact_marks,
  texts}`, instanced pipelines: rounded-rect SDF (`RECT_WGSL`,
  `rounded_box_sdf`, fwidth AA, premultiplied `One/OneMinusSrcAlpha`
  blending), brand-mark textures (resvg-rasterized SVG), glyph atlas
  (2048² R8Unorm, HashMap cache, row allocator, no eviction).
  `prepare_frame` re-shapes every text item every frame and fits radii via
  libglint. Draw order is fixed: rects → marks → compact marks → glyphs.
- `src/render/paint.rs` (2622 lines at snapshot): all layout + painting for
  bar/launcher/settings as pure functions `*_scene(model) -> Scene`;
  local `Palette` struct (17 fields) resolved from `ThemePalette`;
  layout constants BAR_HEIGHT 35/28, margins 22/17, pane radius 28,
  rail 88/268, settings 1180×800 (min 720×520), launcher 680×520 max,
  search 52h, rows 42h.
- `src/theme.rs`: 36-role `ThemePalette` + matugen overlay (§2.5).
- `src/effects.rs`: libglint FFI — currently only `fit_radii`
  (CSS overlap rule) is consumed; library path via
  `BWLISS_GLINT_LIBRARY` or `/usr/local/lib/libglint.so`.
- `src/wayland.rs`: event loop via calloop `Timer(TICK=33ms)` calling
  `App::tick()`; dirty-flag rendering (`dirty_bar/settings/launcher`);
  switch animation state (`switch_t/from/to`, `SWITCH_ANIM=160ms`,
  easing `1−(1−p)³`); clock refresh 10s; theme/prefs polling in tick.
- `src/kit.rs`, `src/workspaces.rs`, `src/launcher.rs`,
  `src/preferences.rs`: KitWM IPC, workspace model, app discovery,
  persisted preferences. No dock/notifications/widgets exist yet
  [BWL: README "Known limits"].

### 9.2 Token data model (proposed) [INF]

```text
// Pseudocode — proposed shapes, not existing Bwliss types.
struct ColorScheme48 { /* §2.1 roles as Rgb, incl. background + 12 fixed */ }
struct TypeRole    { size: f32, line_height: f32, tracking: f32, weight: u16 }
struct TypeScale   { display_large: TypeRole, /* …15 + 15 emphasized… */ }
struct ShapeScale  { none: f32, extra_small: f32, /* … §4.1 … */ full: ShapeFull }
enum   MotionSchemeKind { Expressive, Standard }
struct SpringSpec  { damping: f32, stiffness: f32 }   // §5.1 table
struct MotionSpecs { fast_spatial, default_spatial, slow_spatial,
                     fast_effects, default_effects, slow_effects: SpringSpec }
struct Spacing     { /* MeasurementTokens: 0,2,4,6,8,10,12,14,16,20,24,32,36,40,48,56,64,72 */ }
```

- `MeasurementTokens` [TOK]: Space25=2, 50=4, 75=6, 100=8, 125=10, 150=12,
  175=14, 200=16, 250=20, 300=24, 400=32, 450=36, 500=40, 600=48, 700=56,
  800=64, 900=72 (dp). Use these instead of ad-hoc margins.
- Wire `Palette` (paint) from `ColorScheme48` by role name; add the missing
  roles to `ThemePalette::overlay` keys (§10 P0).

### 9.3 Wiring matugen

Matugen emits `snake_case` role keys — already the overlay key format
[BWL]. To complete the contract [INF]:

1. Accept `background`, `on_background`, `primary_fixed`, … (12 fixed keys)
   with the same per-role fallback discipline.
2. Decide the generator variant upstream (tonal-spot vs expressive §1.3);
   Bwliss should not reimplement HCT — consume roles. If Bwliss ever
   generates its own scheme from a seed, implement MCU tonal-spot tones
   (§2.2 tone numbers), not RGB tinting.
3. On palette change: bump a theme generation counter; all cached shaped
   text (glyph *shapes* are colour-independent — cache stays valid) and
   mark tints invalidate by colour only.

### 9.4 Motion engine (proposed API) [INF — pseudocode]

```rust
// Pseudocode only — illustrative API, not current Bwliss code.
struct Spring { x: f32, v: f32, target: f32, spec: SpringSpec, settled: bool }
impl Spring {
    fn retarget(&mut self, target: f32) { self.target = target; self.settled = false; }
    fn step(&mut self, dt: f32) {           // substep h <= 2ms
        let mut remaining = dt.min(0.05);
        while remaining > 0.0 {
            let h = remaining.min(0.002);
            let a = -self.spec.stiffness * (self.x - self.target)
                    - 2.0 * self.spec.damping * self.spec.stiffness.sqrt() * self.v;
            self.v += a * h; self.x += self.v * h; remaining -= h;
        }
        self.settled = (self.x - self.target).abs() < 0.25 && self.v.abs() < 2.0;
    }
}
struct Motion { scheme: MotionSchemeKind, reduced: bool }
impl Motion {
    fn spatial(&self, speed: Speed) -> SpringSpec { /* §5.1; reduced -> effects-fast */ }
    fn effects(&self, speed: Speed) -> SpringSpec { /* ζ=1 always */ }
}
```

Integration points [INF]: replace `switch_t/from/to` + 160ms tween with a
`Spring` (spec: fastSpatial for the thumb travel is the M3 analogue;
fastEffects for track/thumb colour); animate bar-pill press radius,
workspace-pill width, launcher enter/exit, settings pane/rail transitions
the same way. Drive `step()` from the Wayland frame callback (or a
120 Hz timer while any spring is unsettled) and keep dirty-flag rendering;
stop the timer when all springs settle. **Current 33ms tick gives 30Hz
motion — visibly steppy on a 120Hz panel; raising the animating tick to
frame rate is P1** [BWL `TICK`, INF diagnosis].

### 9.5 Renderer gaps vs the design system [BWL]

| Need (§6) | Blocker today |
|---|---|
| Elevation shadows (L1–L5 viz) | No shadow pass; rect SDF has no soft-edge beyond 1px AA pad. Mitigate: container-role steps (already the M3-preferred route, §2.3). True shadows = P2 (blur pass). |
| Backdrop blur / vibrancy | No blur, no offscreen target compositing of wallpaper. Pills fake it with 0.96 alpha. P2. |
| Menus/tooltips/sheets over text | Fixed draw order rects→marks→glyphs forbids interleaving. Needs ordered display list. P2 (blocks menus/tooltips §6.7). |
| Clipping (scroll, list crops) | No scissor/clip per item. Blocks scrolling settings/launcher lists. P2. |
| Per-item transform (scale/rotate for morphs, shared-axis) | Items are axis-aligned rects/glyphs only. Radius/xywh animation works today; rotation/scale-around-point does not. P2 for predictive-back style gestures. |
| Shape morph beyond radius | `radii[4]` animatable ✓; polygon morph (§4.2) needs new item kind + tessellation/SDF. P2. |
| Images/avatars (list leading images, widgets) | Only brand-mark textures exist. Needs generic image items. P2. |
| Focus rings | Possible today (outlined_round_rect exists ✓). P1 polish. |

What already fits [BWL]: per-corner radii + borders in one instanced draw,
premultiplied alpha (state layers composite correctly in paint order
*within* the rect pass), sRGB/linear conversion at frame prep, integer
Wayland scaling, dirty-flag partial redraws at surface granularity.

### 9.6 Performance budget @ 120 Hz, 1920×1080 [INF]

Budget: 8.33ms/frame total; shell should stay well under ~2–3ms GPU + minimal
CPU when animating, near-zero when idle.

- **Idle:** tick does theme/workspace/clock polls; render only on dirty
  flags [BWL]. Keep it that way — never present an unchanged frame.
- **Animating:** springs step on CPU (trivial math); the cost is
  `prepare_frame`: instance buffer upload (rects+glyphs) + text shaping.
  **Cache shaped glyph runs** keyed by `(text, size, weight, family,
  max_width, scale, anchor)` so static labels (settings rows) are not
  re-shaped per frame [BWL gap §0.10]. Atlas: add eviction or generation
  reset before 2048² fills (today `alloc` returns `None` → glyph silently
  dropped [BWL]).
- **Overdraw:** pill state layers + shadows (if added) multiply fragment
  work; the rect shader already pads quads by 1px for AA — keep scenes
  rect-count low (bar < 50 rects is fine).
- **Blur (if ever added):** one downsampled backdrop pass at half
  resolution, cached per frame while idle; never per-pill blur.
- **e-ink note:** actual Bwliss target is a 120Hz LCD-class panel per the
  task brief — no e-ink ghosting constraints apply; if an e-ink output is
  ever targeted, spatial overshoot and translucent scrims would need a
  separate low-motion profile [INF].

---

## 10. Reference mapping: M3 pattern → Bwliss location → priority

| # | M3 Expressive element (§) | Bwliss location / action | Pri |
|---|---|---|---|
| 1 | Full 48-role scheme incl. background + fixed (§2.1) | `theme.rs ThemePalette::overlay` keys; `paint.rs Palette` fields | **P0** |
| 2 | Dark container ladder usage (§2.3, §6) | `paint.rs Palette::from_theme` already role-based ✓; extend to secondary/tertiary/inverse consumption | **P0** |
| 3 | State layers 8/10/16/38 (§2.4) | `paint.rs Palette::state_*` — pressed 13%→10%, add focus 10%, dragged 16%; replace `state_soft` 5% with token opacities | **P0** |
| 4 | Shape scale snap (§4.1) | `paint.rs` radii: pane 28 ✓(XL), cards 26→28 or 20 by hierarchy, grouped inner 6→8 (Small) | **P0** |
| 5 | Type roles + emphasized (§3) | New `TypeRole` plumbing in `render.rs TextItem` (line-height + tracking fields), `paint.rs` call sites adopt roles (bar labelLarge, settings titleLarge/headlineSmall, rows bodyMedium…) | **P0 sizes / P1 tracking+axes** |
| 6 | Switch tokens (§6.8) | `paint_switch` already 52×32, handles 16→24 ✓; add thumb icon 16, pressed handle 28, effects-spring colours | P1 |
| 7 | Spring engine + scheme switch (§5.1, §5.4) | New `motion` module; replace `wayland.rs` switch tween; expressive default, standard optional | **P1** |
| 8 | Frame-rate animation tick (§9.4) | `wayland.rs TICK` → frame callback / 120Hz while animating | **P1** |
| 9 | Pill press shape-morph (§4.3) | `paint_bar_pills` hover/press: animate radius via FastSpatial spring | P1 |
| 10 | Workspace indicator morph | `workspace_chips_in_layout` widths via DefaultSpatial spring | P1 |
| 11 | Launcher as search (§6.6, §6.10) | `launcher_scene`: 56h search, selected = secondaryContainer family, XL panel; fade-through enter/exit (§5.3) | P1 |
| 12 | Focus rings (§8.3) | settings/launcher focus visuals (pattern exists for logo chips) | P1 |
| 13 | Reduced-motion source (§5.5, §8.4) | config/env + settings page toggle | P1 |
| 14 | Shaped-text cache + atlas eviction (§9.6) | `render.rs prepare_frame`/`AtlasAlloc` | **P1 (perf)** |
| 15 | Ordered display list + clip/scissor (§9.5) | `render.rs Scene` redesign (ordered items) | P2 |
| 16 | Elevation shadows / backdrop blur (§9.5) | new passes in `render.rs` (only if brand wants depth beyond container steps) | P2 |
| 17 | Polygon morph shapes (§4.2), squircle SDF (§4.4) | new item kind; brand decision, not M3-required | P2 |
| 18 | Menus/tooltips/dialogs/sheets proper (§6.7) | new paint modules once #15 lands | P2 |
| 19 | Dock / notifications / widgets (§6.10) | new surfaces; compose from §6 tokens per blueprints | P2 |
| 20 | Fractional scaling, font scaling (§8.4) | `wayland.rs`/`render.rs` scale path | P2 |

P0 = static look correctness (do first, no renderer surgery).
P1 = motion + perf + focus (needs tick/engine work, no Scene redesign).
P2 = renderer extensions and new surfaces.

---

## 11. Citations, bibliography, excerpts, licence

### 11.1 AndroidX source (primary; commit `76d3cab9d8df4fbe186c49e98319aa6c94dcd5e0`, branch `androidx-main`)

Base URL pattern (replace `<path>`):
`https://raw.githubusercontent.com/androidx/androidx/76d3cab9d8df4fbe186c49e98319aa6c94dcd5e0/compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/<path>`
(also browsable at `https://github.com/androidx/androidx/blob/androidx-main/...`).

| Claim area | Files |
|---|---|
| Motion schemes/springs | `MotionScheme.kt`; `tokens/ExpressiveMotionTokens.kt`; `tokens/StandardMotionTokens.kt`; `tokens/MotionTokens.kt`; `tokens/MotionSchemeKeyTokens.kt` |
| Colour roles & baseline hex | `ColorScheme.kt` (`lightColorScheme`, `darkColorScheme`, `expressiveLightColorScheme`, `surfaceColorAtElevation`); `tokens/ColorLightTokens.kt`; `tokens/ColorDarkTokens.kt`; `tokens/PaletteTokens.kt`; `tokens/ColorSchemeKeyTokens.kt` |
| Typography | `Typography.kt`; `tokens/TypeScaleTokens.kt`; `tokens/TypographyTokens.kt`; `tokens/TypefaceTokens.kt`; `tokens/TypographyKeyTokens.kt` |
| Shapes & morph | `Shapes.kt`; `tokens/ShapeTokens.kt`; `tokens/ShapeKeyTokens.kt`; `MaterialShapes.kt` |
| Elevation/state/spacing | `tokens/ElevationTokens.kt`; `tokens/StateLayerTokens.kt`; `tokens/MeasurementTokens.kt`; `tokens/ScrimTokens.kt`; `tokens/DividerTokens.kt` |
| Components (§6, every row) | `tokens/*Tokens.kt` (132 files downloaded; cited per-row in §6): `AppBar*`, `BottomAppBar`, `NavigationBar*`, `NavigationRail*`, `NavigationDrawer`, `Fab*`, `ExtendedFab*`, `FabMenuBaseline`, `FloatingToolbar*`, `DockedToolbar`, `StandardToolbar`, `FilledButton`, `FilledTonalButton`, `ElevatedButton`, `OutlinedButton`, `TextButton`, `BaselineButton`, `Button*`, `SplitButton*`, `OutlinedSegmentedButton`, `ConnectedButtonGroupSmall`, `StandardButtonGroupSmall`, `IconButton*`, `FilledIconButton`, `FilledTonalIconButton`, `OutlinedIconButton`, `StandardIconButton`, `FilterChip`, `AssistChip`, `InputChip`, `SuggestionChip`, `Chips`, `SearchBar`, `SearchView`, `FilledTextField`, `OutlinedTextField`, `Dialog`, `SheetBottom`, `DragHandle`, `Snackbar`, `Menu`, `StandardMenu`, `VibrantMenu`, `PlainTooltip`, `RichTooltip`, `Badge`, `Slider`, `Switch`, `Checkbox`, `RadioButton`, `CircularProgressIndicator`, `LinearProgressIndicator`, `ProgressIndicator`, `LoadingIndicator`, `FilledCard`, `ElevatedCard`, `OutlinedCard`, `List` |
| Theme entry points | `MaterialTheme.kt` (`MaterialTheme`, `MaterialExpressiveTheme`); `ExperimentalMaterial3ExpressiveApi.kt`; `compose-material-3-documentation.md` |
| Transitions | `NavigationTransitions.kt` (`FadeThroughNavigationTransitions`, `HorizontalSharedAxisNavigationTransitions`) |
| Floating nav | `FloatingNavigationBar.kt`; `ShortNavigationBar.kt` |
| Surfaces | `Surface.kt` (tonal elevation accumulation) |

### 11.2 Material Color Utilities (commit `e7dd2e6b54aa20d9a820aa11598a020e04ff9aa1`)

`https://github.com/material-foundation/material-color-utilities` —
`typescript/dynamiccolor/dynamic_scheme.ts` (2021 palette delegate:
tonal-spot chromas 36/16/24/6/8), `typescript/dynamiccolor/color_spec_2021.ts`,
`typescript/palettes/core_palette.ts` (deprecated 48/16/24/4/8),
`typescript/scheme/scheme_tonal_spot.ts`, `typescript/scheme/scheme_expressive.ts`,
`dev_guide/creating_color_scheme.md` (variants list, contrast levels).

### 11.3 Official web guidance (m3.material.io / Android Developers, accessed 2026-12-18)

m3.material.io is a JS SPA: direct curl returned only the app shell
("This website requires JavaScript"), so page content was verified via
search-index excerpts of the same official URLs (titles/dates below are
from those pages). Numeric token claims in this doc rest on §11.1 source,
not on these excerpts.

- Motion physics & web curve conversions — https://m3.material.io/styles/motion/overview/specs
- How motion schemes/springs work — https://m3.material.io/styles/motion/overview/how-it-works
- Easing/duration tokens — https://m3.material.io/styles/motion/easing-and-duration/tokens-specs
- Motion theming in Compose (2025-05-20) — https://m3.material.io/blog/m3-expressive-motion-theming
- Building with M3 Expressive (2025-05-13) — https://m3.material.io/blog/building-with-m3-expressive
- Shape system & morph — https://m3.material.io/styles/shape , https://m3.material.io/styles/shape/shape-morph
- State layers — https://m3.material.io/foundations/interaction/states/state-layers
- Colour contrast — https://m3.material.io/foundations/designing/color-contrast
- Target sizes — https://m3.material.io/foundations/designing/structure
- Icon-button accessibility — https://m3.material.io/components/icon-buttons/accessibility
- HCT/dynamic colour process — https://developer.android.com/design/ui/mobile/guides/styles/color
- `MotionScheme` API ("Added in 1.5.0") — https://developer.android.com/reference/kotlin/androidx/compose/material3/MotionScheme
- `MaterialExpressiveTheme` API — https://developer.android.com/reference/kotlin/androidx/compose/material3/MaterialExpressiveTheme.composable
- `MaterialShapes` API — https://developer.android.com/reference/kotlin/androidx/compose/material3/MaterialShapes
- AndroidX 1.4.0 release notes (nav label colour, MotionScheme adoption) — via https://developer.android.com/jetpack/androidx/releases/compose-material3

### 11.4 Short source excerpts (Apache-2.0, AndroidX)

Expressive motion springs (`tokens/ExpressiveMotionTokens.kt`):

```kotlin
internal object ExpressiveMotionTokens {
    const val SpringDefaultEffectsDamping = 1.0f
    const val SpringDefaultEffectsStiffness = 1600.0f
    const val SpringDefaultSpatialDamping = 0.8f
    const val SpringDefaultSpatialStiffness = 380.0f
    const val SpringFastEffectsDamping = 1.0f
    const val SpringFastEffectsStiffness = 3800.0f
    const val SpringFastSpatialDamping = 0.6f
    const val SpringFastSpatialStiffness = 800.0f
    const val SpringSlowEffectsDamping = 1.0f
    const val SpringSlowEffectsStiffness = 800.0f
    const val SpringSlowSpatialDamping = 0.8f
    const val SpringSlowSpatialStiffness = 200.0f
}
```

Expressive light scheme delta (`ColorScheme.kt`):

```kotlin
public fun expressiveLightColorScheme(): ColorScheme =
    lightColorScheme(
        onPrimaryContainer = PaletteTokens.Primary30,
        onSecondaryContainer = PaletteTokens.Secondary30,
        onTertiaryContainer = PaletteTokens.Tertiary30,
        onErrorContainer = PaletteTokens.Error30,
    )
```

Tonal elevation (`ColorScheme.kt`): `alpha = ((4.5f * ln(elevation.value + 1)) + 2f) / 100f`,
composited `surfaceTint` over `surface` (§2.3).

### 11.5 Bwliss files inspected (read-only)

`src/render.rs`, `src/render/paint.rs`, `src/theme.rs`, `src/effects.rs`,
`src/wayland.rs` (partial: constants, `App`, `tick`, switch handling),
`src/kit.rs` (grep only), `Cargo.toml`, `README.md`,
`assets/fonts/GoogleSansFlex.ttf` (axes via fontTools), directory listing
of `assets/`. Snapshot caveat in §0 applies.

---

## Appendix A. Token-file index (downloaded corpus)

132 files under `tokens/` at the §0 commit, including the 40 component
families enumerated in §11.1 plus date/time pickers, autocomplete, menus,
tabs and toolbar variants not detailed above (they follow the patterns in
§6: container role + shape token + elevation level + Label*/Body* type +
state-layer opacities). Full list retrievable via the GitHub contents API
for `compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/tokens`
at `androidx-main`.

## Appendix B. Spring math quick reference

For `x'' = −k(x−T) − 2ζ√k x'`, ω₀=√k:

- ζ=1 (effects): `x(t) = T + (x₀−T + (v₀+ω₀(x₀−T))t)·e^(−ω₀t)` — monotonic
  from rest, no overshoot.
- ζ<1 (spatial): `x(t) = T + e^(−ζω₀t)[(x₀−T)cos(ω_d t) + ((v₀+ζω₀(x₀−T))/ω_d)sin(ω_d t)]`,
  ω_d = ω₀√(1−ζ²). Overshoot peaks once per half-cycle ω_d.
- Characteristic times (derived): fast-effects ω₀=61.6 → ~102ms period
  scale; default-effects 40 → 157ms; expressive default-spatial 19.5 →
  322ms. Settle-to-inaudible takes ~2–4× these scales depending on ε —
  which is why official web-curve durations (§5.2) land at
  150/200/300ms (effects) and 350/500/650ms (expressive spatial).

*End of reference. Companion implementation work should start at §10 P0
rows 1–5, then the P1 motion engine (§9.4).*
