# 26 · 3D Viewer

**Rank** 10 (follow-up) · **Order** 26 · **Size** L · **Show format v18 (.olft v2)** · **Depends on** 11 (patch), 13 (profiles), 18 (desktop GUI), 25 (window workspace)

**State** built. The viewer keeps the existing positions, workspace and session
cameras. The light-rendering rebuild replaced the alpha-blended triangle
painter with a depth-correct additive software renderer, added Focus and gobo
optics, gave Focus distance and Zoom coupling with a separate gobo focal plane,
made the floor grid thin and quiet at full display resolution, and made every
additive colour channel default to 100 %. The beam pass uses one fixed straight
cone from fixture to floor: Focus sets one angular edge softness for the whole
beam from the surface defocus, so the edge profile stays fixed along straight
rays from the fixture and shafts match their floor pools at every Focus level.
Shafts integrate with Gauss-Legendre depth samples, and conservative smooth
hulls keep wide and tilted beams free of polygon clipping or truncated floor
edges. Visual display testing on a machine with a display is still required.

## Problem

A patched fixture has a number, a type, a mode and a DMX address, but no place
on a stage. The Fixture Sheet can say that Pan is at 0°; it cannot show that the
fixture is hanging stage left and pointing at the downstage edge. MVR import
counts fixture `Matrix` elements and throws them away because nothing reads a
position, so a real rig arrives as a patch with no geometry.

The desk needs the first visual layer an operator expects: a view of the rig in
space, from any angle, with the programmer and playback visible as light. It
does not need a full previz product. The scene is fixtures, beams and a floor;
the camera is a session control; nothing here changes DMX output, cues or preset
capture.

## Behaviour

```text
Fixture 1 Position 2 0 -3
Fixture 1 Thru 4 Position 0 5 6
Group 1 Position -2 1 4
```

Positions are metres on the stage axes: +X stage left, +Y upstage, +Z height,
floor at z = 0. The origin is the default, so an unpositioned fixture stands at
`(0, 0, 0)`. The message never prints a unit.

`Add Window → 3D Viewer` opens a normal tile in the workspace: title bar, close
button, title-bar drag and corner resize behave exactly like every other
window. The body is one clipped stage image with crisp egui labels and markers
on top:

- dark floor, one-metre grid and origin marker;
- fixture bodies drawn with a depth buffer;
- additive volumetric beams, floor pools and gobo projections from the fixture's
  rendered colour and dimmer;
- markers at every fixture position and a number on the 64 nearest.

Fixture profiles gain optional Focus optics and gobo patterns:

- **Generic RGB PAR**, **RGBW PAR**, **Moving Wash** and **Moving Spot** default
  every additive colour channel to 100 % (white), so an unprogrammed fixture is
  not black. Profile construction and legacy embedded built-in upgrades write a
  full 255 default and a 1.0 home for additive channels; an explicit non-zero
  profile default is respected, and an operator can still program black.
  Subtractive CMY stays at 0 because zero subtraction is white.
- **Generic Moving Spot** has five named gobos with metadata: Breakup, Dots,
  Star, Ring and Slit, plus Focus optics with a useful 50 % home. Named index
  commands (`Fixture 1 Gobo 2`, names) still work.
- Profiles without Focus stay sharp at their surface hit. Profiles with Focus
  map the channel logarithmically through the near/far distance range. The
  focused distance depends on the surface distance and on Zoom: narrower beams
  focus farther and wider beams focus closer. Defocus is symmetric around the
  focal plane and grows with aperture and distance from focus. The beam edge
  uses one fixed angular softness set from the defocus at the surface, so it
  fades inward on straight rays from the fixture and never bends or stalls
  along the beam. A gobo has its own focal plane behind the beam focal plane,
  so the same Focus setting can give a sharp beam edge and a soft gobo, or the
  reverse.

Camera controls are the whole interaction:

