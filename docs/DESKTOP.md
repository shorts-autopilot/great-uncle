# Desktop GUI

**Status** built in item 18; item 25 replaced its fixed panes with a blank,
user-defined window workspace, and its panes are now wired back into that
workspace. The terminal shell is still the default on a headless box;
`openlight-desktop` opens on the bare canvas and fills only the windows the
operator places.

## What the window is

A 1440×900 window that opens on an empty **Screen 1**: a dark screen, the
12 × 8 grid drawn as dotted cell edges, and the empty-state text. There is no
top bar, control rail or global command line. Clicking empty canvas opens the
**Add Window** picker at that point, with category tabs and a tile for every
window kind; choosing a tile places that window at the clicked cell and closes
the picker. A window starts at its default size. If the clicked cell cannot
hold that rectangle, the workspace tries smaller sizes down to the window's
minimum, largest area first, so a small free gap can still hold the window. When
the clicked cell cannot hold even the minimum, the window goes to the best free
rectangle elsewhere.

What remains is the workspace model and the window tile. A placed window draws
its frame, title bar, `×` close button and lower-right resize grip; it can be
dragged by its title bar and resized on the grid, never overlapping. Each
window also carries a thin outline on the grid cells it claims and a faint
body fill, so its footprint is visible on the dark canvas. Layout is session
state: it starts blank on every launch and is not saved into the show or desk.
The 28 window kinds, their default and minimum sizes, their tab
groups and the placement rules are all still in `workspace.rs`, headless and
tested, so the add flow has a model to call rather than one to invent. Most
windows shrink to 2 × 2 cells, the Command Line, Running Playbacks and Status
to 2 × 1, and the Fixture Sheet, Sequence Sheet and Encoder Bar to 4 × 2. A long title truncates before the close button, the command prompt drops
its prefix and shrinks its Please button in a narrow tile, the Fixture Sheet
narrows its Name column to keep a parameter column visible, and the Patch footer
and list panes scroll or resize so their controls stay reachable.

Each placed window draws its pane from `App::snapshot()`: the fixture sheet from
`listings.sheet_table`, the patch table from `listings.sheet` and
`listings.types`, the sequence sheet from `listings.playback` filtered by
`listings.active_sequence`, the pool windows from `listings.pools` and
`listings.preset_pools`, the timecode viewer from
`listings.timecode`, the 3D Viewer from `listings.rig`, the Encoder Bar from
`listings.sheet_table` and the selection, Status from `listings.status`, the
DMX sheet from `frame`, and the master, playback and running views from `desk`
and `playing`.
Board keys append to the command line the way the desk's keys do: `Fixture 1`,
then `At 50`, then Please (or Enter) runs `Fixture 1 At 50`; Escape clears the
line. Faders and the Encoder Bar are the exceptions — a fader drag sends one
`Executor n At pc` per step, and an encoder step sends one `At <attribute>
<percent>` because those levels have to track the gesture. The Command Line and
Command Line History panes share the prompt. The snapshot is rebuilt when the revision
changes and at least every 250 ms, and drawing never holds the engine lock.
While a 3D Viewer is open on a rig larger than 64 fixtures, the window also
takes a rig-only snapshot every 50 ms, so a moving beam stays smooth without
rebuilding the sheets and pools at that rate. The floors stretch with the
patch — one more block of 250 ms and 50 ms for each 512 fixtures — because the
rig read itself grows with the fixture count; a 4 096-fixture rig refreshes its
beams every 400 ms and takes a full snapshot every 2 s.

The 3D Viewer is a normal tile: title bar, close button, title-bar drag and
corner resize behave like every other window, and its camera and rendered
texture belong to that window alone. A pure-Rust software renderer draws floor,
thin quiet one-metre grid, origin marker, fixture bodies, additive volumetric
beams, exact cone floor pools and gobo projections into one linear RGB image
with a depth buffer, tone-maps it to sRGB and uploads one clipped egui texture
per open viewer; crisp labels and markers are drawn on top by egui. Shafts
intersect the fixed geometric cone analytically and integrate the same fixed
angular edge profile as the floor pools with Gauss-Legendre depth samples.
Focus sets that profile once from the surface defocus, so the edge profile
stays fixed along every straight ray from the fixture at every Focus level and
beam sides meet their pools exactly. Their conservative smooth hulls keep wide and tilted
beams free of polygon clipping. White
emits white, coloured beams keep their hue, overlapping beams brighten, and
fixture bodies hide light behind them. Focus and gobo channels from the profile
drive focus blur and projected patterns: the focused distance changes with
surface distance and Zoom, and the gobo has its own focal plane separate from
the beam edge. Generated spot profiles have Breakup, Dots, Star, Ring and Slit
gobos, and every additive colour channel defaults to 100 % on built-in
profiles. The stage is projected into the window's own body,
so a small tile shows the same picture as a large one, scaled and centred on
the tile. The wheel dollies along the line of sight, a left drag turns the
camera in place and a right drag pans it so the content follows the pointer.
Positions and profile optics are show data (`Fixture 1 Position 2 0 -3`);
cameras and textures are session UI state and are never saved, journaled or
sent as a command. Each beam is restricted to its projected row spans, off-screen
and dark fixtures are skipped, and solid floor, grid and bodies plus normal-rig
gobo pools render at full display resolution (capped only at 3 000 000 pixels).
Only very large rigs scale the floor surface-light and soft volumetric buffers
down deterministically (body-surface light is skipped above 256 beams while
solid bodies keep their shading), without silently dropping beams at the normal
64-beam limit; gobo blur levels and the solid scene are cached, and the texture
only re-renders when the tile, camera or rig changes.

