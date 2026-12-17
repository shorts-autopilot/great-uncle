# 26 · 3D Viewer

**Rank** 10 (follow-up) · **Order** 26 · **Size** L · **Show format v16** · **Depends on** 11 (patch), 18 (desktop GUI), 25 (window workspace)

**State** built. The three phases landed together: positions are show data, the
window and camera are in the workspace, and the stage draws live fixture bodies,
beams and floor pools from the same rendered levels as the Fixture Sheet.

## Problem

A patched fixture has a number, a type, a mode and a DMX address, but no place
on a stage. The Fixture Sheet can say that Pan is at 0°; it cannot show that the
fixture is hanging stage left and pointing at the downstage edge. MVR import
counts fixture `Matrix` elements and throws them away because nothing reads a
position, so a real rig arrives as a patch with no geometry.

The desk needs the first visual layer an operator expects: a view of the rig in
space, from any angle, with the programmer and playback visible as light. It
does not need a full previz product. The scene is fixtures, beams and a floor;
the camera is a session control; nothing here changes DMX output.

The reference is grandMA3's 3D window: a dark stage, red and white beams, truss
overhead and light pools on the floor. Its top bar, selection rail, stage and
camera presets, render-quality menu and Setup button are deliberately out of
scope; the image is inspiration, not a specification to copy.

## Behaviour

```text
Fixture 1 Position 2 0 -3
Fixture 1 Thru 4 Position 0 5 6
Group 1 Position -2 1 4
```

Positions are metres on the stage axes: +X stage left, +Y upstage, +Z height,
floor at z = 0. The origin is the default, so an unpositioned fixture stands at
`(0, 0, 0)`. The message never prints a unit:

```text
Fixture 1 position 2 0 -3
Group 1 position -2 1 4
```

`Add Window → 3D Viewer` opens a normal tile in the workspace: title bar, close
button, title-bar drag and corner resize behave exactly like every other
window. The body is a dark stage with a one-metre grid, an origin marker, a
marker at every fixture position (a full body for the nearest 128), a number on
the nearest ones, and — when the fixture has height and dimmer — a translucent
cone and an elliptical floor pool tinted by its colour.

Camera controls are the whole interaction:

| Gesture | Result |
|---|---|
| wheel over the body | dolly along the line of sight, about one metre per notch; no orbit |
| left drag | turn the camera: right turns right, up looks up, 0.3° per point, pitch clamped at ±89°; position does not move |
| right drag | pan the camera on its right/up basis, content follows the pointer; no turn, no dolly |

Each window owns its camera. Two viewers are independent; closing one discards
its camera, exactly like the session-only layout. No camera is saved, and no
camera command exists.

Positions are show data: saved, validated, undoable, journaled and refused while
the desk is locked. Cameras are UI state: never in the show, never in the desk,
never sent through `App::execute`.

## Design

### Show format v16

`RigPosition { x, y, z }` (all `f64`) lives in `show.rs`; every `Fixture` owns
one:

```rust
pub struct Fixture {
    // patch fields …
    #[serde(default, skip_serializing_if = "RigPosition::is_default")]
    pub position: RigPosition,
}
```

- `SHOW_VERSION` is 16 and `READABLE_VERSIONS` covers 1..=16.
- A v15 document loads with every position at the origin; saving writes v16.
- The origin is omitted from the file, so a patch-only show stays as small as
  before.
- Validation rejects a non-finite coordinate and any coordinate outside
  ±10 000 m, naming the fixture. A hand-edited document cannot put the camera
  or the renderer into a degenerate state.
- Unknown keys inside `position` are rejected like every other unknown show
  field.

The format is one-way: an older build cannot read a v16 show. The v15 loader
is tested, and the release note says a backup is required before downgrading.

### Command grammar

`Command::SetPosition { fixtures, group, position }`. The parser diverts
`Fixture 1 Position <x> <y> <z>` and `Group 1 Position <x> <y> <z>` only when
exactly three signed numeric tokens follow `Position`. That narrow rule keeps
the existing forms working:

- `Fixture 1 Position` still lists the position channel sets;
- `Fixture 1 Position 2` still selects set 2;
- `Fixture 1 Position 1 2` is an error, not a partial placement.

A dedicated coordinate reader accepts a leading `-` (the general number reader
does not), rejects `NaN`/`inf` at parse time, and checks the stage limit. The
help text and the command-line tests cover all four forms.

