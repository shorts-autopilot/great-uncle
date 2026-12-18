# 26 · 3D Viewer

**Rank** 10 (follow-up) · **Order** 26 · **Size** L · **Show format v18 (.olft v2)** · **Depends on** 11 (patch), 13 (profiles), 18 (desktop GUI), 25 (window workspace)

**State** built. The viewer keeps the existing positions, workspace and session
cameras. The light-rendering rebuild replaced the alpha-blended triangle
painter with a depth-correct additive software renderer, added Focus and gobo
optics, and made built-in colour profiles default to white. Visual display
testing on a machine with a display is still required.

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
  their additive colour channels to white, so an unprogrammed fixture is not
  black. An operator can still program black.
- **Generic Moving Spot** has five named gobos with metadata: Breakup, Dots,
  Star, Ring and Slit, plus Focus optics with a useful 50 % home. Named index
  commands (`Fixture 1 Gobo 2`, names) still work.
- Profiles without Focus stay sharp at their surface hit. Profiles with Focus
  map the channel through the near/far distance range; points at the focus plane
  are sharp, and blur grows with distance from it and aperture.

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

`SHOW_VERSION` is 18 and `READABLE_VERSIONS` covers 1..=18. A v17 or older show
loads with defaults; unknown embedded built-in Generic profiles are upgraded on
load, and the library upgrades exact untouched legacy built-in files while
leaving edited or imported profiles alone. Saving writes v18. **Both show v18
and `.olft` v2 are one-way: an older build cannot read them. Make backups before
downgrading.** The v17/v15 loaders, profile upgrade and `.olft` v1 loader are
tested.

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
- Focus maps logarithmically between `focus_near_m` and `focus_far_m`. Defocus
  grows with `|distance - focus distance|` and aperture, is zero at the focus
  plane, and widens and softens both the beam edge and gobo image. Without a
  Focus channel the focus distance is the surface hit, so the surface is sharp.
- A fixture on or below the floor casts no beam. An upward beam ends in air and
  has no floor pool. Reach is capped at 30 m.

### Tile light renderer

`crates/desktop/src/view3d/light.rs` is pure Rust with no egui, GL call, new
dependency or `unsafe`. Each tile renders into a linear RGB buffer with a depth
buffer, tone-maps to sRGB, and uploads one egui texture. Labels and markers stay
crisp in egui; the image clips strictly to the pane rectangle.

1. **Solid scene.** Floor, one-metre grid, origin marker and fixture bodies are
   drawn first with a z-buffer, storing linear base colour, depth, normal and
   owner fixture index.
2. **Surface light.** For floor and body hits, the shared cone test supplies
   axial distance and normalized radius. Exact beam/floor and beam/body hits use
   the same cone, edge softness, focus blur and gobo mask as the shaft.
3. **Volumetric light.** View rays are intersected with the cone analytically,
   clipped to the first solid hit and integrated additively along the ray.
4. **Gobos.** Procedural masks are cached by ID. Each mask stores nine
   pre-blurred levels built once from a cached nine-tap disk table; adjacent
   levels blend continuously, and the blur level follows Focus distance and
   beam radius. The same projected coordinates
   and mask control the floor image and the beam shaft; dark gobo areas remove
   light. The floor image is foreshortened by the real hit geometry.
5. **Colour and tone.** Fixture sRGB is converted to linear once per snapshot,
   multiplied by dimmer and surface/volume gains, added across all beams, then
   passed through a soft `1 - exp(-3x)` highlight roll-off and encoded to sRGB.
   White emits neutral white, coloured beams keep their hue, overlapping beams
   brighten toward white, and dark gobos remove light. There are no black alpha
   fills.

`SceneRenderer` caches the projection and solid scene by tile size, camera and
solid-body fingerprint, so a snapshot that only changes dimmer, colour, focus or
gobo reuses the floor, grid and bodies. The GUI keeps one `SceneRenderer`,
texture and render key per open viewer; the texture re-renders only when the
tile rectangle, camera or rig fingerprint changes. Gobo masks and blur levels
are global `OnceLock` caches.