The Fixture Sheet is read-only and reads each parameter in the attribute's own
terms: pan and tilt in degrees with 0° in the middle, intensities in percent,
and a wheel as the name of the set it is in. Its header row and its Name, FID
and Patch columns are painted over the scrolling body, so both stay in view
while the rig is panned in either direction.

The Sequence Sheet is one table of the active (main) sequence, built like the
Fixture Sheet: a row for every cue with No, Name, Trig, Fade, Delay and MIB
columns, a frozen header row and frozen No column, and the currently running
cue's row filled blue. A thin line above the table names the active sequence
and marks it main; if the same sequence runs on two targets, the run that
started last supplies the highlighted row. Right-clicking a Name, Trig, Fade,
Delay or MIB cell opens the shared input dialog with the stored value; Please
or Enter runs one explicit `Cue <n> … Sequence <n>` command, and Escape or the
close button closes the dialog without a change.

The same dialog is shared by every right-click editable value field in the
app. Its layout follows the desk input interface: an `[Absolute] Edit '…' […]`
header, the value preview, the numeric keypad with the green Please, red Clear
and = keys, and one list beside it — the attribute's Channel Sets when the
value is a discrete attribute, otherwise the Presets of the pool that applies.
No edit keys, Specials toggles or desk action keys sit between the keypad and
that list. Right-clicking an active Encoder Bar box opens it for that
attribute: the entry is a percentage sent as `At <attribute> <percent>`, and
the list holds the presets of the tab's feature pool (a chosen preset runs
`At Preset <pool> <n>` on the selection) or the attribute's named sets.
Right-clicking a Playbacks executor fader or the grand master opens it for
`Executor <n> At <pc>` or `Master Grand At <pc>`; right-clicking
a Patch address opens it prefilled with `universe.address` and re-patches the
fixture. Cue fields, faders and addresses have no preset pool, so the list
shows "No presets apply to this value." A rejected value keeps the dialog open
with its error.

Every preset window shows one type, and the Add Window picker has a **Presets**
tab for them: **Dimmer**, **Position**, **Gobo**, **Color**, **Beam**, **Focus**,
**Control**, **Shapers**, **Presets** and **Dynamic**. Each feature window shows
only its own feature pool; **Dynamic** shows the pool of the tab selected in
the Encoder Bar (the selected tab is desk state shared by every Encoder Bar
window, and the Dynamic title bar names the pool it follows). The **Presets**
window is one multi-type pool: one preset number holds several value types in
one tile, labelled with its stored name (or `Preset <n>`); a tile with
mixed feature names shows them joined with ` / `, and its Store dialog starts
with an empty name so storing keeps each feature's own name. Every single-pool
window is a bare grid of tiles with no separate title bar, band header or
programmer text line: its tiles fill the window's whole grid footprint (a
window 3 cells wide and 5 tall shows 3 columns of 5 rows), aligned exactly to
the workspace background grid cells with a thin 2-point seam. The title, drag
strip and close `×` are a compact overlay on the top row, and the resize grip
sits in the bottom-right corner. The grid is endless: the window shows the
cells that fit its current size. With two or more rows the tiles reflow into
the fitted columns — 1-3 on the top row, 4-6 on the next, and so on — and
scroll down through every slot; a window one cell tall (minimum 2 × 1) is one
endless row that scrolls horizontally only. Scroll bars are hidden; the wheel
scrolls the grid, and a window re-fits the cells and returns to its first slot
when it is first added or resized. The **Pools** window stacks bands: the
multi-type **Presets** pool first (caption `Preset Pool`), then Sequences,
Groups, Worlds, Filters and Effects. Groups, Worlds, Filters and Effects show
their own pool as one bare grid. A band has a coloured header block (teal for a preset pool,
blue-grey for a data pool) with `Data Pool` above the pool name, and the same
background-grid tiles to the right; bands reflow their columns to fit the
window and scroll down with hidden scroll bars. No pool window shows a
programmer message line. A slot that holds an object is a lighter tile with
the object's name; a slot without an object is dark and blank apart from its
slot number. Clicking an object tile recalls it: a typed preset runs
`At Preset <Feature> <n>` on the selection, a multi-type preset runs
`At Preset <n>` to apply every feature pool stored at that number, a group
`Group <n>`, a world or filter toggles `World <n>`/`World All` or
`Filter <n>`/`Filter All`, an effect toggles `Effect <n> On`/`Off`, and a
sequence runs `Sequence <n> Select`. An active object has an accent border.
Right-clicking an occupied tile asks before running the matching `Delete`
command (`Delete Preset <n>` for a multi-type preset tile); sequences have no
delete command.

