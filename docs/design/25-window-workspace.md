# 25 · Window workspace

**Rank** 9 (follow-up) · **Order** 25 · **Size** L · **No format change** · **Depends on** 18 (desktop GUI), 24 (file menu)

**State** built, then deliberately stripped back to the canvas. The workspace
model, the 28-window catalogue and the command-only model are tested; the
surrounding UI is being rebuilt one piece at a time on the operator's direction.
Nothing in this document prescribes the next UI piece.

## Problem

The desktop window was a fixed five-pane viewer. F1–F5 swapped Sheet, Playback,
Pools, Timecode and Status; a permanent right rail held nine faders and a grand
master. That was sufficient to inspect the engine, but it is not the way a
grandMA3 operator works. A grandMA3 screen starts as a user-defined area: the
operator chooses windows from an Add Window picker, places them on a snap grid,
resizes them, and builds the working screen from data pools, sheets, playback
controls and status views.

The fixed pane layout also made every new data view a code change in the pane
enum. It could not express two sheets side by side, a pool strip below a
playback window, or a large fixture sheet beside a small command history. This
item replaced the pane switcher with a real workspace while preserving the
existing rule that every UI action is command text and every draw reads an
owned snapshot.

That workspace was built, and then the chrome that came with it was removed on
purpose: the window now opens on the blank canvas, and the rest of the UI is
rebuilt deliberately rather than carried forward all at once.

## Current state

The window opens on an empty **Screen 1**:

```text
┌─────────────────────────────────────────────────────────────────────┐
│                                                                     │
│                                                                     │
│                         SCREEN 1 IS EMPTY                           │
│                    Add windows to build a workspace                 │
│                                                                     │
│                                                                     │
└─────────────────────────────────────────────────────────────────────┘
```

The 12 × 8 grid is drawn as dotted cell edges: every line is where a window
can start or end.

- There is no top bar, left control rail or global command bar. Clicking empty
  canvas opens the **Add Window** picker at that point, with category tabs for
  the catalogue.
- The screen, its 12 × 8 dotted grid, and the empty-state text remain.
- A window that exists still draws as a tile: frame, title bar, `×` close
  button and lower-right resize grip. It can be dragged by its title bar and
  resized on the grid, and moves and resizes never overlap.
- The picker's tiles show an empty placeholder box inline with the window
  name; the name is the only text in a tile. Choosing one adds that window at
  the clicked cell through the model below rather than inventing placement.
- The window layout is session state, not show or desk data. Closing and
  reopening the window starts blank again. Saved views and layouts are a
  separate grandMA3 feature and are not claimed here.

## The model that remains

`crates/desktop/src/workspace.rs` owns layout only. It never imports the
engine:

```rust
pub const COLUMNS: u16 = 12;
pub const ROWS: u16 = 8;

pub struct WindowId(u64);

pub struct GridRect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

pub enum WindowKind {
    ThreeD, EncoderBar, FixtureSheet, SequenceSheet, Playbacks, Pools, Presets,
    Groups, Worlds, Filters, Effects, Timecode, CommandLine, CommandLineHistory,
    DmxSheet, Masters, RunningPlaybacks, Patch, Status,
    Dimmer, Position, Gobo, Color, Beam, Focus, Control, Shapers, Dynamic,
}

pub struct Window {
    pub id: WindowId,
    pub kind: WindowKind,
    pub rect: GridRect,
}

pub struct Workspace {
    windows: Vec<Window>,
    next_id: u64,
}
```

`WindowKind` supplies its title, description, default size and minimum size;
`WindowTab` keeps the static picker slices (Common, Pools, Presets, Playback,
Tools, All). The workspace supplies `add`, `add_at`, `remove`, `clear`, `move_to`,
`resize`, `window_at`, and the read-only window list.

- `add_at` tries the window's default size first, then smaller sizes down to
  its minimum, largest area first. With a clicked cell it uses the largest size
  that fits that cell; when the cell cannot hold even the minimum, it falls
  back to the largest free rectangle elsewhere. It returns `None` when the
  screen cannot hold the minimum anywhere; the caller reports that rather than
  silently dropping the window.
- `move_to` and `resize` refuse rectangles outside the screen grid, below the
  window's minimum, or overlapping another window. They return `bool`; the GUI
  keeps the last valid layout.
- `window_at` answers what is under a grid cell. It was used to keep a click
  inside a window from also opening the picker; a rebuilt add flow needs the
  same check.
- IDs are monotonic and never reused, so egui widget IDs and scroll positions
  remain stable while windows are rearranged.
- `Workspace::new()` is empty. There is no factory view and no default pane.

`Model` keeps `add_window_at`, `remove_window` and a bounded 100-entry command
history. Layout changes execute no command and do not mark the snapshot dirty.

## Window catalogue

Every body is drawn from the snapshot. The **Actions** column records what
each body offers, so the catalogue is not a claim about a deferred window.