| Gesture | Result |
|---|---|
| wheel over the body | dolly along the line of sight, about one metre per notch; no orbit |
| left drag | turn the camera: right turns right, up looks up, 0.3° per point, pitch clamped at ±89°; position does not move |
| right drag | pan the camera on its right/up basis, content follows the pointer; no turn, no dolly |

Each window owns its camera and its rendered texture. Two viewers are
independent; closing one discards both. No camera is saved, and no camera
command exists.

Positions and profile fields are show data. Cameras and textures are UI state:
never in the show, never in the desk, never sent through `App::execute`.

## Design

### Profile format `.olft` v2 and show v18

`FixtureType` owns optional `Optics`:

```rust
pub struct Optics {
    pub focus_near_m: f64,    // default 2.0
    pub focus_far_m: f64,     // default 30.0
    pub aperture_m: f64,      // default 0.08
    pub default_focus: f64,   // default 0.5
}
```

`ChannelFunction` also owns optional `gobo: Option<String>`. Valid pattern IDs
are `breakup`, `dots`, `star`, `ring` and `slit`. `.olft` v2 writes both fields;
v1 files still load with defaults and are saved as v2. `builder.rs` rejects
non-finite or non-positive focus distances, `focus_far_m < focus_near_m`,
non-positive or non-finite aperture, `default_focus` outside 0..=1, and unknown
gobo IDs. GDTF wheel media stays out of scope; known GDTF set names map to the
same pattern IDs and anything else falls back deterministically.

`SHOW_VERSION` is 19 (v18 added these fields; v19 adds multi-type presets) and
`READABLE_VERSIONS` covers 1..=19. A v17 or older show loads with defaults;
unknown embedded built-in Generic profiles are upgraded on load, and the
library upgrades exact untouched legacy built-in files while leaving edited or
imported profiles alone. Saving writes the current version. **Both the current
show format and `.olft` v2 are one-way: an older build cannot read them. Make
backups before downgrading.** The v17/v15 loaders, profile upgrade and `.olft`
v1 loader are tested.

### One stage for the sheet and the rig

`Engine::listings()` builds the sheet, the sheet table and the 3D rig from one
`Stage` inside `with_stage`. A cue fade or effect therefore cannot show one
value on the Fixture Sheet and another in the viewer.

`RigFixture` carries the saved position plus the rendered look:

```rust
pub struct RigFixture {
    pub number: u16,
    pub position: RigPosition,
    pub pan_degrees: f64,
    pub tilt_degrees: f64,
    pub dimmer: f64,
    pub color: Rgb,                    // unchanged sRGB data
    pub color_linear: [f64; 3],        // converted once per snapshot
    pub beam_degrees: f64,
    pub focus: Option<f64>,            // Physical Focus level 0..=1
    pub gobo: Option<String>,          // resolved pattern ID
    pub optics: Optics,
    pub error: Option<String>,
}
```

- Focus is read through `physical_at_level`; the active discrete Gobo set is
  resolved through the existing channel level. Old `Gobo 1`…`Gobo 5` names map
  to deterministic fallback patterns; Open has no gobo.
- `color.rs` keeps `Rgb` public data unchanged and adds linear-light helpers
  `to_linear`, `from_linear`, `srgb_to_linear` and `linear_to_srgb`.
- Pan and tilt are physical degrees centred on the channel midpoint; a missing
  dimmer is full; a missing Zoom falls back to 20°; an unreadable mode keeps its
  row and error and casts no beam.

### Shared beam maths

`crates/desktop/src/view3d.rs` is pure headless maths. One `BeamModel` is built
from fixture position, pan, tilt, zoom, Focus level, gobo and the floor height:

- The cone is an apex, unit axis, tangent basis, half-angle and focus data.
- `edge_direction` gives a unit ray on the cone boundary; `edge_floor_hit` is
  the same ray/plane intersection; `floor_footprint` collects those hits. There
  is no separate ellipse formula, so every edge ray that reaches the floor lands
  exactly on the pool boundary. Shallow beams produce the true conic section.
