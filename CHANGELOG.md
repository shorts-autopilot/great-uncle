# Changelog

All notable changes to OpenLight are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/) once it reaches 1.0.

## [Unreleased]

### Added

- **One-type preset windows, multi-type Presets pool, Dynamic pool and endless
  grid-aligned pool tiles.** The Add Window picker gains a **Presets** tab
  holding Dimmer, Position, Gobo, Color, Beam, Focus, Control, Shapers,
  Presets and Dynamic. Each feature window shows only its own preset pool as a
  bare grid of tiles whose pitch matches the 12 × 8 workspace background grid
  (one tile per cell, a thin two-point seam). **Dynamic** follows the selected
  Encoder Bar tab, which is now desk state shared by every Encoder Bar window,
  and its title bar names the pool it shows. The **Presets** window is one
  multi-type pool with no feature bands: one preset number holds several value
  types in one tile, labelled with its stored name, and the Pools window
  shows that Presets band first. The engine adds `Store Preset <n> ["name"]`
  (stores every feature pool with programmer values at that number),
  `At Preset <n>` (applies them all) and `Delete Preset <n>` (deletes them
  all); the typed forms are unchanged, and a typed preset store still captures
  only that pool's values (covered by an engine test); re-storing a multi-type
  preset replaces its whole set of feature pools, and mixed feature names are
  neither prefilled as one name nor shown as one in the delete question. Every
  single-pool window — typed presets, Presets, Dynamic, Groups, Worlds,
  Filters and Effects — is a bare grid with no separate title bar, band header
  or programmer message line: its tiles fill the window's whole grid footprint
  aligned to the workspace base grid (a 3-wide, 5-tall window shows 3 columns
  of 5 rows), with the title, drag strip and close `×` as a compact overlay on
  the top row. The grid is endless and dynamic: it fits the cells to the
  window size, reflows rows on resize, scrolls down except when one cell tall
  (minimum 2 × 1; one endless row scrolling across), hides its scroll bars,
  and re-fits the cells and returns to the first slot when a window is added or
  resized. The Pools window keeps stacked bands (Presets first, then
  Sequences, Groups, Worlds, Filters and Effects) with hidden vertical scroll
  bars and no programmer message line. Show and desk formats are unchanged.