| Window | Intended source | Intended actions |
|---|---|---|
| **3D Viewer** | `Listings.rig` | Read-only stage; wheel dolly, left-drag orbit, right-drag pan |
| **Encoder Bar** | `Listings.sheet_table`, `DeskView.selection` | Eight feature tabs over four encoder boxes; scroll or drag an active wheel to send `At <attribute> <percent>`; right-click an active box to type a value in the shared input dialog with the pool's presets and channel sets |
| **Fixture Sheet** | `Listings.sheet_table` | Read-only: every fixture and every parameter in use |
| **Sequence Sheet** | `Listings.playback` of `Listings.active_sequence` | Read-only cue table; right-click Name, Trig, Fade, Delay or MIB to edit in the shared input dialog |
| **Playbacks** | `DeskView.executors` | Nine faders, flash, grand master; right-click a fader or the grand master to type a value in the shared input dialog |
| **Pools** | `Listings.pools` | One tile band per pool — the multi-type Presets pool first, then Sequences, Groups, Worlds, Filters and Effects: click a tile to recall it, right-click an object tile to delete it; with `Store` in the command line, click a tile to save there |
| **Presets** | pool rows where kind is `Preset`, combined by number | One multi-type pool grid: each tile holds every feature pool stored at its number; click a tile to apply them all (`At Preset <n>`); with `Store` in the command line, click a tile to store every programmer pool at that number (`Store Preset <n>`) |
| **Dimmer, Position, Gobo, Color, Beam, Focus, Control, Shapers** | pool rows where kind is `Preset` and the detail is that feature | One bare grid for that feature pool only, reflowing to the background-grid cells that fit the window; click a tile to apply `At Preset <Feature> <n>`; with `Store` in the command line, click a tile to store that feature pool's values |
| **Dynamic** | pool rows of the selected Encoder Bar tab | The same one-type grid, following the Encoder Bar tab; the title bar names the pool it shows |
| **Groups** | pool rows where kind is `Group` | Click a tile to select the group (`Group <n>`); with `Store` in the command line, click a tile to store the selection as a group |
| **Worlds** | pool rows where kind is `World` | Click a tile to switch the world on or off; with `Store` in the command line, click a tile to store the selection as a world |
| **Filters** | pool rows where kind is `Filter` | Click a tile to switch the filter on or off; with `Store` in the command line, click a tile to store a filter with the chosen features |
| **Effects** | pool rows where kind is `Effect` | Click a tile to start or stop the effect; with `Store` in the command line, click a tile to store an effect with the engine defaults |
| **Timecode Viewer** | `Listings.timecode` | Start, pause, stop, locate, add |
| **Command Line** | `Model.input`, `Model.message` | Prompt; Enter submits through `Model::submit` |
| **Command Line History** | `Model.history` | Click a line to recall it into the input |
| **DMX Sheet** | `Snapshot.frame` | Read-only slot values |
| **Masters** | `DeskView` | Page previous/next, read grand/rate/tempo |
| **Running Playbacks** | `Snapshot.playing` | Read-only progress |
| **Patch** | `Listings.sheet`, `Listings.types` | Edit the address in the shared input dialog (right-click) and four inverts; insert fixtures through the library and its form |
| **Status** | `Listings.status` | Read-only status lines |

### The official catalogue and this build's scope