- Focus maps logarithmically between `focus_near_m` and `focus_far_m`. A Zoom
  factor `(20° / beam°)^0.35` shifts that range, so the focused distance changes
  when Zoom changes. The gobo focal distance is `beam focus * 1.18`, a separate
  plane from the beam focus. Relative defocus is
  `4 * aperture / tan(half_angle) * |D - F| / (D + F)`, so it is symmetric on
  both sides of focus and a wider beam has more depth of field. The beam edge
  and the gobo image use their own plane: edge softness is set once from the
  defocus at the surface distance, so every ray keeps the same angular edge
  profile to the floor, while gobo blur uses the gobo focus and changes with
  distance. Without a Focus channel the beam is sharp at its surface hit and
  the gobo is sharp at its surface distance.
- A fixture on or below the floor casts no beam. An upward beam ends in air and
  has no floor pool. Reach is capped at 30 m.

### Tile light renderer

`crates/desktop/src/view3d/light.rs` is pure Rust with no egui, GL call, new
dependency or `unsafe`. Each tile renders into a linear RGB buffer with a depth
buffer, tone-maps to sRGB, and uploads one egui texture. Labels and markers stay
crisp in egui; the image clips strictly to the pane rectangle.

1. **Solid scene.** Floor, one-metre grid, origin marker and fixture bodies are
   drawn first with a z-buffer, storing linear base colour, depth, normal and
   owner fixture index. Solid geometry stays at the full tile resolution (bounded
   only at 3 000 000 pixels). Grid lines are thin anti-aliased world lines
   (0.004 m half-width) over a quiet palette: ground sRGB (11, 13, 17), grid
   (20, 24, 31), and a short 0.24 m origin cross in (20, 31, 26).
2. **Surface light.** For floor and body hits, the shared cone test supplies
   axial distance and normalized radius. Exact beam/floor and beam/body hits use
   the same fixed cone, fixed angular edge softness, gobo plane blur and gobo
   mask as the shaft. Edge brightness is full inside `1 - softness`, fades
   smoothly to zero at radius 1 and is zero outside. Because softness does not
   change along the beam, the edge profile stays fixed along straight rays from
   the fixture; distance only attenuates brightness, so the shaft and floor pool
   meet on the same boundary.
   Floor pools and body-surface lighting stay at full display resolution up to
   256 lit beams. Above 256 beams, floor pools use a scaled surface-light buffer
   (0.34, 0.22 and 0.12 linear scale) added back with bilinear filtering, and
   fixture bodies keep their solid base shading without extra body-surface
   light.
3. **Volumetric light.** View rays are intersected analytically with the fixed
   geometric cone `radial <= 1`. There is no expanding soft support, curved
   beam envelope or distance-dependent edge softness. The chord is clipped to
   the first solid hit and integrated with Gauss-Legendre quadrature using the
   shared edge profile: 6, 5, 3, 2 or 1
   depth samples for up to 4, 16, 64, 256 or more beams. Shaft hulls are only
   conservative screen bounds: the apex plus one circumscribed end ring,
   extended to the far floor crossing of the upper cone edge for tilted beams.
   The soft shaft buffer uses an adaptive scale: 1.0 up to 4 beams, 0.75 to 16,
   0.32 to 64, 0.22 to 256, 0.13 to 1 024, 0.09 to 2 048 and 0.05 above that.
   It is bilinearly upsampled into the full-resolution surface and solid image.
4. **Gobos.** Procedural masks are cached by ID. Each mask stores 33 pre-blurred
   levels, from a crisp 256-pixel mask down to a soft 16-pixel level, built once
   from a cached nine-tap disk table. The blur ladder is fine enough that a
   small focus change still changes the image without blending two textures per
   pixel. The same projected coordinates and mask control the floor image and
   the beam shaft; dark gobo areas remove light. The floor image is foreshortened
   by the real hit geometry.