- **Data pools as tile grids with Store.** The Pools, Presets, Groups, Worlds,
  Filters and Effects windows are now grids of square tiles, stacked as bands
  in the Pools window and shown as a single bare pool grid in the other
  windows: a slot that holds an object is a lighter tile with the object's
  name, and an empty slot is dark and blank apart from its small slot number.
  Each Pools band keeps a full empty row beyond its last stored object. Clicking an object tile
  recalls it (a preset applies to the programmer, a group selects, a world or
  filter switches on or off, an effect starts or stops, a sequence becomes the
  active sequence); right-clicking an occupied tile asks before running its
  `Delete` command. With `Store` in the command line (the Store keyword
  anywhere in the line, as the desk's Store key leaves it), a click on any
  tile, dark or occupied, opens a dialog that asks for the object's name
  (prefilled on an occupied tile) and `Please` or Enter runs the pool's
  `Store` command — preset (`Store Preset <Feature> <n>`), group, world,
  effect or filter (with feature chips for the pools the fixture types
  declare), or a sequence (`Store Cue 1 "<name>" Sequence <n>`, which stores
  cue 1 of a new sequence) — so a new preset appears on its tile with the
  programmer's values. A failed store keeps the dialog open with its error and
  keeps Store in the command line; a successful store clears the command line,
  and Escape or Cancel closes the dialog and clears Store. Closing a pool
  window closes its dialog. `Listings` gains `preset_pools`. Show and desk
  formats are unchanged.
- **Desk input dialog on every right-click editable value, two-step Clear and Go wrap.**
  The shared input dialog now follows the desk input interface: an
  `[Absolute] Edit '…' […]` header, value preview, numeric keypad with the
  green Please / red Clear / = row, and one list beside it — the attribute's
  Channel Sets for a discrete value, otherwise the Presets of the tab's
  feature pool; the edit keys, Specials toggles and desk action keys between
  them are gone everywhere. Right-clicking an editable value field opens it:
  a Sequence Sheet cell, an active Encoder Bar box (with the presets of the
  tab's feature pool on the right and the attribute's channel sets; a chosen
  preset runs `At Preset <pool> <n>`), a Playbacks executor fader or the grand
  master (`Executor n At <pc>` / `Master Grand At <pc>`), or a Patch address
  (re-patches the fixture). A rejected entry keeps the dialog open with its
  error; Escape or the close button closes it unchanged. Bare `Clear` now
  drops the selection and keeps the programmer values; a second `Clear` with
  no selection (or `Clear Values` with no selection) clears the whole
  programmer, so playback drives the rig again. `Go` on the last cue of a
  sequence wraps back to its first cue instead of stopping. Show and desk
  formats are unchanged.
- **Sequence Sheet redo, active (main) sequence and shared input dialog.** A
  show with any sequence now always has an active (main) sequence. The desk
  stores `main_sequence` (optional in the desk file, which stays v1; a missing
  sequence falls back to the lowest with a warning), the Pools window lists
  every sequence in the Sequences pool with `active` or `Select`, and
  `Sequence <n> Select` (also `Sequence <n> Main` and `Select Sequence <n>`)
  changes it. Bare `Go`, `Go-`, `Back`, `Pause`, `Release` and `Go Cue <n>`
  (`Goto Cue <n>`) target the active sequence; an explicit `Sequence n` or
  `Executor n` still wins. The first sequence stored in an empty show becomes
  the active one. `Go-` is a single word and steps back on the same target.
  The Sequence Sheet is now a Fixture-Sheet-style table of the active
  sequence: one row per cue with No, Name, Trig, Fade, Delay and MIB columns,
  frozen header row and frozen No column, a thin caption naming the active
  sequence, and the running cue row filled blue (at most one row: the newest
  run when the same sequence runs on two targets). Right-clicking Name, Trig,
  Fade, Delay or MIB opens the shared input
  dialog with the stored value, a value field, a keypad, trigger choices or
  On/Off controls, and a preset column on the right filtered to the pool that
  applies to the value. Please or Enter runs one `Cue <n> Name|Fade|Delay|Mib|
  Trigger … Sequence <n>` command (cue edits are undoable show edits); Escape
  or the close button closes it without a change. Cue settings are not preset
  values, so their preset column shows "No presets apply to this value."; the
  same dialog now also serves attribute, fader and patch values. Show format
  is unchanged. A bare `Go` now targets the active sequence instead of an
  assigned executor.
- **3D Viewer light-rendering rebuild.** The viewer now renders one clipped,
  depth-correct, additive linear-light image per open tile in pure Rust
  `view3d/light.rs` (no new dependency, GL call or `unsafe`), then tone-maps and
  encodes to sRGB and uploads one egui texture; crisp labels and markers stay in
  egui. White emits neutral white, coloured beams keep their hue, overlapping
  beams add brightness, fixture bodies hide light behind them, floor pools use
  the exact shared cone edge rays. Focus distance now depends on the surface
  distance and Zoom, and the gobo has its own focal plane behind the beam focal
  plane, so sharpness differs between the beam edge and the projected pattern.
  Profiles gain optional Focus optics (`focus_near_m`, `focus_far_m`,
  `aperture_m`, `default_focus`) and named gobo pattern IDs; `.olft` is now v2
  and still reads v1 with defaults. Every additive colour channel defaults to
  100 % (255 raw, 1.0 home) in built-in RGB, RGBW, moving wash and moving spot
  profiles, in profile construction and in legacy built-in upgrades, so
  unprogrammed fixtures are not black; explicit non-zero profile defaults are
  respected and subtractive CMY stays at 0. The generic moving spot gains five
  named gobos — Breakup, Dots, Star, Ring and Slit — with Focus optics; old
  `Gobo 1`…`Gobo 5` names keep deterministic fallback patterns.
  Show format v18 embeds these fields, upgrades untouched embedded built-ins on
  load and upgrades untouched legacy library files while keeping edited or
  imported profiles. **Show v18 and `.olft` v2 are one-way: keep a backup before
  upgrading or downgrading.** Floor, grid, fixture bodies and normal-rig gobo
  pools render at full display resolution (capped only at 3 000 000 pixels),
  with a much thinner, anti-aliased and quieter floor grid. Only very large
  rigs scale their floor surface-light and soft volumetric buffers down, body-
  surface light is skipped above 256 beams while solid bodies keep their base
  shading, and all beams still contribute; the solid scene, projection, gobo
  blur ladder and viewer textures are cached. Headless tests cover colour, overlap,
  cone-boundary pools, gobos, distance and Zoom focus, the separate gobo focal
  plane, the gentle grid, full-resolution sizing, additive colour defaults,
  depth order and small tiles; the ignored `measure_light_render_cost` benchmark
  records roughly 118 ms full / 84 ms light-only at 16 fixtures, 105 / 76 ms
  at 64, 108 / 83 ms at 500 and 154 / 105 ms at 4 096 on the development host.
  Visual display testing is still required on a machine with a display.
- An Encoder Bar window: a landscape tile (default 8 × 3 cells, minimum
  4 × 2) with eight feature tabs — Dimmer, Position, Gobo, Color, Beam, Focus,
  Control and Shapers — above four encoder display boxes. Each tab fills the
  boxes with that feature pool's parameters for the selected fixtures and
  greys the unused boxes out, so Dimmer shows one encoder, Position shows Pan
  and Tilt, and Color shows Red, Green, Blue and White on a moving wash. Every
  active box has a virtual wheel that turns with the mouse wheel or a drag, its
  parameter name and its value; a continuous step moves 1% and a discrete
  channel steps one named set, clamped at the ends. Each step sends the existing
  `At <attribute> <percent>` command through the model; no new command, show
  format or desk format. The sheet listing now carries the unmastered base
  value and a discrete channel's named sets so the bar steps from the value a
  command edits and never from an effect or master reading. Its tab and drag
  state are session-only, and a wheel on a Dimmer stays correct while a grand
  master or blackout is down.
- A 3D Viewer window and fixture positions. `Fixture 1 Position <x> <y> <z>` and
  `Group 1 Position …` store metres on a Z-up stage (+X stage left, +Y upstage,
  +Z height), the origin is the default, and the reply prints no unit. The
  window is an ordinary workspace tile: the wheel dollies along the line of
  sight, a left drag orbits in place, a right drag pans so the content follows
  the pointer, and each window owns a session-only camera that is never saved
  or journaled. It paints a dark floor with a one-metre grid, an origin marker,
  fixture bodies and markers at every fixture position with numbers on the
  nearest ones; the light renderer, Focus/gobo profiles, white built-in homes
  and current v18 / `.olft` v2 formats are described in the rebuild entry
  above. While a viewer is open on a rig over 64 fixtures the desktop refreshes
  only the rig every 50 ms, stretching that floor for very large patches.
  Show format v16 introduced the per-fixture `position`; the origin is omitted
  from the file and a v15 show loads at the origin. **Show v18 and `.olft` v2
  are one-way — keep a backup before opening them in an older build.**
- The Patch window now follows the desk: a fixture table with FID, name, type,
  mode, address and the four Pan/Tilt DMX and encoder invert boxes. Right-click
  an address to edit it; each box runs `Fixture n Invert Pan|Tilt Dmx|Encoder
  On|Off`. **Insert New Fixture** covers the screen with a fixture library
  (search, Show/Library tabs, and manufacturer, fixture, mode and DMX layout
  columns) and **Import Fixture Type**, which opens the system file picker,
  copies the chosen `.gdtf`/`.olft` files into `~/.openlight/fixture-types` and
  imports them there, so they are in the library on every later start.
  **Select** opens the insert form with
  fixture type, mode, footprint, name, quantity, FID, IDType, CID, patch and the
  desk keypad; Please patches the fixtures into the table. A fresh installation
  is seeded with a small built-in Generic set — Dimmer, RGB PAR, RGBW PAR,
  moving wash and moving spot — and a profile already in the folder is never
  overwritten. The patch table no longer draws the universe strip as a fixture
  row: universes are read from the patch address and the fixture list holds only
  fixtures. Show format v15
  adds
  the per-fixture `invert` block; a v14 show loads with every flag off, and the
  DMX flags flip the rendered Pan and Tilt bytes.
- A window workspace model for the desktop GUI: a 12 × 8 snap grid, 18 window
  kinds, placement that prefers a clicked cell, non-overlapping move and resize
  rules, and close. Layout is session state rather than show/desk data, and
  every widget action still writes command text through `App::execute`. Command
  history is bounded at 100 entries. The window opens on the empty canvas; its
  chrome was stripped back so the UI can be rebuilt piece by piece on the
  operator's direction. The Add Window picker opens at the clicked cell, and a
  tile places that window there and closes the picker. Every one of the 18 kinds
  now draws a pane from the same `Snapshot` the terminal lists from, and its
  controls write the same commands: fixture sheet and patch, sequence sheet with
  transport, the five pool views, timecode viewer, playbacks and masters faders,
  running playbacks, DMX sheet, status, a Command Line prompt, and command line
  history. Each window also draws a thin outline on its grid footprint and a
  faint body fill, so the space it claims is visible. Closing a window no longer
  opens the picker in the cell it vacated. Board keys now append to the command
  line instead of running at once: Please or Enter submits the line and Escape
  clears it, while a fader drag still sends `Executor n At pc` live.
  The hardware/display proof remains the release gate.
- File management, backups and templates: saving over an existing show now
  leaves a timestamped show-only backup in a `backups/` folder (ten retained),
  and `Backup ["path"]` takes one explicitly. `Files ["folder"]` lists shows
  with size and UTC modification time; `Save As` writes under a new name;
  `Copy Show`/`Rename Show` move the show and its companion desk as a unit;
  `Delete Show` removes the working pair but keeps recovery files. `Save
  Template`/`Load Template` write and read a show without its desk. No show or
  desk format change; the hardware/display proof remains the release gate.
- Windows serial output: `generic:COM3` and `enttec:COM3` now open a native COM
  handle, configure 250000 8N2 or 57600 8N1, and preserve host-generated
  break/MAB for generic DMX. `--probe` discovers active COM ports from the
  `SERIALCOMM` device map, and a portable ZIP plus per-user PowerShell install
  scripts are included. The backend is cross-compiled and Windows-CI tested;
  no adapter timing has been measured, so physical Windows output remains part
  of the hardware release gate.
- MAtricks, Shuffle and Align: `MAtricks XBlock|XGroup|XWings|XWidth`
  divide a selection into value cells, `MAtricks Transform Mirror` reflects
  them, and `MAtricks Reset` clears the shape. `Shuffle [Seed n|Off]` gives a
  deterministic permutation, and `Align [<attribute>] <from> Thru <to>
  [Transition Linear|Sinus|Slow|Fast]` interpolates across the cells into the
  programmer, including fine-channel resolution. The shape and default
  transition are additive desk fields; show format is unchanged and the
  hardware/display proof remains the release gate.
- DMX input and merge: `--input 1=virtual` or `--input
  1=enttec:/dev/ttyUSB0` reads a universe on its own thread, and
  `Dmx 1 Merge Htp|Ltp|Off`, `Dmx 1 Priority Local|Input`, `Dmx 1 Loss
  Hold|Zero|Fade 2` and `Dmx 1 Timeout 1.5` control a per-universe merge.
  `Dmx`/`Dmx In` report transport, signal, peak, frames and errors; `Dmx 1
  Trigger 10 Sequence 2` fires a cue list on a rising slot edge, and `Dmx 1
  Snapshot` captures the incoming look into the programmer. Show format v14
  adds the universe merge fields; the desk file stays v1. The virtual reader is
  the tested path; the ENTTEC Pro reader is fake-link tested and physical
  input remains part of the hardware release gate.
- Executor pages: `Store Page 2 "Specials"`, `Page 2`, `Page Next`/`Page
  Prev`, `Delete Page 2` and `Assign Page 2 Executor 1 Sequence 3` bank
  executors without stopping playback. Executor numbers and runs are
  page-qualified, so the same number on two pages is two independent cue lists;
  fader, flash and solo handles are per page and the active page is shown by
  `Page`, `Status`, the GUI fader pane and the web remote. Show format v13 adds
  pages and upgrades every older show onto page 1; the desk file stays v1.
- A colour model: `Color` takes a name, hex, RGB, CMY, HSB or kelvin value and
  writes the selection's own system — additive RGB (with RGBW white
  extraction), subtractive CMY, or the nearest named set on a colour wheel.
  Bare `Color` lists each fixture's system, components and hex, and the sheet
  swatch now reads all three systems. No show or desk format change.