The complete Add Window list was read from the [grandMA3 2.5 manual](https://help.malighting.com/grandMA3/2.5/HTML/wvm_add_window.html).
The dark chrome and left icon rail were checked against the official
[onPC quick-start screenshot](https://help2.malighting.com/grandMA3/2.4/Storage/grandma3-user-manual-publication/img/grandma3_quick_start_guide/qsg_03_interface_v2-4.png);
no artwork, icons or manual text are copied into the build. The table records
every category and every window, so a deferred name is not mistaken for an
unexamined one. Names in the **Present** column have a `WindowKind`; the rest
are deliberately deferred until their data or surface exists.

| Category | Present in this build | Deferred, with what is missing |
|---|---|---|
| **Common** | 3D Viewer, Encoder Bar, Fixture Sheet, Sequence Sheet, Playbacks, Command Line, Command Line History, DMX Sheet | Content Sheet, Phaser Editor, Recipe Editor, Layout Viewer, Selection Grid, Special Dialog, MAtricks Editor, Xkeys — need cue content, phaser/recipe, layouts, a selection grid, a special dialog, MAtricks state or Xkeys |
| **Data Pools** | Groups, Worlds, Filters and Effects as pool windows of tile bands; Sequences through Sequence Sheet and the Pools window's Sequences band; Timecodes through Timecode Viewer | Bitmaps, Executor Configurations, Generators, Layouts, Macros, MAtricks, Pages, Plugins, Quickeys, Shapes, Timers — each needs its chapter's data model |
| **Presets** | Dimmer, Position, Gobo, Color, Beam, Focus, Control and Shapers as one-type pool windows, Presets as one multi-type pool, and Dynamic following the Encoder Bar tab | Phaser, All 2, All Presets, All 4, All 5, Video — this engine has one preset pool grouped by feature, not the media pools |
| **Pools** | The five live pool kinds: preset, group, world, filter and effect | Show data: Appearances, Data Pools, Gels, Scribbles, Tags, Timecode Slots, Universes, Users. Media: Gobos, Images, Meshes, Sounds, Symbols, Videos. User profile: Cameras, Encoder Bars, Render Qualities, Views — all need resource/media stores or a user profile |
| **Tools** | 3D Viewer, Encoder Bar, Fixture Sheet, Sequence Sheet, DMX Sheet, Timecode Viewer, Command Line and Command Line History. The desk also exposes its Patch and Status listings as windows; the manual reaches those through other surfaces. | Content Sheet, At Filter, Recipe Editor, Selection Grid, sMArt, Special Dialog, Agenda Viewer, Clock Viewer, Layout Viewer, MAtricks Editor, Phaser Editor, RDM Devices Viewer, Sound Viewer — need content, programmer tools, scheduling, system clocks, layout/media or RDM state |
| **More** | Playbacks (the desk's fader surface), Masters, Running Playbacks and Command Line History | Bars: Align Bar, command wing Bar, Selection Bar, Step Bar. Playback: Custom Master Section, Xkeys. Info and system: Help, Info, Message Center, Oops, System Info, System Monitor, Trackpad — need bar surfaces, a custom-master editor, help/system data or the message/overlay model |
| **All** | The 28 supported windows, sorted alphabetically like the manual | The union of every deferred name above |

The picker has six tabs (Common, Pools, Presets, Playback, Tools, All); the
Presets tab holds the eight feature windows plus Presets and Dynamic. Command
Line History also appears on **Tools**, and Playbacks/Masters appear on
**Playback**, for quicker access. Two further adaptations are explicit: the
desk's generic **Pools** window lists its own live pools (the preset feature
pools, sequences, groups, worlds, filters and effects) as tile bands instead
of the manual's resource/store pools, and **Patch** and **Status** are exposed
as windows even though the manual does not list them under Add Window. They are
useful views over the same snapshot, not claims of feature parity.

The catalogue is additive: when a deferred subsystem gets a snapshot listing,
it gets a `WindowKind` and a picker entry without changing the workspace model.

## Design

### Drawing and interaction

`gui.rs` draws the workspace inside one `CentralPanel`:

1. Fill the panel with the dark screen colour and paint the 12 × 8 dotted cell
   edges.
2. If `workspace.windows()` is empty, paint the blank-screen message.
3. For each window, compute its pixel rectangle from its grid rectangle and
   draw a dark tile with a title bar, close button, clipped body and a
   lower-right resize grip. The body is the pane for that `WindowKind`, filled
   from the current `Snapshot`.
4. A title-bar drag records the pointer origin and the window's original grid
   rectangle. Each frame maps the pointer delta to grid cells and asks
   `move_to`; a rejected cell leaves the window where it was.
5. A resize grip does the same for `resize`, clamped to the window's minimum.
6. Close removes the window and clears any drag or resize state for it.
7. A click on empty canvas opens the Add Window picker at the pointer; a click
   inside a window does not. The hit test runs before the frame draws, so the
   window a close button removes still owns the click that removed it and the
   picker cannot open in the cell it just vacated. Choosing a tile places that
   window at the clicked cell and closes the picker; Escape or the picker's `×`
   closes it without adding anything.

There is no global command bar in `gui.rs`; the picker is the only add flow,
and the Command Line History pane carries its own prompt.

### Window bodies

`Desktop` keeps one `Snapshot` and rebuilds it when `App::revision()` moves and
at least every 250 ms, so the panes are live without holding the engine lock
while drawing. `window_body` maps each `WindowKind` to one drawing function:

| Pane | Source |
| --- | --- |
| Fixture Sheet | `listings.sheet_table`: one row per fixture and one column per attribute the show uses |
| Patch | `listings.sheet` and `listings.types`, with the shared address input dialog and the four inverts |
| Sequence Sheet | `listings.playback` filtered by `listings.active_sequence`: one row per cue with No, Name, Trig, Fade, Delay and MIB, active cue blue, editable cells open the shared input dialog |
| Playbacks | `desk.executors` as nine faders plus the grand master |
| Pools | `listings.pools` as tile bands: the multi-type Presets pool first, then Sequences, Groups, Worlds, Filters and Effects; object tiles lighter with their name, empty slots dark; click recalls, right-click confirms a delete, a tile click with `Store` in the command line opens the Store dialog |
| Presets, Dimmer … Shapers, Dynamic, Groups, Worlds, Filters, Effects | `listings.pools` as one bare dynamic background-grid tile grid filling the whole window footprint (Presets combines every feature pool stored at a number; Dynamic follows the Encoder Bar tab); tiles align to the base grid cells, the title/drag strip and close button overlay the top row, the window reflows on resize, scrolls endlessly without scroll bars (across only at one cell tall); same click and Store rules |
| Timecode Viewer | `listings.timecode`, with `Start`/`Pause`/`Stop`/`Locate`/`Add` |
| Command Line | the shared prompt, `model.message` and the last echo |
| Command Line History | `model.history` with the same prompt |
| DMX Sheet | `frame`, every rendered slot by address |
| Masters | `desk` page, grand, rate, tempo, selection, blind and blackout |
| Running Playbacks | `playing`, with target, cue, progress and state |
| Status | `listings.status`, the same lines the `Status` command prints |
| 3D Viewer | `listings.rig`: floor, grid, fixture bodies, beams and floor pools, with a camera per window |
| Encoder Bar | `listings.sheet_table` and `desk.selection`: eight feature tabs over four encoder boxes with virtual wheels, with drag and scroll state per window and the selected tab shared desk state with the Dynamic preset pool; right-clicking an active box opens the shared input dialog |

The Fixture Sheet reads each cell in the attribute's own terms — degrees for
position, percent for intensity, the set name for a wheel — and keeps its
header row and identifier columns frozen over the scrolling body. The
Sequence Sheet uses the same table: a thin caption naming the active (main)
sequence, its cues in No/Name/Trig/Fade/Delay/MIB columns, frozen header and
No column, and a blue fill on the running cue's row (the newest run when the
sequence runs on more than one target).

### The shared input dialog

Every right-click editable value opens one dialog instead of growing its own
editor:
`crates/desktop/src/input.rs` holds the headless value kinds (text, patch
address, seconds, percent, trigger, on/off), parsing, current-value text,
preset filtering, key edits and command builders, and `gui/input.rs` draws the
popup after the workspace. A right-click on a Sequence Sheet cell, an active
Encoder Bar box, a Playbacks fader or the grand master, or a Patch address
starts the dialog with the stored value; `Please` or Enter runs one command
through `Model::run`, so the edit reaches the engine exactly like a typed line,
and a rejected value keeps the dialog open with the error. Escape or the close
button closes it unchanged.

The layout follows the desk input interface: an `[Absolute] Edit '<field>'
[<range>]` title, a value preview (editable unless the value is On/Off or a
`Go` trigger), the numeric keypad with Please / Clear / =, and one list beside
it: the value's Channel Sets when it is a discrete attribute, otherwise the
Presets of the pool that applies. The middle blocks (edit keys, Specials
toggles and desk action keys) were removed globally, so the keypad is followed
by that one list and nothing else. For an encoder attribute the list holds
presets from the tab's feature pool (choosing one runs `At Preset <pool> <n>`
on the selection) or the attribute's named channel sets, while a percentage
entry runs `At <attribute> <percent>`. Cue fields, faders and addresses have
no preset pool, so the list shows the explicit empty state. A fader or grand master entry runs `Executor n At <pc>`
or `Master Grand At <pc>`; a patch address re-patches the fixture with `Patch
Fixture n At <universe.address> ...`.