`Engine::set_position` resolves fixtures or a group through the same
`home_targets` path as Home, then calls `mutate`: the write is revisioned,
undoable, journaled and lock-aware. It labels a fixture target `Fixture 1` and a
group target `Group 1`, so the message reads like the command that made it.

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
    pub color: Rgb,
    pub beam_degrees: f64,
    pub error: Option<String>,
}
```

- Pan and tilt are physical degrees measured from the channel's midpoint. A
  symmetric `-270..270` profile reads 0° at 50 %, and an imported `0..540`
  profile also reads 0° at 50 %, which is the neutral direction.
- Dimmer is the rendered 0..=1 level. A mode with no Dimmer channel is fully on.
- Colour comes from `color::swatch`, so additive RGB, subtractive CMY and a
  colour wheel all tint the beam the way the desk says they should. A mode with
  no colour system uses neutral grey.
- Beam angle is Zoom, BeamAngle or Beam when the mode has one, else 20°.
- An unreadable mode keeps its row and error; the viewer draws a marker rather
  than inventing a look.

`Listings.rig` is owned data: the UI never re-derives a position or a level.

### Camera and projection

`crates/desktop/src/view3d.rs` is pure, headless maths exported from the
desktop library. It has no egui or engine dependency.

- Z-up world, +Y upstage, +X stage left.
- `Camera { position, yaw_degrees, pitch_degrees }`, no roll. Forward is
  `(sin(yaw)cos(pitch), cos(yaw)cos(pitch), sin(pitch))`; yaw 0 faces +Y and
  pitch 0 is level. The default is `(0, -12, 5)`, yaw 0, pitch -8°: far enough
  back and high enough that a rig at 7 m trim is still inside a 960 × 675 pane
  on the first frame.
- Screen right is `forward × +Z`; screen up is `right × forward`.
- Perspective projection uses a 45° vertical field of view and the viewport
  aspect. Depth is the camera-space distance along forward.
- A `Viewport` is the pane's own rectangle on screen: the top-left corner and
  the size. Projection centres on that rectangle, so a small tile shows the
  same picture as a large one, scaled and centred on itself rather than on the
  screen; a window that fills the workspace is only the largest case. Pan
  reads the rectangle's height, and a right drag that begins inside it keeps
  panning when the pointer crosses its edge.
- Points at or behind the 0.05 m near plane are invisible. Segments are clipped
  to the near plane. Polygons are clipped with one Sutherland–Hodgman pass, so
  a beam that crosses the camera plane still draws its visible part.
- Dolly moves `position` by `forward × scroll × 0.025` and changes nothing
  else. One wheel notch is 40 points at egui's default line-scroll speed, hence
  exactly one metre.
- Pan computes world units per point from the field of view, viewport height
  and the origin's distance from the camera: `2 · distance · tan(fov/2) /
  height`, so the scale does not collapse when the camera turns away. Moving the
  camera by the opposite of the pointer delta makes content follow the pointer;
  basis and angles are untouched.
- Orbit adds `dx · 0.3°` to yaw and subtracts `dy · 0.3°` from pitch, then
  clamps pitch. The position is not changed.

All of these signs are pinned by unit tests, including that dolly is
forward-only, pan is orthogonal to the view, orbit does not translate, pitch
clamps, and two cameras keep independent state.

### Painting

`crates/desktop/src/gui/view3d.rs` turns projected points into egui shapes. It
uses `Painter` and `Shape::convex_polygon` only: no GL calls, no depth buffer, no
new dependency, no `unsafe`.

Draw order:

1. dark background, ground quad and one-metre grid;
2. origin axes;
3. opaque fixture bodies, far to near; each body is a small six-face box with
   its faces sorted by depth;
4. beams, far to near: 16-segment cones from the fixture to the floor (8
   segments on a large rig), each triangle clipped at the near plane and filled
   with the fixture colour at an alpha scaled by dimmer;
5. elliptical floor pools, stretched along a shallow beam;
6. numbered markers and labels, last.

The painter's algorithm can show an ordering artefact where translucent beams
overlap. Drawing beams after opaque bodies and labels last removes the common
cases; a real depth pass is a future item, not a reason to add a GL pipeline
now.

### Geometry and performance

`beam_direction(pan, tilt)` points straight down at zero and lifts towards the
horizon as tilt rises. `beam_geometry` intersects the direction with z = 0,
clamps the reach to 30 m, and builds the end ring and floor footprint. A fixture
on or below the floor casts no beam; an upward beam ends in the air and has no
pool. A straight-down beam gets a circular pool; a shallow beam gets an ellipse
with the long axis along its travel.

A large rig must not stall the painter:

- every fixture still gets a marker;
- full boxes are drawn only for the 128 nearest fixtures;
- full beams only for the 64 nearest that cast one — 16 segments each, or 8 on
  a rig over 64 fixtures;
- numbers only for the 64 nearest;
- fixtures the camera has passed are skipped.

The `listings()` measurement is an ignored test (`measure_fixture_listing_cost`
in the engine) that prints the full listing and rig-only times for 500 and
4 096 fixtures. On the development host, release, 500 fixtures measured
about **16 ms** full and **5 ms** rig-only; 4 096 measured about **130 ms** and
**44 ms**; unoptimised, 500 was about 78 ms / 27 ms.

The desktop therefore refreshes only `App::rig_snapshot()` while a large viewer
is open, and takes the full snapshot less often: a small rig takes both at
50 ms, a rig over 64 fixtures takes the full snapshot at 250 ms and the rig at
50 ms, and each further 512 fixtures stretches both floors (4 096 fixtures:
full every 2 s, rig every 400 ms). That keeps the measured build from claiming
the whole UI thread. The engine lock is held only while a snapshot is built,
never while painting.

`App::rig_snapshot()` calls `Engine::rig_rows()`, which shares the same
`with_stage` path as the Fixture Sheet but folds only the rig. It returns an
owned vector.

## Implementation plan

1. Add `RigPosition`, the fixture field, validation, show v16 and the v15 load
   test.
2. Add the command variant, the signed coordinate reader, the four-form parser
   tests, and the engine write through `mutate`.
3. Add `RigFixture` and `Listings.rig`, build them from the same `Stage`, and
   re-export from engine and app.
4. Add `WindowKind::ThreeD`, the camera map and the viewer body; keep the
   existing frame, drag, resize and close gestures untouched.
5. Add the pure projection and beam maths with unit tests, then the painter.
6. Add the 50 ms/250 ms snapshot policy and the targeted rig snapshot.
7. Measure 500 fixtures, cap beam/body detail, update the docs and the
   completeness ledger.

## Tests

- **show** — v15 loads at the origin and saves as v16; v16 round-trips a
  non-zero position; the origin is omitted; unknown position keys are rejected;
  NaN and out-of-range coordinates are validation errors.
- **command** — fixture and group placement parse; the bare `Position` listing,
  the set index and a two-number `At`-less form are unchanged; out-of-range
  coordinates fail before anything is written.
- **engine** — a position is saved, undone and redone; a group placement reaches
  every member; the message is unitless.
- **listing** — one stage feeds sheet and rig; pan and tilt are centred; a
  missing dimmer is full; RGB, CMY and wheel colours tint; zoom falls back to
  20°.
- **camera** — projection centre and axis signs; the viewport origin, so the
  same stage lands in the centre of a tile wherever the tile sits and a
  smaller pane shows it scaled down; pan scale following the pane height; the
  paint path run against a real egui context, where every small shape must
  land inside an off-origin tile;
  near-plane clipping of points, segments and polygons, including that a
  vertex clipped at the plane still draws; dolly forward-only; pan follows the pointer and never
  turns; orbit clamps and never translates; two cameras stay independent.
- **geometry** — beam direction at centre and with pan/tilt; floor distance and
  radius; no beam at floor level; no pool for an upward beam; elliptical pool.
- **workspace** — 19 kinds, no duplicates, `3D Viewer` first alphabetically and
  present in Common and Tools, default 8 × 6 and minimum 2 × 2.
- **existing suite** — every other pane, command and format test stays green.
- **performance** — an ignored measurement prints full and rig-only snapshot
  timings at 500 and 4 096 fixtures.
- **not tested here** — the window has not been opened on a display in this
  environment. The camera constants, drag feel and final contrast still need a
  real-display pass; the release gate records that, not a claim that the pixels
  were seen.

## Boundaries

- No selection mode, top bar, left tool rail, stage presets, camera presets,
  render-quality setting, label toggles, Setup or saved cameras.
- No fixture rotation, arrangement/calibration tool, MVR matrix/truss/mesh
  import, pixel mapping or multiple stages.
- No new dependency, no `unsafe`, no GL work and no change to DMX output, cues,
  palettes or render timing.
- Positions are show data; cameras are session UI state. There is no command
  that moves a camera and no camera in the show file.
- The reference image is inspiration only; no grandMA3 artwork is copied.

## Risks

- **Painter's algorithm.** Overlapping translucent beams can sort imperfectly.
  Primitive ordering, beam-last drawing and labels last mitigate it; a depth
  pass is a future item.
- **Camera feel cannot be validated headlessly.** Constants live in one module
  and the display pass tunes them.
- **v16 is one-way.** Older builds cannot read v16. Backups and the v15 loader
  are tested, and release notes say so.
- **All fixtures default to the origin.** A fresh rig is a stack until it is
  positioned. That is the requested default, not auto-placement.
- **Large rigs.** Detail is capped and the snapshot floors stretch with the
  patch; the 500- and 4 096-fixture measurements are the guard, not an
  assumption. A 4 096-fixture rig still spends about 18 % of the UI thread on
  snapshots while a viewer is open, and its beams update every 400 ms.