- A native desktop window, `openlight-desktop`: five panes, the command line,
  nine executor faders and a grand master. It is built on `openlight-app`, the
  shared startup and snapshot layer the console now uses too, and is behind the
  non-default `gui` feature. `--headless-smoke` loads and snapshots without a
  display for CI. See `docs/DESKTOP.md`.
- Structured engine listings (`Listings`, sheet/playback/pool/timecode rows and
  status lines) shared by the command line and the window.
- Release readiness: CI on Linux, macOS and Windows, a tested MSRV, archive and
  document limits on every untrusted input, property tests and fuzz targets for
  the show, GDTF, MVR and command parsers, and `--probe` (`Probe`) for measuring
  real DMX framing on a serial port.
- A macOS `termios` serial backend, and a fallback that builds on platforms
  without raw DMX framing.
- Packaging: a release tarball script, udev rules for common USB-serial DMX
  adapters, `SECURITY.md` and `CONTRIBUTING.md`.
- Render benchmarks under `crates/engine/benches/render.rs`.
- `--version` includes the short git hash when the binary was built in a
  checkout.

### Changed

- Lighting presets use **Preset** everywhere: commands (`Store Preset`,
  `At Preset`, `Delete Preset`, `Preset`/`Presets`, `Report Presets`), engine and
  front-end types, pool rows, help, completions, examples and documentation.
  The old pool name is gone. Show format v17 writes `presets`; a v16 or older
  show migrates its old preset-pool key on load. `Update Cue` keeps capturing
  the whole current programmer: the design note's "touched attributes" wording
  is corrected, and tests now show that concept captures all programmer values
  while attributes absent from the programmer keep their tracked cue values.