5. **Colour and tone.** Fixture sRGB is converted to linear once per snapshot,
   multiplied by dimmer and surface/volume gains, added across all beams, then
   passed through a fast highlight roll-off approximating `1 - exp(-3x)` and a
   prebuilt sRGB lookup table. Empty sky rows copy a precomputed background
   pixel. White emits neutral white, coloured beams keep their hue, overlapping
   beams brighten toward white, and dark gobos remove light. There are no black
   alpha fills.

`SceneRenderer` caches the projection and solid scene by tile size, camera and
solid-body fingerprint, so a snapshot that only changes dimmer, colour, focus or
gobo reuses the floor, grid and bodies. The GUI keeps one `SceneRenderer`,
texture and render key per open viewer; the texture re-renders only when the
tile rectangle, camera or rig fingerprint changes. Gobo masks and blur levels
are global `OnceLock` caches.

### Efficiency and level of detail

- Each beam is clipped to its projected row spans for the surface pool,
  volumetric shaft and body box. Off-screen fixtures, zero dimmer, error rows,
  floor-level fixtures and zero-colour fixtures are skipped.
- Output pixels always match the tile's display resolution, capped only at
  3 000 000 pixels so a maximised 4K viewer cannot demand unbounded memory and
  the short side stays at least 12 pixels. Floor, grid, bodies and normal-rig
  gobo pools are full resolution. Only very large rigs step their surface-light
  and volumetric buffers down in stable stages; beams are never silently dropped
  at the normal 64-beam limit.
- Large images, volumes and surfaces render in dynamic row bands with scoped
  standard-library threads (at most 8) writing directly into preallocated
  buffers. Beam hulls, floor-pool spans and volume spans are also prepared in
  parallel. Hulls are conservative screen bounds only: 48, 24 or 12 circumscribed
  end-ring samples after the apex, extending to the far floor crossing of the
  upper cone edge for tilted beams. Lower-polygon hulls are used only for rigs
  over 256 and 1 024 fixtures; the analytic cone test, not hull edges, decides
  the smooth visible outline. Unnormalised rays remove a square root per
  pixel, empty sky rows bypass tone mapping, and small tiles or rigs use the
  same code single-threaded.
- Existing world limits and snapshot cadence stay unchanged. The viewer reads
  the owned rig snapshot only; the engine lock is never held while painting.

The ignored benchmark is
`measure_light_render_cost` in `view3d/light.rs`. On the 8-core development host
at 960 × 675 display tile size, release average frame times were:

| Fixtures | Output / light buffers | Full frame | Light-only (cached solid) |
|---|---|---|---|
| 16 | 960 × 675, volume 720 × 506 | ≈118 ms | ≈84 ms |
| 64 | 960 × 675, volume 307 × 216 | ≈105 ms | ≈76 ms |
| 500 | 960 × 675, surface 326 × 230, volume 125 × 88 | ≈108 ms | ≈83 ms |
| 4 096 | 960 × 675, surface 115 × 81, volume 48 × 34 | ≈154 ms | ≈105 ms |

The 16- and 64-fixture cases render every floor pool, body and solid at full
display resolution while their soft shafts use adaptive buffers; the 500- and
4 096-fixture cases use adaptive light-buffer detail while still drawing crisp
full-resolution solid floor, grid and bodies and rendering every beam. The
benchmark is a repeatable measurement on one host, not a frame rate guarantee
for slower machines. The engine listing measurement remains in `engine.rs`; its
snapshot cadence floors are unchanged.

### Tests

- **profiles and show** — `.olft` v1 loads with default optics and saves as v2;
  invalid optics and gobo IDs are rejected; the generic moving spot has named
  gobos and Focus; every built-in RGB, RGBW, wash and spot additive channel has
  `default_raw == 255` and home 1.0; v17 loads and upgrades embedded old
  built-ins to full additive homes and saves as v18; untouched old RGB, RGBW,
  wash and spot built-ins upgrade in the library while edited copies stay
  untouched; an explicit non-zero profile default is respected.
- **engine** — one `Stage` feeds sheet and rig; rig rows expose linear colour,
  Focus via physical level, resolved named gobo, fallback pattern for old
  `Gobo 3`, and `None` for Open; optics limits come from the profile.
