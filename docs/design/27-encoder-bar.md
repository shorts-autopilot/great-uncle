# 27 · Encoder Bar

**Rank** 11 (follow-up) · **Order** 27 · **Size** M · **No format change** · **Depends on** 18 (desktop GUI), 25 (window workspace)

**State** built (headless and GUI tests; no frame rendered on a display here).

## Problem

A parameter is awkward to change through the command line when the operator
only wants to nudge a value. The desk solves this with an encoder bar: feature
tabs choose a family of parameters, and a row of encoder display boxes shows
one parameter each with its value and a wheel. Turning a wheel changes the
value in the programmer.

The supplied grandMA3 reference image shows much more than this build needs:
a toolbar, link values, phasers, timing, playback masters and eight columns of
desk chrome. This item builds only the tabs and four encoder boxes, in an
ordinary workspace window with the normal move, resize and close behaviour.

## Behaviour

- **Window** — **Encoder Bar** is the 19th `WindowKind`. It opens as a landscape
  8 × 3 cell tile with a 4 × 2 minimum, and is listed under Common, Tools and
  All. It moves and resizes on the 12 × 8 grid like every other window. Its
  layout is recalculated from its own pane rectangle every frame, so the tab
  strip and four boxes fill the pane at any position or size down to the
  minimum.
- **Tabs** — the top row is the eight feature groups in desk order: Dimmer,
  Position, Gobo, Color, Beam, Focus, Control and Shapers. The active tab is
  session state on the window and defaults to Dimmer; clicking a tab switches
  the parameters shown.