- Feature pools now follow the desk taxonomy for lens and beam controls: Zoom
  and Focus belong to Focus, and shutter, strobe, iris, prism, frost and beam
  attributes belong to Beam, even when a profile labels them differently. The
  built-in moving wash and moving spot profiles declare Zoom and Focus as Focus,
  and the Encoder Bar shows Zoom and Focus on the Focus tab and Strobe, Shutter,
  Prism and their peers on the Beam tab.
- Windows can spawn and resize much smaller. The minimum size drops to 2 × 2 for
  most panes (2 × 1 for the Command Line, Running Playbacks and Status) and
  4 × 2 for the Fixture Sheet, Sequence Sheet and Encoder Bar. When
  the screen has no room for a window's default rectangle, Add Window tries
  smaller sizes down to that minimum, largest area first. A clicked empty cell
  wins with the largest size that fits there, and the window falls back to the
  best free rectangle elsewhere only when the clicked cell cannot hold the
  minimum. At those sizes long window titles truncate before the close button,
  the command prompt drops its prefix and shrinks its Please button when narrow,
  the Command Line output, Playbacks and Masters scroll, the Fixture Sheet
  narrows its Name column so a parameter column stays visible, and the Patch
  footer and table fit the tile.
- The Fixture Sheet is one table and nothing else: Name, FID and Patch, then a
  column for every parameter the patched fixtures use (dimmer, pan/tilt, colour,
  gobo, beam and the rest), with each fixture's current value in its row.
  Columns follow the desk's preset-pool order, a mode without an attribute
  leaves its cell empty, and the old selection/At/Default controls, colour
  swatch and Type/Mode/Output columns are gone. Each cell reads in the
  attribute's own terms — pan and tilt in degrees with 0° at the middle,
  intensities in percent, a wheel by the name of its set — rather than as a
  normalised level. The header row and the Name, FID and Patch columns stay
  frozen while the table scrolls in both directions.