### Data pools as tile grids

Every pool window is a grid of square tiles over `Listings.pools`. The Add
Window picker's **Presets** tab holds one window for each preset type —
**Dimmer**, **Position**, **Gobo**, **Color**, **Beam**, **Focus**,
**Control**, **Shapers** — plus **Presets** and **Dynamic**. A typed preset
window shows only its own preset pool as one bare grid; **Dynamic** shows the
pool of the tab selected in the Encoder Bar (`Desktop.encoder_tab`, shared by
every Encoder Bar window, default Dimmer) and its title bar names that pool.
The **Presets** window is one multi-type pool: a tile at number N combines
every feature pool stored at N into one row (`tile_row` / `combined_preset_row`
joins the distinct stored names with ` / ` and lists the features in its
detail). The **Groups**, **Worlds**, **Filters** and **Effects** windows show
their own pool as one bare grid; the **Pools** window stacks bands: the
multi-type Presets pool first (`Preset Pool`), then Sequences, Groups, Worlds,
Filters and Effects.

- Every single-pool window (typed presets, Dynamic, Presets, Groups, Worlds,
  Filters and Effects) is a bare grid with no separate title bar, band header
  or programmer message line. It fills the window's whole grid footprint,
  aligned to the base grid: `draw_window` calls `draw_pool_grid_frame` with the
  footprint, which draws the grid over the footprint cells and overlays the
  title, drag strip and close button on the top row with the resize grip at
  bottom-right. Its tiles sit on the background grid in
  `crates/desktop/src/pools.rs`: `pool_cell` is one cell of the 12 × 8
  workspace background grid and `grid_tile` places each tile one cell apart
  with a 2-point seam (`POOL_GRID_GAP`). `PoolGrid::fit` and `fitted_cells`
  compute the whole cells that fit the window's width and height: `columns`
  across and `rows` down, with a grid area of exactly those cells (a 3 × 5
  footprint shows 3 columns of 5 rows). The grid is endless (`POOL_SLOTS`
  slots, every `u16` number) in both directions. With two or more rows, tiles
  reflow into the fitted columns and scroll down only — slot numbers run
  row-major (1-3 on the top row, 4-6 on the next, and so on) and continue over
  every later row. A window one cell tall (minimum 2 × 1) is a single endless
  row that scrolls horizontally only, so its order never breaks. Both scroll
  bars are always hidden (`ScrollBarVisibility::AlwaysHidden`); the wheel
  scrolls, using the only direction when the grid has one. When the window is
  first added or resized, the cells re-fit the grid; a changed `(columns,
  rows)` resets the scroll offset to the first slot (`pool-grid-fit`). Only
  tiles intersecting the scroll viewport are painted and hit-tested.