- **Four encoder boxes** — the bottom row has exactly four boxes. Each box is a
  parameter slot with the parameter name, a virtual wheel and the current
  value. The active tab fills slots from the matching feature pool
  (`SheetTable` columns' `pool`), taking columns in Fixture Sheet desk order
  and selected fixtures in selection order. A parameter is shown only when
  every selected fixture has it. A tab with more than four shared parameters
  shows the first four; unused slots are greyed out with a dash and a dim
  wheel. Dimmer therefore uses the first box on a dimmer, Position uses Pan
  then Tilt, and Color uses Red, Green, Blue and White on an RGBW moving wash.
  Focus holds Zoom and Focus; Beam holds the lens shutter and beam controls —
  Strobe, Shutter, Iris, Prism, Frost and Beam attributes — whatever a profile's
  feature label says. Control and Shapers stay greyed on a profile that
  declares no such pools.
- **Values** — each active box shows the value in the attribute's own terms:
  degrees for position, percent for intensity, the named set for a discrete
  wheel. When the selected fixtures differ, the box reads `Mixed`; the wheel
  steps from the first selected fixture. With no selection, a stale selection
  or no parameter of that feature on the selection, all four boxes stay greyed
  and a hint explains why.
- **Wheel** — scrolling over an active box or dragging its wheel turns it.
  Scrolling up, or dragging right or up, increases the value; the opposite
  direction decreases it. A drag locks to its dominant axis after a couple of
  pixels so a slightly diagonal gesture cannot jitter between directions. A
  continuous attribute moves 1% (0.01 normalised) per step; a discrete
  attribute moves one named set per step. Both stop at the top and bottom of
  their range instead of wrapping. The wheel pointer follows the value fraction,
  or the named set position for a discrete channel.
- **Command path** — every step sends the existing top-level command `At
  <technical attribute> <percent>` through `Model::run` (the same command path
  as the Command Line). Percent is rounded to two decimals with trailing zeros
  removed, so `At Pan 51` and `At Gobo 15.49` are ordinary existing syntax for
  any fixture type. A discrete step sends the midpoint level of the target set.
  No direct engine write, new command or command syntax is introduced.
- **Masters and effects** — the value a wheel edits is the base value before
  effects, intensity masters and blackout. With a 50% grand master and a
  fixture at full, the Dimmer box still reads `100%` and steps to `99%`
  (`At Dimmer 99`), not from the mastered 50% reading. The Fixture Sheet keeps
  its mastered display.

## Data and code

- **Listing additions** — `SheetValue` gains `sets: Vec<SheetSet>`,
  `current_set: Option<usize>`, `base_text` and `base_level`; `SheetSet` holds
  a named set and its normalised level. `SheetValue::from_levels` fills the
  rendered `text`/`level` exactly as before and derives the base fields from
  the unmastered, pre-effect level. `Stage::base_level` exposes the programmer
  over playback over home chain without effects or masters; effects and
  highlight remain in the rendered path. A discrete channel's `current_set`
  follows the base level so an effect cannot move the wheel's set. The Fixture
  Sheet continues to read `text` and is unchanged.
- **Feature pools** — `preset::pool_for` routes standard Zoom and Focus
  attributes to Focus and Shutter, Strobe, Iris, Prism, Frost and Beam
  attributes to Beam regardless of a profile's own feature label. The built-in
  moving wash and moving spot profiles declare Zoom and Focus as Focus. Fixture
  Sheet columns sort in desk order: Dimmer, Position, Color, Gobo, Beam, Focus,
  Control, Shapers, then the rest.
- **`crates/desktop/src/encoder.rs`** — pure model: `EncoderTab`,
  `EncoderParameter`, `encoder_slots`, `step_command`, `attribute_command`,
  `command_percent`, and the `knob_fraction` helper. All command mapping and
  clamping live here and are unit-tested without a window.
- **`crates/desktop/src/gui/encoder.rs`** — pane layout (`encoder_layout`,
  `box_parts`), egui painting, tab hit testing,   box interaction, scroll and
  drag accumulation (`scroll_steps`, `DragAxis`), and the per-window
  `EncoderBarState` stored in `Desktop.encoders`, removed on close.
- **Workspace wiring** — `WindowKind::EncoderBar`, `EncoderBarState` in
  `Desktop`, `window_body` dispatch in `panes.rs`, and `encoder` exported from
  the desktop crate.
- **Existing command grammar** — `At <attribute> <percent>` is already parsed
  for the current selection; the encoder bar only builds its text. No engine
  command, show format or desk format changes.

## Tests

- **Encoder model** — eight tabs in desk order; Dimmer, Position, Color, Beam
  (Strobe) and Focus (Zoom and Focus) slot filling and greyed unused slots; a
  selection with differing values reads `Mixed` and only shared parameters
  appear; empty and stale selections disable all boxes. Library integration
  confirms the moving wash shows Zoom and Focus on Focus and Strobe on Beam,
  and the moving spot shows Prism on Beam.
- **Pools** — Zoom and Focus stay in Focus even when a profile labels them Beam,
  and a Shutter attribute with another label stays in Beam.
- **Stepping** — continuous steps produce `At Pan 51` and clamp at 0 and 1;
  discrete wheels step one named set and clamp at the ends; percent formatting
  trims trailing zeros.
- **Command-layer integration** — with a fixture loaded from the library, a Pan
  wheel step runs `At Pan 51` through `Model` and renders `5.4°`; a Gobo step
  runs `At Gobo 15.49` and selects the next set; under a 50% grand master with
  the fixture at full, the Dimmer encoder reads `100%`, sends `At Dimmer 99`
  and reads `99%`; with blackout on, the Fixture Sheet cell reads `0%` while
  the Dimmer encoder still reads `99%` and steps to `At Dimmer 98`.
- **Engine listing** — with an effect running, the grand master at 50% and
  blackout on, the sheet cell's rendered text and level are mastered while its
  `base_text` and `base_level` stay at the programmer's full.
- **GUI** — layout stays inside the pane at four sizes and origins; scroll and
  drag accumulation convert to whole steps in the right direction; a painted
  tile emits shapes only inside its own rectangle; a headless egui pass hovers,
  clicks and releases the Position tab, scrolls over the Pan box, then drags it
  right, checking that the real pane switches tab, sends `At Pan 51` and
  `At Pan 52`, reads `5.4°` and `10.8°` from fresh snapshots and clears its drag
  state on release; a right-click on the Pan box opens the shared input dialog
  with the Pan attribute, the Position pool's presets and the Pan channel sets,
  and a chosen preset runs `At Preset Position 1` through the model.
- **Workspace** — 19-kind catalogue order, Encoder Bar 8 × 3 default and 4 × 2
  minimum, title and Common/Tools membership; spawning into a 4 × 2 corner
  shrinks the bar to its minimum.
- **Not tested here** — no display is available on this host, so the frame,
  wheel feel, text fit and resize behaviour have not been visually inspected.

## Boundaries

- No fixture-selection surface is added; the bar acts on the desk's current
  selection.
- No link values, toolbar, phaser or timing controls, selection/filter
  dropdowns, grand master, encoder pages, encoder pools or saved encoder bar
  layouts.
- The Patch window's encoder-invert flags remain stored show data and are not
  applied to the virtual wheel yet.
- No edit of the Fixture Sheet and no presets created by the bar; the shared
  input dialog can apply stored presets from the tab's pool. No new command,
  undo history change, show format or desk format change.

## Risks

- **No visual check** — layout arithmetic and paint bounds are tested, but
  label fit and wheel contrast at small sizes need a real display pass.
- **Wheel sensitivity** — 50 scroll points and 18 pixels per step were chosen
  for a desktop mouse; a touchpad or high-resolution wheel may need tuning.
- **Selection is external** — without a selected fixture the bar is inert and
  shows a hint; selecting fixtures still needs the command line or a future
  selection surface. Control and Shapers likewise stay greyed unless a profile
  declares those pools.