- The built-in Generic Moving Spot is now a 12-channel RGB profile — pan, tilt,
  dimmer, red, green, blue, gobo, zoom, focus and prism — and new patches
  default to it. The profile keeps the old 10-channel colour-wheel mode, so a
  show patched before the change still loads. An untouched copy of the old
  built-in in the user library is upgraded on the next start; an edited copy is
  kept.
- The desktop window opens on the bare canvas. The top bar, left control rail,
  command line and every window body are removed while the surrounding UI is
  rebuilt one piece at a time; the screen, its 12 × 8 grid drawn as dotted cell
  edges, the empty-state text, window tiles with title-bar drag, corner resize
  and close, and the headless placement model remain. Clicking empty canvas
  opens the **Add Window** picker at that point, with category tabs and a tile
  for every catalogue kind; choosing a tile does not place a window yet.
- Show state is read-only outside the engine crate: `Engine::show` is
  `pub(crate)` and `Engine::show()` is the accessor every front end uses.
- The workspace MSRV is 1.89, raised from 1.82 to match the locked dependency
  set. CI tests the declared version in the platform matrix.
- `zip` moved from 2.6 to 9.8 after `cargo deny` found RUSTSEC-2026-0545 and
  RUSTSEC-2026-0548 in the old reader; the archive limits are unchanged.