- **shared geometry** — edge rays and floor footprint agree; shallow beams use
  the real conic footprint; focus is sharp at its plane and softer away; the
  sharp Focus level moves with surface distance and Zoom; Focus sets one edge
  softness for the whole beam and lands on the sharp minimum when focused at
  the surface; the gobo focal plane is separate from the beam focal plane; zero
  dimmer or fixtures on/below the floor cast nothing; upward beams have no
  pool; old gobo names map to fallback patterns.
- **renderer pixels** — white beam is bright and neutral; coloured beam keeps
  its hue; overlapping beams add brightness; floor pool matches the cone
  boundary pixel-for-pixel; defocused edges fade inside the fixed cone in both
  the shaft and the floor pool and stay dark outside it; focus softens the edge
  inward without moving the cone boundary; every ray keeps one fixed edge
  profile to the floor; low-Focus shaft edges stay straight from fixture to
  floor with width scaling by distance instead of stalling; straight shaft
  support holds across several rows for vertical and tilted beams at low,
  middle and high Focus, with no light outside the exact cone; a shallow beam
  with an upward edge ray
  still lights the floor through the shaft-hull fallback; dense cone-envelope
  points stay inside every hull segment tier and its row spans; the floor-pool
  hull contains the exact cone boundary for vertical and tilted beams in every
  segment tier; a 16-beam focused shaft edge stays sharper than its defocused
  edge; gobo
  creates dark and light areas in pool and beam;
  focus distance changes sharpness and the gobo focus differs from the beam
  focus in pixels; a small focus change changes gobo blur continuously; the
  floor grid is thin and low-contrast; fixture bodies hide light behind them;
  small tiles stay inside their size; display sizing keeps full resolution and
  caps very large tiles; the scaled >256-beam surface path still lights the
  floor; empty sky rows copy the background pixel; the cache key changes with
  rig state.
- **egui paint** — the tile image fills the pane rect and labels stay inside the
  tile; a press reaches the pane's own layer; projection stays tile-relative.
- **camera and workspace** — all existing camera sign, pan, orbit, dolly,
  clip, workspace placement and resize tests stay green.
- **performance** — ignored benchmark records frame times at 16, 64, 500 and
  4 096 fixtures.
- **not tested here** — the window has not been opened on a display. Camera
  feel, final contrast, gobo readability and HDR appearance still need a
  real-display pass; this document does not claim the pixels were viewed.

## Boundaries

- No walls or trusses, shadows between fixtures, external gobo image files,
  prism beams, strobe animation or fixture rotation.
- Projection surfaces are the stage floor and fixture bodies only.
- No new dependency, no `unsafe`, no GL work and no change to DMX output, cues,
  preset capture or render timing.
- No selection mode, top bar, left tool rail, stage presets, camera presets,
  render-quality setting, label toggles, Setup or saved cameras.
- Positions and profile fields are show data; cameras and viewer textures are
  session UI state.

## Risks

- **Display tuning is unverified.** Constants are headless-tested, but actual
  contrast, bloom-like roll-off and gobo readability need a real display.
- **Format upgrades are one-way.** The current show format and `.olft` v2
  cannot be read by older builds. Backups are required before downgrading; old
  loaders and upgrades are tested.
- **Very large rigs trade light-buffer sharpness for time.** At 4 096 fixtures
  the full-resolution solid floor, grid and bodies stay crisp and keep their
  base shading, while the floor surface-light and shaft buffers use coarse
  adaptive scales, body-surface light is skipped and shafts use one depth
  sample; all beams still contribute floor light and bounds are never silently
  dropped at 64 beams.
- **All fixtures default to the origin.** A fresh rig is a stack until it is
  positioned; that is the requested default, not auto-placement.
- **Software renderer on the UI thread.** Rendering is isolated in a cache and
  uses scoped threads, but a machine with fewer cores will see longer frame
  times than the recorded development-host benchmark.