There is no Store button. The command line is the switch: type `Store` in the
command line prompt of the Command Line or Command Line History window. When
the line has `Store` in it (the whole word, in any letter case), the next tile
click, dark or occupied, opens a dialog that names its command (`Store Preset
Color 1` or `Store Preset 1`) and asks for the object's name, prefilled with
the stored name when the slot already holds an object (a multi-type tile keeps
the prefill only when all its feature entries share one name). `Please` or Enter
runs the pool's `Store` command through the model — `Store Preset <Feature>
<n>` for a typed preset, `Store Preset <n>` for a multi-type Presets tile
(stores every value in the programmer across its feature pools), `Store Group
<n>`, `Store World <n>`, `Store Effect <n>` (engine defaults; the dialog says
an occupied tile is replaced with them) or `Store Filter <n> … <features>`,
where the dialog offers the feature pools the fixture types declare as chips.
On a sequence tile the field is `Cue 1 name` and the store runs `Store Cue 1
"<name>" Sequence <n>`: a new sequence appears with one cue, and an occupied
sequence tile merges the programmer into its cue 1. The new or renamed tile
then shows its name (or its default label). A rejected command keeps the
dialog open with its error and keeps Store in the command line; a successful
store clears the command line, and Escape or Cancel closes the dialog and
clears Store from the command line. Closing a pool window closes its dialog.
A typed preset store captures only that feature pool's values and ignores
every other attribute in the programmer; a multi-type `Store Preset <n>`
captures every feature pool that has programmer values. Bare `Go`, `Go-`
and `Go Cue <n>` play the active sequence;
an explicit sequence or executor still wins. `Go` on the last cue of a sequence wraps back to its first cue.
Bare `Clear` drops the selection first and keeps the programmer values; a
second `Clear` with nothing selected clears the whole programmer, so playback
drives the rig again (`Clear Values` does the same when nothing is selected).

The Encoder Bar is another normal tile: a landscape rectangle by default (8 × 3
cells) that can be resized down to 4 × 2, dragged and closed like any window.
Every frame it recomputes its layout from the pane rectangle, so the eight
feature tabs (Dimmer, Position, Gobo, Color, Beam, Focus, Control, Shapers) and
the four display boxes fill the tile at any size. The selected tab is desk state
shared by every Encoder Bar window and the Dynamic preset pool, and defaults to
Dimmer. It lists the matching feature pool's parameters
for the current selection, with columns in Fixture Sheet desk order and
fixtures in selection order, showing a parameter only when every selected
fixture has it; unused boxes are greyed out.
A moving wash therefore shows Dimmer alone on Dimmer, Pan and Tilt on Position,
Red through White on Color, Zoom and Focus on Focus, and Strobe on Beam. The
Focus and Beam pools are fixed by standard attribute name: Zoom and Focus go to
Focus, while shutter, strobe, iris, prism, frost and beam controls stay on Beam
whatever a profile's own feature label says. Control and Shapers stay greyed
until a profile declares those pools. Each active box
shows the parameter name, a virtual wheel and the value in the attribute's own
terms (`0°`, `50%`, `Gobo 1`, or `Mixed` when the selection differs). Scrolling
over the box or dragging the wheel sends the existing `At <attribute>
<percent>` command: 1% per step for a continuous attribute, one named set per
step for a discrete wheel, clamped at the ends. The wheel follows the base
value a command edits, so an effect, grand master or blackout does not change
the value it steps. With no selection, or no parameter of that feature on the
selection, all four boxes stay greyed and show a short hint. Right-clicking an
active box opens the shared input dialog for that attribute, with the pool's
presets and the attribute's channel sets on the right.

The Patch window follows the desk's own flow. Its table shows FID, name, type,
mode and address with the four invert boxes; right-click an address to edit it
in the shared input dialog (the entry must look like `1.001`), and click a box
to run the matching `Fixture n Invert ...` line. **Insert New
Fixture** opens the library over the whole screen: manufacturer, fixture, mode
and DMX-layout columns, and **Import Fixture Type**, which opens the system file
picker. Chosen `.gdtf`/`.olft` files are copied into the user library at
`~/.openlight/fixture-types` (or `$OPENLIGHT_LIBRARY`) and imported from there,
and the desktop loads that folder at every start, so they stay available across
shows and restarts. **Select** opens the insert
form with type, mode, footprint, name, quantity, FID, IDType, CID and patch plus
the desk keypad; **Please** patches the fixtures, so they appear in the table.
On a fresh installation the desktop writes a small built-in set of generic
profiles into the library — Dimmer, RGB PAR, RGBW PAR, moving wash and moving
spot — so there is always something to patch. Built-in additive colour channels
home to white, so unprogrammed RGB, RGBW, wash and spot fixtures are visible
instead of black; an operator can still program black. The moving spot is a
12-channel RGB unit by default with Focus optics and five real named gobos
(Breakup, Dots, Star, Ring, Slit) and keeps the old 10-channel colour-wheel
mode, so shows patched before the change still load. Profiles are `.olft` v2
with optional Focus optics and gobo IDs; v1 files load with defaults and save as
v2. An untouched copy of an old built-in is upgraded on the next start, while
an edited or imported profile under the same name wins. A show that already
embeds the old type keeps working; new fixtures patched from the upgraded
library use RGB. Shows are format v18; show v18 and `.olft` v2 are one-way, so
make backups before downgrading.

```bash
cargo run -p openlight-desktop --features gui
cargo run -p openlight-desktop -- --headless-smoke   # no display needed
```

The window is behind the non-default `gui` feature. `cargo test --workspace`
and the MSRV job build and test the model without eframe, a display or a GL
driver; release packaging enables the feature.

The picker's six tabs (Common, Pools, Presets, Playback, Tools, All) and tiles
are in the window, but a tile shows only the window name; choosing one places
that window at the clicked cell. The Presets tab holds one window for each
feature pool (Dimmer, Position, Gobo, Color, Beam, Focus, Control, Shapers)
plus Presets and Dynamic. Every one of the 28 kinds renders its pane: 3D
Viewer, Beam, Color, Command Line, Command Line History, Control, Dimmer, DMX
Sheet, Dynamic, Effects, Encoder Bar, Filters, Fixture Sheet, Focus, Gobo,
Groups, Masters, Patch, Playbacks, Pools, Position, Presets, Running Playbacks,
Sequence Sheet, Shapers, Status, Timecode Viewer and Worlds.
The full
catalogue — present and deferred — is recorded in
[`design/25-window-workspace.md`](design/25-window-workspace.md) with the
subsystem each deferred window waits for.

## Crate split

```
crates/app/        load, recover, import, bind transports, start the runtime
                   App::execute(line) and App::snapshot()