### Fixed

- **Colour and every other value now fade from the look the rig really
  shows.** A fade starts and ends on the fixture's home value for any
  attribute the cues do not store, so a cue without colour (home white on
  additive profiles) crossfades smoothly through the colour blend instead of
  jumping at the start or snapping when the run settles; the same holds for
  position, focus and intensity when a list starts from idle. New engine and
  playback tests cover a colour fade from an uncoloured cue and a fade to a
  cue without colour; the single-blend comparison test now starts from the
  filled home endpoint.
- **3D Viewer beam sides now stay straight from fixture to floor.** Shafts and
  floor pools share one fixed geometric cone and one fixed angular edge
  profile. Focus sets that softness once from the defocus at the beam's surface
  distance instead of changing it along the beam, so the edge fades on fixed
  straight rays from the fixture. Low-Focus beams no longer widen and
  then stall into a straight-sided column; they widen evenly to their matching
  floor pools. Shafts intersect the geometric cone analytically and integrate
  the shared profile with Gauss-Legendre depth samples. Beam hulls are
  conservative screen bounds built from the apex and one circumscribed end
  ring, with full extension to the far floor crossing of the upper cone edge
  for tilted beams, so wide and tilted beams no longer clip, truncate or show
  low-polygon facets. Headless tests cover fixed edge profiles along every ray,
  straight low-Focus shaft edges from fixture to floor, straight shaft support
  across Focus levels for vertical and tilted beams, the open-cone floor
  fallback, straight cone hull containment in every segment tier, the exact
  floor-pool hull boundary and a 16-beam focused shaft edge.
- The 3D Viewer inside a tile. Projection started at the screen's top-left
  corner instead of the window's, so a window that did not fill the workspace
  drew the stage outside its own body and turned about a centre away from the
  tile. Projection and the orbit centre now follow the pane's rectangle; pan
  scale already used its height, and a right drag that begins in the tile now
  keeps panning when the pointer leaves it.
- Saving over an existing show on Windows. `store::write_atomic` now replaces
  the target explicitly, because Windows refuses to rename onto an existing
  file; every save over an existing document failed there before.
- Windows paths in quoted command arguments. The lexer treated `\` as an
  escape, so `Save "C:\shows\look.olshow"` lost its separators; a backslash is
  now literal inside quotes and only the quote character is escaped. `Import`,
  `Save`, `Load`, `Patch Import` and the bundled demo scripts therefore accept
  Windows paths.
- CI's matrix check no longer needs BeautifulSoup, so
  `python3 tools/spec_status.py --check` runs on a bare runner. `cargo deny
  --all-features` now allows the licences the GUI stack brings in (BSL-1.0,
  OFL-1.1, Ubuntu-font-1.0) and ignores the unmaintained `ttf-parser` advisory
  that arrives through eframe's font stack.

## [0.1.0] - 2026-11-20

The first seventeen roadmap designs are built. A show is a versioned document
beside a disposable desk file; the desk plays cues, follows external timecode,
moves in black, runs effects against the tempo and can undo. Output has one
self-clocked worker per universe, a journal and autosave survive a power cut,
blackout and lock are reversible, and the console has a scriptable command line,
macros and a terminal shell.

Show format v12, desk format v1.