- The Pools window's bands reflow their columns from the fitted width
  (`fitted_cells` on the width left of the header) and scroll down with hidden
  vertical scroll bars. A band has a header block on the left (teal for a
  preset pool, blue-grey for a data pool) with a caption (`Data Pool`, or
  `Preset Pool` for the multi-type Presets band) over the pool name, and the
  same background-grid tiles to the right (`POOL_HEADER_WIDTH` plus
  `POOL_HEADER_GAP` before the grid). `band_rows` gives every band its stored
  rows plus one full empty row beyond the last stored object, and at least two
  rows for an empty pool, so there is always a dark tile to store into.
- A slot that holds an object is a lighter tile with the object's name, or its
  default label (`Color 3`, `Preset 4`, `Group 2`) when it has no name. A slot
  without an object is dark and blank apart from its small slot number.
- Clicking an object tile runs the pool's recall command through `Model::run`:
  a typed preset applies `At Preset <Feature> <n>` to the selection, a
  multi-type preset applies `At Preset <n>` (every feature pool stored at that
  number), a group runs `Group <n>`, a world or filter switches on or off
  (`World <n>` / `World All`, `Filter <n>` / `Filter All`), an effect starts or
  stops (`Effect <n> On` / `Effect <n> Off`) and a sequence runs
  `Sequence <n> Select`. An active world, filter, effect or sequence tile has
  the accent border. Hovering says what the object is and what a click does.
- Right-clicking an occupied tile of a preset, group, world, filter or effect
  pool opens a confirmation dialog (`Delete Preset Color 3` for a typed preset,
  `Delete Preset 1` for a multi-type preset); `Delete` runs the existing
  `Delete` command, and nothing is deleted before the confirmation. Sequences
  have no delete command and no right-click action.