crates/console/    the argument parser, scripts, REPL and terminal shell
crates/desktop/    the eframe window and the headless widget model
```

`openlight-app` owns the startup sequence that used to live in
`crates/console/src/main.rs`: show and desk loading, journal replay, autosave,
GDTF/MVR imports, transport binding and the runtime. The console keeps its
argument parser — that is its own product surface — and both front ends call
the same `App`.

The desktop crate depends only on `openlight-app` at the project level. A test
(`crates/desktop/tests/no_drift.rs`) reads its manifest and sources and fails if
`openlight-engine`, `openlight-dmx`, `openlight-remote` or the engine's render,
playback and timecode modules appear. That is a compiler-enforced boundary, not
a convention.

## Snapshot, not shared mutation

```rust
pub struct Snapshot {
    pub revision: u64,
    pub show_name: String,
    pub listings: Listings,   // sheet table and rows, playback, pools and preset pools, timecode, status
    pub frame: OutputFrame,
    pub desk: DeskView,
    pub playing: Vec<PlaybackView>,
}
```

The UI thread takes the engine mutex, builds a `Snapshot` (all owned data) and
releases it. Drawing never holds the lock, so a slow repaint cannot stall a
fade and the output thread cannot be blocked by the window. The change poll
reads an atomic shadow of `Engine::revision`, so an idle window does not even
take the engine lock until the 250 ms snapshot is due.

`Listings` is built by the engine, from the same values the `Sheet`, `Status`,
`Sequence`, `Group` and `Timecode` commands print. The desktop parses and
formats no show data of its own. `Engine::show` is now `pub(crate)` with a
`show()` accessor; a front end cannot mutate the show except through
`execute`.

Input goes the other way: a click or key produces a command **string**. A fader
drag produces `Executor 1 At 63`, not a field write. The model in
`crates/desktop/src/model.rs` is headless and tested:

- a 0..1 fader position maps to a whole 0..100 % command;
- a keyboard step is 5 % and clamps at both ends;
- clicking a pool tile produces its recall command (a preset tile runs
  `At Preset Color 1`, a sequence tile `Sequence 1 Select`), a tile click while
  the command line has `Store` produces the pool's `Store` command with the
  typed name, and confirming a right-clicked object tile produces its `Delete`
  command; a
  right-clicked cue field produces one `Cue 1 Fade 2.5 Sequence 1` command;
- the shared input dialog checks percentages, seconds and patch addresses,
  turns an encoder entry into `At <attribute> <percent>` or `At Preset <pool>
  <n>` and a fader entry into `Executor n At <pc>` / `Master Grand At <pc>`,
  and keeps a rejected value open;
- adding, removing or resizing a window executes nothing;
- adding a window chooses the clicked cell when it fits and otherwise the first
  free grid slot, and never overlaps another window;
- command history records one entry per successful or failed command, bounded
  at 100;
- every widget action is echoed, including a command that fails;
- the window refreshes the snapshot when the revision changes, after an action,
  or every 250 ms for status counters;
- fader drags are throttled to 30 Hz with the latest value winning.

## Toolkit spike

The same playback program — eight cue rows with a Go button and one vertical
fader — was built against each candidate with release settings
(`lto = "thin"`, `strip = true`) on the development host (Linux x86_64,
Rust 1.100.0). Builds were cold, one at a time, and startup is the median of 30
runs of a `--headless` path that parses the arguments and exits before creating
a window.

| | eframe 0.32.3 | iced 0.14.0 | slint 1.19.0 |
|---|---|---|---|
| licence | MIT OR Apache-2.0 | MIT | GPL-3.0-only OR royalty-free 2.0 OR software 3.0 |
| declared MSRV | 1.85 | 1.88 | 1.95 |
| renderer | glow (OpenGL) | tiny-skia software, wgpu optional | femtovg (C++) or software |
| async runtime required | no | no (`thread-pool`) | no |
| release build (cold) | 64 s | 65 s | not built |
| stripped binary | 6.53 MB | 5.59 MB | not built |
| model startup, median | 1.51 ms | 2.58 ms | not measured |
| dependency-tree lines | 317 | 247 | n/a |

The real `openlight-desktop` binary — app, engine, dmx and the window, release
and stripped — is **11.39 MB**, inside the ~20 MB budget; the spike numbers
above are the same Playback pane in isolation, so they compare toolkits rather
than the product.

**Decision: eframe 0.32.3.** All three table columns are acceptance criteria,
not a score. eframe's immediate-mode `Grid`, `Slider`, `Ui::new_child` and
`Ui::interact` are a direct fit for clipped, movable table windows and a row of
faders, and its model start is a millisecond faster. Iced passes the licence, MSRV, pure-Rust and software-renderer tests and
is 0.94 MB smaller; that is inside the ~20 MB budget and did not outweigh the
extra retained-state code every pane would need. Glow is the GL fallback the
design allows; there is no software renderer in this build, so a machine with
no usable OpenGL cannot open the window. Slint is excluded before the spike:
its licence is not MIT/Apache, its MSRV (1.95) is above the workspace's tested
1.89, and its default renderer compiles C++.

**What was not measured.** The build host has no display, so the startup column
is model startup, not window creation. The window is built with both the X11 and
Wayland features and the no-display path is tested, but first-frame latency,
driver compatibility and visual layout on a real desktop were not observed
here. The next person with a desktop should check those and record the result.

## Deliberate limits

No fixture rotation or arrangement tools, MVR matrix/truss/mesh import, pixel
mapping, saved cameras, render-quality settings, drag-and-drop cue reordering,
wheel/gobo image editors, saved views/layouts, multiple screens, quickeys or
themes. The 3D Viewer is a stage of fixtures and beams, not a previz product:
it has no selection mode, tool rail, stage presets, Setup or shadow quality.
The window catalogue is limited to views the current snapshot can fill. One
binary covers Linux, macOS and Windows; there is no platform-specific shell. The terminal shell remains the scriptable, headless
front end and the GUI adds no command the console does not accept.