### Efficiency and level of detail

- Each beam is clipped to its projected bounds. Off-screen fixtures, zero
  dimmer, error rows, floor-level fixtures and zero-colour fixtures are skipped.
- Coarse 8 × 8 blocks probe the cone before per-pixel work and skip empty corners
  of the bounds. Thin or small beams (a narrow bound or under 6° half-angle)
  bypass the probe so no beam can vanish.
- Internal resolution is deterministic from tile size and the number of lit
  fixtures: a large tile is capped at 64 000 internal pixels and large rigs step
  down in stable stages. Beams are never silently dropped at the normal 64-beam
  limit; lower resolution and lower volume sample counts are used instead.
- Volume integration uses 3 samples up to 64 beams, 2 up to 512 and 1 above
  that. Large images render in row bands with scoped standard-library threads
  (at most 8); small tiles and small rigs use the same code single-threaded.
- Existing world limits and snapshot cadence stay unchanged. The viewer reads
  the owned rig snapshot only; the engine lock is never held while painting.

The ignored benchmark is
`measure_light_render_cost` in `view3d/light.rs`. On the 8-core development host
at 960 × 675 logical tile size, release average frame times were:

| Fixtures | Internal size | Full frame | Light-only (cached solid) |
|---|---|---|---|
| 64 | 302 × 212 | 100 ms | 78 ms |
| 500 | 108 × 76 | 87 ms | 70 ms |
| 4 096 | 17 × 12 | 148 ms | 132 ms |

The 64- and 500-fixture cases stay near interactive rates; a 4 096-fixture rig
uses coarse internal resolution as its level of detail while still rendering
every beam. The benchmark is a repeatable measurement on one host, not a frame
rate guarantee for slower machines. The engine listing measurement remains in `engine.rs`; its snapshot
cadence floors are unchanged.

### Tests

- **profiles and show** — `.olft` v1 loads with default optics and saves as v2;
  invalid optics and gobo IDs are rejected; the generic moving spot has white
  homes, named gobos and Focus; v17 loads and upgrades embedded old built-ins
  to white homes and saves as v18; untouched old RGB, RGBW, wash and spot
  built-ins upgrade in the library while edited copies stay untouched.
- **engine** — one `Stage` feeds sheet and rig; rig rows expose linear colour,
  Focus via physical level, resolved named gobo, fallback pattern for old
  `Gobo 3`, and `None` for Open; optics limits come from the profile.
- **shared geometry** — edge rays and floor footprint agree; shallow beams use
  the real conic footprint; focus is sharp at its plane and softer away; zero
  dimmer or fixtures on/below the floor cast nothing; upward beams have no
  pool; old gobo names map to fallback patterns.
- **renderer pixels** — white beam is bright and neutral; coloured beam keeps
  its hue; overlapping beams add brightness; floor pool matches the cone
  boundary pixel-for-pixel; gobo creates dark and light areas in pool and beam;
  focus distance changes sharpness; fixture bodies hide light behind them;
  small tiles stay inside their size; the cache key changes with rig state.
- **egui paint** — the tile image fills the pane rect and labels stay inside the
  tile; a press reaches the pane's own layer; projection stays tile-relative.
- **camera and workspace** — all existing camera sign, pan, orbit, dolly,
  clip, workspace placement and resize tests stay green.
- **performance** — ignored benchmark records frame times at 64, 500 and 4 096
  fixtures.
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
- **Format upgrades are one-way.** Show v18 and `.olft` v2 cannot be read by
  older builds. Backups are required before downgrading; old loaders and
  upgrades are tested.
- **Very large rigs trade sharpness for time.** At 4 096 fixtures the internal
  image is deliberately coarse and the shaft is one-sample; all beams still
  contribute floor light and bounds are never silently dropped at 64 beams.
- **All fixtures default to the origin.** A fresh rig is a stack until it is
  positioned; that is the requested default, not auto-placement.
- **Software renderer on the UI thread.** Rendering is isolated in a cache and
  uses scoped threads, but a machine with fewer cores will see longer frame
  times than the recorded development-host benchmark.