- There is no Store toggle. The command line is the switch: type `Store` in
  the command line prompt of the Command Line or Command Line History window.
  `store_pending` in `crates/desktop/src/pools.rs` reports whether the command
  line carries the `Store` keyword (the whole word, in any letter case), and
  while it does the next left-click on a tile, dark or occupied, opens the
  **Store** dialog (no pool window shows a status or programmer text line). The
  dialog names its command (`Store Preset Color 1` or `Store Preset 1`) and
  says what will be captured: that feature pool's values from the programmer
  for the selection (typed presets; other pools in the programmer are
  ignored), every value in the programmer across its feature pools (multi-type
  Presets), the current selection (groups and worlds), the engine defaults
  (effects) or the chosen feature pools (filters). It has a Name field,
  prefilled with the stored name when the slot already holds an object; a
  filter also shows the feature pools the loaded fixture types declare as
  selectable chips, and needs at least one. For a sequence the field is
  `Cue 1 name`: the Store runs `Store Cue 1 "<name>" Sequence <n>`, which
  stores the programmer as cue 1 of a new sequence and names that cue (an
  occupied sequence tile merges the programmer into its cue 1, keeping the
  cue's name when the field is empty). The effect dialog says the store uses
  the engine defaults and, on an occupied tile, that the stored effect is
  replaced with them. `Please` or Enter in the name field runs the pool's
  `Store` command through `Model::run` and closes the dialog; a new or renamed
  tile then shows its name, and a new sequence tile appears with its cue count.
  A successful store clears the command line. A failed command keeps the
  dialog open with the error message and keeps Store in the command line.
  Escape or Cancel closes the dialog and clears Store from the command line.
- The pool dialog shares the input dialog's modal scaffold in `gui.rs`
  (`modal_backdrop`, `modal_pos`, `enter_in_dialog`): the dim click-blocking
  backdrop, the centred on-screen position and the rule that Enter applies
  only while the keyboard focus is inside the dialog. The open dialog lives in
  one `PoolUi` struct, so Escape and closing a pool window (`×`) clear it; the
  command line itself stays with the desk, so closing a pool window leaves
  `Store` there.
- Recall dispatch lives on `Pool::recall_command` next to the enum (not on
  strings or in `model.rs`), and the desk order of the preset pools is checked
  against the Encoder Bar tabs by a unit test.
- Pool windows show no programmer message line; command results read in the
  Command Line History and Command Line windows.

### The Patch window

The fixture list is the grandMA3 patch table: FID, name, fixture type, mode,
address, and the Pan/Tilt DMX and encoder invert boxes. The list holds fixtures
only; a universe is read from the patch address rather than listed as a row.
A right-click on the address opens the shared input dialog prefilled with the
current `universe.address`; Please re-patches that fixture at the new
`universe.address`. The four inverts are click-to-toggle and run
`Fixture n Invert Pan|Tilt Dmx|Encoder On|Off`.

**Insert New Fixture** covers the screen with the library browser: search,
Show/Library tabs, manufacturer, fixture, mode and DMX-layout columns, and a
`Select` button. A fresh installation is seeded with a small built-in Generic
set (Dimmer, RGB PAR, RGBW PAR, moving wash, moving spot); a missing file is
written, an existing one is kept unless it is the untouched pre-RGB moving
spot, which is upgraded in place. **Import
Fixture Type** opens the system file picker and copies the
chosen `.gdtf`/`.olft` files into `~/.openlight/fixture-types` before running
the same `Import Gdtf`/`Import Type` command the terminal accepts. The desktop
loads that folder at every start, so imported profiles stay in the library
across shows and restarts.

Selecting a mode opens the insert form: fixture type, mode, footprint, name,
quantity, FID, IDType, CID and patch, plus the desk keypad and Please. Layer and
Class are omitted because this engine has neither. Please patches one line per
fixture (`Patch Fixture n At 1.101 Type "..." Mode "..." Name "..."`), so the
new fixtures appear in the table through the same command path as the terminal.

Invert flags are show data. Show format v15 added the per-fixture `invert`
block, v16 adds the per-fixture `position`, and v17 renames the preset pool's
JSON key to `presets`; v16 and older documents migrate on load, and older
documents load with every
flag off and every fixture at the origin. The DMX flags flip the rendered Pan
and Tilt bytes; the encoder flags are stored for encoder surfaces and are not applied by the Encoder Bar yet.

### The command builder

A key never runs anything by itself. `Model::push_token` appends its text to
one line with a single space, and Please (a button beside the prompt) or Enter
calls `Model::submit`, which sends the line through `App::execute`. Escape
clears the line. The Command Line and Command Line History panes share the
input and the history, so a line built from any pane shows in both.

`Fixture 1`, `At`, `50`, Please therefore runs `Fixture 1 At 50`, exactly as if
it had been typed. Keys are appended, not merged: pressing `Sel` twice gives
`Fixture 1 Fixture 1`, and the operator clears with Escape.

The faders are the one exception: a drag sends `Executor n At pc` at most every
33 ms while it moves, because a level has to track the gesture. Flash and the
page keys are ordinary keys and build the line.

No pane writes to the engine directly, so the window cannot become a second
engine.

### Theme

The canvas keeps the dark grandMA3-like palette: near-black screen, blue-grey
window tiles, a muted orange accent and red for close. Each window draws a
thin outline on its grid footprint and a faint fill behind its pane body, so
the space it claims is readable before its content is. The theme also styles
egui's own widgets, so a rebuilt control inherits the same colours instead of
starting from the default light theme.

### Add Window picker

The picker is a fixed-size egui window placed at the pointer: six category
tabs (`Common`, `Pools`, `Presets`, `Playback`, `Tools`, `All`) over a
four-column grid of equal tiles. The Presets tab lists Dimmer, Position, Gobo,
Color, Beam, Focus, Control, Shapers, Presets and Dynamic; the Pools tab keeps
Pools, Groups, Worlds, Filters, Effects and Timecode. Each tile shows an empty placeholder box inline with the window
name, which is the only text in the tile; hovering outlines it and the pointer
becomes a hand. Choosing a tile calls `Model::add_window_at` with the kind and
the cell that opened the picker, so that cell is the window's upper-left
corner. The workspace clamps the rectangle inside the screen edge, shrinks it
toward the window's minimum when the default does not fit, and falls back to
the largest free rectangle when the clicked cell cannot hold even the minimum,
so every catalogue tile opens its window while the screen has room for that
minimum. A successful placement closes
the picker; Escape or the window's `×` closes it without adding anything. The
tab selection resets to `Common` on the next open. `WindowTab` and
`WindowKind::ALL` remain the source for the tiles.

### History

`Model` keeps a bounded `history: Vec<CommandHistory>` in addition to the
existing `echo`:

```rust
pub struct CommandHistory {
    pub command: String,
    pub message: String,
    pub error: bool,
}
```

Every non-empty `act` appends one entry after execution. The model records the
latest error flag and message, and a history window can put a command back in
the input when the rebuild reaches it; there is no second execution path.

## Implementation history

1. Added `workspace.rs` with the grid, window catalogue, placement rules and
   unit tests.
2. Added `CommandHistory` and `Workspace` to `Model`; removed the fixed `Pane`
   enum and pane-switch tests.
3. Replaced `pane_bar`, `fader_bar` and the pane match in `gui.rs` with the
   workspace, window picker, tile chrome, drag/resize interaction and the left
   control rail; window bodies were split out of the old renderers.
4. Removed the chrome again: top bar, control rail, command bar, window bodies
   and every picker control. The canvas, its grid, the empty-state text, the
   window tile and the drag/resize/close gestures stayed, and the model was left
   untouched for the real add flow.
5. Updated the desktop guide, the phase note, the roadmap row and this design;
   regenerated the completeness ledger.
6. Changed the grid from centre dots to cell-edge lines, and brought the Add
   Window box back as an empty surface reached by clicking the canvas.
7. Made the grid dotted, anchored the picker at the clicked point, and filled
   it with the category tabs and catalogue tiles (display only).
8. Added the 18th kind, **3D Viewer**, with per-window cameras and a live stage
   built from `Listings.rig`; design 26 owns the format, camera and display
   details.
9. Added the 19th kind, **Encoder Bar**, with eight feature tabs and four
   encoder display boxes; each step sends an existing `At` command through the
   model. The sheet listing carries the unmastered base value and a discrete
   channel's sets; design 27 owns the bar's model, gestures and boundaries.
10. Reduced minimum window sizes across the catalogue and made `add_at` shrink
    a spawned window down to its minimum when the default rectangle does not
    fit, preferring the clicked cell and its largest fitting size. Made the
    window frame and panes usable at those sizes: titles truncate before the
    close button, the command prompt compact when narrow, the Command Line
    output, Playbacks and Masters scroll, the Fixture Sheet narrows its Name
    column to keep a parameter column visible, and the Patch footer sizes to the
    tile. A headless GUI test paints every pane at its minimum size at 960 × 600
    and 1440 × 900.
11. Added the shared desk input dialog on every right-click editable value: Sequence
    Sheet cells, active Encoder Bar boxes (with presets from the tab's pool and
    the attribute's channel sets), Playbacks faders and the grand master, and
    Patch addresses, with the keypad, the Please / Clear / = row and one list
    beside it (Channel Sets for a discrete attribute, otherwise Presets); the
    edit keys, Specials toggles and desk action keys were removed globally.
12. Reworked the pool windows into the data-pool grid: one band of square tiles
    per pool (preset feature pools in desk order, then the live data pools),
    object tiles named and lighter, empty slots dark and blank, click to recall
    and right-click to confirm a delete; with `Store` in the command line a
    tile click opens the Store name dialog for every storable pool with filter
    feature chips, and `Listings.preset_pools` names the feature pools the
    fixture types declare.
13. Split the preset windows into one type per window: added Dimmer, Position,
    Gobo, Color, Beam, Focus, Control, Shapers and Dynamic to `WindowKind`,
    added the Presets picker tab, made the selected Encoder Bar tab desk state
    shared with Dynamic, aligned one-type preset tiles to the 12 × 8 background
    grid with a fixed 12 columns (resize reveals more without moving tiles),
    removed the programmer message line from pool windows, and proved with an
    engine test that a value-preset store ignores other pools in the programmer.
14. Made the Presets window one multi-type pool grid (no per-feature bands):
    a preset number holds several typed `Preset` entries, combined into one
    tile; the engine adds `Store Preset <n> ["name"]`, `At Preset <n>` and
    `Delete Preset <n>`, and the Pools window shows the multi-type Presets
    band first. Replaced the fixed 12-column clipped pool grid with an endless
    dynamic grid on every single-pool window: its tiles fill the window's whole
    grid footprint aligned to the workspace background grid (the title, drag
    strip and close `×` overlay the top row; the resize grip is bottom-right),
    it reflows row-major on resize, scrolls down except at one cell tall
    (minimum 2 × 1; one endless row scrolling across), hides scroll bars and
    re-fits the cells when a window is added or resized. A re-store of a
    multi-type preset replaces its whole set of feature pools, and the store
    and delete dialogs never treat a combined mixed-name tile label as a
    single stored name.

## Tests

- **Blank start** — a new workspace has no windows, and adding/removing windows
  never runs a command or marks the snapshot dirty.
- **Placement** — a window added without a cell goes to the first free grid
  slot at its default size; a clicked cell is preferred when it fits; a full
  screen returns `None`.
- **Tight spawning** — when only a small free area remains, a new window
  shrinks from its default to its minimum (for example the Fixture Sheet to
  8 × 2 in a full-width strip, and the Encoder Bar to 4 × 2 in a corner). A
  clicked cell wins over a larger free area elsewhere with the largest size
  that fits it; an occupied clicked cell falls back to the largest default
  window that fits; with no click the largest free rectangle wins.
- **No overlap** — moving or resizing onto another window fails and leaves the
  original rectangle intact.
- **Bounds and minimums** — a window cannot move outside 12 × 8 or shrink below
  its minimum; resizing clamps at the grid edge. The small minimums are
  exercised by resizing the Fixture Sheet to 4 × 2 and refusing 4 × 1 or 3 × 2.
- **Identity** — every added window gets a unique ID, and closing one does not
  renumber the others.
- **Clear** — removing all windows returns to the empty-screen state without
  touching the model input or engine revision.
- **Catalogue** — all 28 `WindowKind`s appear in `All`, no kind is duplicated
  in a tab, every default size fits the grid and its minimum, `3D Viewer` is
  first alphabetically and in Common and Tools, `Encoder Bar` defaults to a
  landscape 8 × 3 rectangle with a 4 × 2 minimum in Common and Tools, and the
  Presets tab holds Dimmer, Position, Gobo, Color, Beam, Focus, Control,
  Shapers, Presets and Dynamic.
- **History** — a successful command and a failed command each append one
  entry; the last entry records the error flag and message.
- **Existing widget tests** — pool commands, fader commands, cue commands and
  the command-line echo still produce exactly the same text.
- **Clear and Go** — the engine suite checks that bare `Clear` drops the
  selection first, a second `Clear` (or `Clear Values` with no selection)
  clears the whole programmer, and `Go` at the last cue wraps to the first
  cue.
- **Shared input dialog** — headless tests cover percent and seconds parsing,
  keypad keys, On/Off and trigger edits, preset filtering by pool, channel
  sets, and the commands for cue, attribute, fader and patch targets; headless
  egui tests right-click a Sequence Sheet cell, an Encoder box, the grand
  master and a Patch address, click a keypad key, press Enter on an On/Off
  dialog, and check that the dialog paints only the keypad and its one list
  (Presets, or Channel Sets for a discrete value).
- **Data pool grids** — headless model tests cover band order and captions,
  fitted-cell geometry and endless pool-grid layout (multi-row reflow,
  single-row horizontal mode, slot numbers past every stored object), one-type
  window pools (Dynamic follows the Encoder Bar tab), the multi-type Presets
  pool (combined tiles, `At Preset <n>`, `Store Preset <n>`, `Delete Preset
  <n>`), tile labels, store and delete commands with quoting for every pool,
  filter feature   choices, the `Store` keyword in the command line, tooltips, store notes and
  mixed-name dialog rows. Headless egui tests paint a Color window through the
  real workspace chrome at 4 × 3, 3 × 5, 2 × 2 and 2 × 1 footprints (every
  footprint cell is a tile aligned to the base grid, slot 1 is the top-left
  cell, the next row starts after the fitted columns, a 2 × 1 window is one
  row) and through a bare pane (only Color tiles, each one background grid
  cell with a 2-point seam, 4 × 6 fitted cells, no band header, no programmer
  text line) to check the grid order, reflow on resize, endless scrolling down,
  and a one-cell-tall window scrolling across one row; paint the multi-type
  Presets window (one lighter named tile per preset number holding Dimmer and
  Color, dark empty slots, no feature bands) and check store through its
  dialog, recall applying every pool, right-click delete of every entry, mixed
  name handling and its first band in the Pools window; check Dynamic
  follows the Encoder Bar tab and names the pool in its title; click an object
  tile to apply the preset to the programmer; put `Store` in the command line,
  click an empty tile, type a name, press Please and check the preset appears
  with the stored value; update an occupied tile with Enter; reject a filter
  store without features and close it with Escape; and right-click an occupied
  tile to delete it only after confirming. Further headless egui tests click a
  Group tile (selection changes) and World, Filter, Effect and Sequence tiles
  (each switches on, off or active), store a Group and a Filter with a chosen
  feature chip, store cue 1 on an empty sequence tile, check the pool window
  paints no Store toggle or status line, cancel the dialog, and check that
  closing a pool window clears its dialog.
- **Not tested here** — the window has no display in this environment. The
  workspace model, catalogue and command mapping are headless-tested; the
  canvas, first-frame layout, drag feel and resize feel still need a real
  X11/Wayland desktop pass as part of the hardware/display release gate.

## Boundaries

- No saved views, layouts, multiple screens, view buttons or quickeys. The
  screen is session-local and starts blank.
- No drag-and-drop of pool objects, no multi-selection or pages in a pool
  grid (the single-pool grid is endless and every slot is reachable by
  scrolling; a Pools band shows its stored objects plus one empty row), no
  window settings pop-ups, no column editor or themes editor.
- No layout viewer, content sheet, phaser/recipe editor, selection grid,
  special dialog, MAtricks editor, Xkeys, RDM, media or plugin windows. The 3D
  Viewer is the one visual stage this build has; its own boundaries (no
  selection rail, stage presets, render quality, fixture rotation or saved
  cameras) are in design 26.
- No engine, show or desk format change.
- The multi-type preset forms `Store Preset <n>`, `At Preset <n>` and
  `Delete Preset <n>` are new engine commands; every other action remains an
  existing command where one exists.

## Risks

- **Grid interaction is fiddly.** A move/resize gesture can be rejected on one
  frame and accepted later; the implementation keeps the original rectangle
  until a valid target is found, so the window never jumps into an overlap.
- **No persistence is a deliberate gap.** Operators may expect the screen to
  survive a restart. Saved views are a separate design; this item does not fake
  them with a hidden file.
- **The UI is incomplete on purpose.** The window cannot add a window yet, so a
  first-time user sees an empty screen with a hint. That is the rebuild's
  starting point, not a finished feature.
- **The real display remains unverified.** The GUI feature compiles and the
  headless model is tested, but no frame has been rendered on X11/Wayland here.
  The hardware/display proof remains the release gate.
