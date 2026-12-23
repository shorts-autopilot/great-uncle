# Phase 5 — a desk that can be left running

Phase 4 closed the first loop: cues, timecode, move-in-black and undo. Phase 5
is the work that makes the desk safe and expressive in a real room: the show and
the console get separate owners, output has its own clock and telemetry, every
edit survives a crash, the rig can be blacked out and locked, cue lists run
themselves, fades can be split per attribute, and a fixture has a base look
instead of DMX zero.

Each item landed with its own tests, in the order the designs ask for.

## Show data and desk state (03)

`look.olshow` stores programming; `look.oldesk` stores the handles: selection,
programmer, masters, executor fader positions and playback positions. `Save`,
`Save Show`, `Save Desk` and `Load Show` address them independently. A v4 file's
programmer and master positions are handed to the desk on load. Show v5.

## Output scheduling, telemetry and the watchdog (05)

Each universe has a self-clocked worker, so a slow universe cannot stall
another. `Status` reports measured `achieved_hz`, frames, errors, reconnects,
send time and staleness. A broken transport reconnects with backoff; a stalled
engine fades that universe to black rather than freezing the last look.

## Journal, autosave and replay (04)

Every edit is appended to `<show>.journal` as a statement and replayed through
the ordinary command path. `<show>.autosave` is a full snapshot written on a
timer and after every save. `--autosave`, `--journal` and `--no-recover` control
them.

Replay starts after the newest thing the document already contains:

- a successful `Save` writes a checkpoint naming the canonical show path;
- a snapshot records the journal revision it was taken at, including when the
  journal was switched off (the console reads the file's head at startup);
- a snapshot written by an older build without a revision is treated as the
  journal's new head, so its stale tail is never replayed onto it.

A journal that lost its head to rotation or damage starts where the file starts
and says so; a break in the revision chain stops replay.

## Blackout and lock (06)

`Blackout [Fade s]` and `Blackout Off` scale intensity without touching colour,
position or the programming; lifting the blackout is always allowed. `Lock
[code]` / `Unlock [code]` refuse mutating commands through the `mutates()`
allow-list.

## Cue triggers and executor state (01)

A cue stores `Go`, `Follow t` or `Time t`; `Cue n Trigger …` retimes it without
restoring values. `Follow` counts from the settled fade and `Time` from the cue
start, with no wrap past the last cue. Executors gain `Mode Go | Fader | Flash |
Solo`, and their fader, flash and solo handles live in the desk file. Show v6.

## Per-attribute timing, curves and stagger (02)

A cue can override its fade and delay per attribute, give each lane a `Linear`,
`EaseIn`, `EaseOut`, `EaseInOut` or `Snap` curve, and stagger consecutive
fixtures.

```
Store Cue 2 Fade 3
Cue 2 Timing ColorAdd_R Fade 0.5
Cue 2 Timing Dimmer Delay 2.5 Curve Snap
Cue 2 Stagger 0.2
Sequence 1
```

```
Cue 2  Fade 3.0s
  Timing  ColorAdd_R       fade 0.5s  delay 0.0s  Linear
  Timing  Dimmer           fade 3.0s  delay 2.5s  Snap
  Stagger 0.20s between fixtures
```

Internally a run carries one lane per changing attribute; a cue whose lanes all
match its own fade and delay at `Linear` keeps the older single-blend
arithmetic. Pause, resume and a hand on an executor fader rebase the lanes so a
held fade continues where it stopped. A cue settles when its slowest lane does,
so a quick colour fade cannot fire a `Follow` while a long move is still
running. Show v7.

## Fixture defaults and `Home` (07)

The renderer's base look is now `programmer > playback > home > 0`. Home is a
per-fixture map with the profile's `Channel.Default` as its fallback, so an
unedited rig comes up the way the GDTF profile describes instead of at DMX zero.

```
Fixture 1 Default                     list the effective home
Fixture 1 Default Dimmer 100          store an override
Fixture 1 Default Dimmer Off          drop it, back to the profile
Group 1 Default ColorAdd_R 50         the same for every member
Fixture 1 Home / Home / Group 1 Home  recall home into the programmer
```

`Sheet` prints the source next to each value: `P` programmer, `Pb` playback, `H`
home, `-` nothing. Cues still capture the programmer only, so a cue that does
not mention colour does not freeze it. A fade starts and ends at the home
value for every attribute the two cues do not store, so the blend matches the
look on stage at both boundaries (a colourless cue's home white fades through
the colour instead of jumping to zero and snapping back). Loading a pre-v8 show
reports every fixture whose profile default is not zero before the operator
sees it move. Show v8.

## Cue-editing safety (10)

A cue can stop tracking: `Cue n Block` materialises the state at that cue and
stores it whole, so later edits to earlier cues no longer move it; `Unblock`
turns it back into a delta. `Cue n Shield <attribute>` asserts one attribute at
the level it has at that cue and stores that level, so the shield survives the
very upstream edit it exists to block; `Cue n Shield` lists what is shielded and
`Cue n Shield <attribute> Off` removes the assertion. Both are visible in the
`Sequence` listing and in `Cue n Show`, which prints the cue's absolute state —
the look it actually produces, not the stored delta.

`Update [Cue n] [Sequence n]` merges every value in the current programmer into
a cue, defaulting to the cue that sequence is running, without retyping the
list. Attributes absent from the programmer keep their tracked values.
`Store Cue n` now merges by default, keeping values the cue already held;
`Store Cue n Replace` keeps exactly what the programmer has. `Cue n Move m` and
`Cue n Copy m [Sequence s]` renumber or copy a cue, timing and shields included,
and `Sequence::rebase` rewrites every delta so no cue's look moves. `Delete Cue`
refuses when a timecode event starts the cue and names the event and position
instead of failing with a generic validation error. Show v9.

## Blind, preview and highlight (09)

`Blind` keeps the programmer off the stage without a second buffer: `At`,
`Store` and `Update` still work and `Sheet` still lists the values, but the
renderer substitutes an empty programmer for as long as blind is on. Playback
keeps running, so editing during a show does not freeze it, and `Blind Off`
makes the edit appear in one frame. Blind is saved with the desk, and `Status`
and the shell header both carry a marker.

`Preview Cue 14 [Sequence 2]` renders that cue's tracked state with no
programmer, effects or masters and prints its first non-zero channels in
`Sheet`; a bare `Preview` inspects the next cue of the running sequence, and a
single-sequence show needs no `Sequence` clause. The frame is only a listing
value, never sent. `Preview Off` clears it, deleting the cue clears it with a
message, and moving the cue carries it to the new number.

`Highlight` holds every selected fixture at full intensity in the renderer,
after the programmer/playback/home chain and before the masters, so a grand
master still dims it. It is never a programmer write, so a store cannot capture
it, and colour and position are untouched. A blackout clears it, blind
suppresses it, and `Clear` (selection gone) and `Release` clear it too.

## 16-bit attributes and channel sets (08)

A profile's fine DMX slot is no longer dropped on import: `Channel.fine_offset`
records the low byte, the mode's footprint covers it, and the renderer writes
both bytes from one interpolated 16-bit value. A 50% pan is `0x7F 0xFF`; an
8-bit profile keeps its existing byte rounding and expands the byte by 257, so
its output does not move. `raw_from_level` is the high byte of
`raw16_from_level`, and `level_from_raw16` is the inverse.

```
Fixture 1 At Pan 50                 one level, two DMX bytes
Fixture 1 Gobo 2                   the second set, by 1-based index
Fixture 1 Gobo "Rotate CW"         by exact, case-insensitive name
Fixture 1 Gobo                     list bands and the current set
Group 1 Gobo "Open"                every member that has the attribute
```

A channel set is the profile's existing `ChannelFunction`, so no new show data
was needed for it. Choosing one stores the midpoint of its physical band as an
ordinary level, which fades and stores like any other value; the listing prints
both the physical band and the DMX bytes, including the fine byte on a 16-bit
channel. A mode that uses one slot twice — coarse or fine — is rejected at load
with both attributes named. Show v10.

## Patch tools and reports (11)

Patching is no longer one fixture at a time. `Clone Fixture 1 At 1.101 Count 8`
copies the source's type, mode, home and name, numbers the copies from the next
free fixture number, and places them at the source mode's footprint apart (or
`Step` slots apart). Every range is checked against the whole patch and the
clones among themselves before anything is inserted, so a failed clone leaves
the rig untouched.

```
Clone Fixture 1 At 1.101 Count 8     eight copies, atomically
Patch Check                          usage, gaps, overlaps, overflow
Patch Import "rig.csv"               replace the patch from a spreadsheet
Report Patch "patch.csv"            one row per fixture, same columns
Report Cues 1 "cues.csv"            the cue list as data
Report Show "show.md"               every shell listing as one document
```

`Patch Check` is read-only and reports gaps larger than eight slots, the largest
one with its address, plus any overlap, overflow, undefined universe or
unresolvable type/mode. `--check` prints it and exits non-zero on a problem, so
a rig can be checked before a fit-up.

The patch CSV has exactly `number,name,type,mode,universe,address`. Import
requires the header, matches it case-insensitively, ignores unknown columns with
a warning, and validates every row before replacing the patch: duplicate
numbers, unknown types, missing modes, overlapping ranges and overflow all name
the row and leave the old patch in place. Quoted fields may contain a comma; a
malformed quote or a row of the wrong width is refused rather than guessed at.

Reports route through the same listing functions the shell uses, so a report
cannot disagree with the screen. They write a file and nothing else: no journal
entry, no undo step, no revision bump.

## Effects: BPM, multi-attribute and phase (14)

An effect can drive several attributes at once, each with its own amplitude and
phase: `Store Effect 1 "Circle" Attributes Pan Tilt Phase Pan 0 Tilt 90` makes
the pair move a quarter cycle apart. `Effect 1 Attributes …` replaces the target
list, and `Effect 1 Attribute Pan Size 30 Phase 120` edits one target without
touching the others. Fixtures missing a target are skipped, and the listing
says how many fixtures lack it.

`Rate 1/4` makes an effect musical: its cycles are derived from the desk tempo
at evaluation time, so `Tempo 128` retimes every running musical effect without
restarting its phase. `Rate 2hz` is a free rate and ignores the tempo;
`Effect 1 Tempo Off` freezes the current derived rate into hertz. `Tempo 128`
sets the desk tempo directly and `Tap` (or `Tap Tempo`) averages the last taps,
with a gap longer than two seconds starting a new count-in. Show v11; a v10
effect becomes one target with its old size and phase 0.

## External timecode and tracks (15)

A timecode show can now follow an external clock. `Store Timecode 1 Source Mtc
"/dev/ttyACM0"` opens a 31 250 8N1 MIDI port when the show starts; `Source Osc`
arms the same follower for positions from the OSC listener, and `Source
Internal` keeps the Phase 4 clock. Quarter-frame and full-frame MTC are decoded,
song-position messages are ignored with a warning, and 29.97 drop-frame is
converted with the two-frames-per-minute rule before the player sees it.

```
Store Timecode 1 "Song" Fps 25 Source Mtc "/dev/ttyACM0"
Timecode 1 Track 2 "FX"
Timecode 1 Track 2 Add 00:00:01:00 Effect 1 On Group 2
Timecode 1 Add 00:00:00:00 Sequence 1 Cue 1
Timecode 1 Marker 00:02:00:00 "Chorus"
```

Tracks are named, numbered and independent: `Timecode 1 Add …` still writes
track 1, old v11 files become one track named `Cues`, and same-frame events fire
in track order. An event is a cue or an effect on/off, and each action goes
through the same engine method the command line uses. Markers are labels and
have no behaviour.

The follower treats a move within ±2 frames as the clock and fires the events
in between; anything larger is a locate and fires nothing. A signal missing for
more than 500 ms marks the player `stalled`, and more than five seconds stops
it. A missing MTC port or a frame-rate mismatch is reported as `source
unavailable` and never silently falls back to the internal clock. Show v12.

## OSC and the browser remote (12)

The console can now be driven from the network. It listens for OSC 1.0 on
`--osc-port` (default 9000) and serves a token-protected page on
`--remote-port` (default 8080), both on loopback unless `--remote-bind` says
otherwise. `--no-remote` turns both off; `--remote-token-file` moves the token
file from `~/.openlight/remote.token`. Binding either port is a startup error,
not a warning.

```
/openlight/executor/1/go           -> Go Executor 1
/openlight/executor/1/fader 0.75   -> Executor 1 At 75
/openlight/blackout 1              -> Blackout
/openlight/fixture/5/at 0.5        -> Fixture 5 At 50
/openlight/timecode 1.5            -> feed the active Osc timecode source
```

OSC is inbound only and is implemented from scratch: padded strings, bundles,
`i`/`f`/`s`/`b`, bounded packets, ignored future timetags. Unknown addresses are
counted and ignored. The page shows executor buttons, the grand master and
blackout, a command box and the engine's replies. `GET /state` is the same state
`Status` reads, `POST /command` runs an ordinary command line, and `GET /events`
pushes state over Server-Sent Events. Every request except the static page needs
the bearer token; a foreign `Origin`, oversized body, missing content type and
an over-limit burst are refused. The remote holds no lighting state: all writes
go through one bounded dispatch queue into `Engine::execute`, so a packet flood
cannot starve the engine tick.

`Status` reports the bound addresses and OSC/HTTP counters. The remote adds no
show or desk fields, so there is no format version change.

## MVR and the fixture builder (13)

`Import Mvr "rig.mvr"` reads the MVR scene description, extracts its embedded
GDTF archives and applies the whole rig as one validated mutation. Fixtures keep
their MVR names and addresses, are numbered from the next free number in
document order, and a name collision gets a numeric suffix. Re-importing a rig
with the same names updates those fixtures instead of duplicating them. Missing
profiles, bad addresses and overlapping ranges skip only the affected fixture
and become warnings; one `Matrix` warning counts the positions the show has no
3D model for. `--mvr <file>` runs the same import before any `--script` line.

Profiles are editable JSON rather than XML. `Import Type` / `Export Type` move
`.olft` files, `Copy Type` duplicates a key, and `Type New`, `Type <key> Mode`
and `Type <key> Channel` build a profile through the same validator. The profile
home map is the fallback after a fixture's stored home and before the channel
default. The show format stays at v12; the new profile home field is optional,
so older documents load unchanged.

## CLI ergonomics, macros and undo groups (16)

The console is usable from scripts and CI. `--version` prints the package and
show format; `--command` runs repeatable statements before a file or stdin
script; `--check [file]` prints only `path: problem` lines and exits 0/1 without
starting output; `--status --json` emits a stable status object and exits;
`--quiet`, `--log <file>`, `--desk <file>` and `--completions bash|zsh|fish`
round out the product surface. `--log` is append-only and separate from the
journal.

`Begin [label]` / `End` group edits into one undo step. A group is visible in
`Status` (`undo group open: N edits`) and in the shell prompt, cannot nest, and
refuses `Undo`/`Redo` until it closes; `Load`, `New` and recovery clear it.
`Patch Import`, `Import Mvr`, `Import Type` and `Macro Run` open a group
internally, so the common bulk operations are atomic without typing `Begin`.

Macros are named statement text stored in the desk file. `Macro <n> "name" …`
stores or replaces, `Add`, `Delete`, `Macro [n]` and `Run` edit or execute it.
Expansion goes through `Engine::execute`, so aliases cannot bypass validation;
the stack refuses a self-call and caps nesting at eight. `Wait` is accepted in
the text but refused at run time, because the engine owns the output tick.

## Release readiness (17)

This item adds no feature. It is the work that makes the previous sixteen safe
to ship.

**Untrusted input.** Every `.gdtf`, `.mvr`, show file and desk file is checked
before parsing, and every limit is named in the error:

| Limit | Value |
|---|---|
| archive entries | 64 |
| one entry, uncompressed | 4 MiB |
| one archive, uncompressed | 16 MiB |
| path shape | relative only: no absolute, drive-qualified or `..` entry |
| channels in one mode | 512 |
| functions on one channel | 4096 |
| fixture types in one show | 1024 |
| show file on disk | 64 MiB, refused from metadata before a read |

The checks live in `crates/engine/src/limits.rs`. Property tests run on every
`cargo test` for the command line, show JSON, desk JSON and timecode parser;
`fuzz/` carries coverage-guided targets for show files, GDTF profiles, MVR
rigs and command input, with the example files as seeds. Fuzzing runs nightly in CI and is not a pull-request
gate.

**Hardware probe.** `openlight --probe` and bare `Probe` send three whole
frames to every detected port (and every configured `--output`), measure the
sustained rate and jitter, and report the break/MAB the transport asks for. A
port that opens but does not finish inside two seconds is reported as
`unknown (no DMX framing observed)` instead of hanging the console. A pty test
covers the real open/configure/write path, a blocking fake covers the timeout,
and ports the runtime already owns are skipped. No real adapter was available,
so the report has not yet been validated on hardware.

**Platforms and MSRV.** Serial framing is `termios2` on Linux, `termios` +
`IOSSIOSPEED` on macOS, and native COM through `windows-sys` on Windows; any
other target builds with a fallback that refuses `generic:` at open time. CI runs the tests on Linux, macOS and Windows against
stable and the declared MSRV. The MSRV was raised from 1.82 to **1.89** in this
item because the locked dependency set (`time 0.3.55`, `zip 9.8` and
`proptest` for the tests) already required it; the old declaration was not true
and the matrix now tests the real number. `cargo deny` then found two
advisories in `zip 2.6`, so the reader moved to the fixed `zip 9.8` line — the
archive limits themselves are unchanged.

**CI and supply chain.** `.github/workflows/ci.yml` runs fmt, clippy with
`-D warnings`, the workspace tests, the specification check, the demo trace
diff, the platform/MSRV matrix, a USB job and `cargo deny` (`deny.toml`). The
demo traces in `examples/expected/` are the actual last frame of each phase
demo, so a one-byte rendering regression fails a build.

**Packaging.** `packaging/make-tarball.sh` builds the binary and a tarball with
`README.md`, the changelog, security and contributing notes, `docs/`,
`examples/` and `packaging/udev/60-openlight.rules` (group `dialout`, mode
0660). `--version` includes the short git hash when built in a checkout; a
release tarball without a `.git` directory prints the package and format only.
On Windows, `packaging/windows/make-zip.ps1` writes a portable ZIP and
`install.ps1` copies the executables into `%LOCALAPPDATA%` with Start Menu
shortcuts; it is per-user, unsigned and does not edit PATH.

**Benchmarks.** `crates/engine/benches/render.rs` measures one render call on a
release build. These numbers were taken on the development host (Rust 1.100.0,
Linux x86_64) as a hand-check point, not as a CI threshold:

| Bench | Time |
|---|---|
| programmer, 2048 fixtures over 4 universes | 754 µs |
| playback, one cue with 1000 lanes | 840 µs |
| effects, 512 fixtures × 3 targets | 951 µs |

The design asked for 4096 fixtures over four universes. A 512-slot universe
holds at most 512 one-channel fixtures, so four universes physically hold 2048;
the bench uses that maximum rather than a rig the patch validator would reject.

## Desktop GUI (18)

`crates/app` now owns the startup sequence every front end needs: show and desk
loading, journal replay, autosave, GDTF/MVR imports, transport binding and the
runtime. The console keeps its argument parser and calls the shared `App`;
`crates/desktop` drew the five panes, command line, nine executor faders and
grand master in an eframe window behind the non-default `gui` feature; item 25
replaced the fixed panes with the window workspace below.

Drawing reads an owned `Snapshot` — revision, show name, structured listings,
rendered frame, desk view and playing cues — built under the engine lock and
used after it is released; the revision poll itself is lock-free. A click or drag turns into command text and goes
through `App::execute`; there is no second mutation path. `Engine::show` became
`pub(crate)` with a read accessor, and a test forbids the desktop crate from
depending on the engine, renderer, playback or timecode modules at all.

The toolkit spike, its measurements and the choice of eframe over iced and
slint are in [`DESKTOP.md`](DESKTOP.md). `--headless-smoke` loads, builds a
snapshot and exits without a display, which is how CI tests the model half.
The window itself was compile-checked and the GUI feature passes clippy, but it
has not been opened on a desktop in this environment; first-frame latency and
visual layout remain for the first person with a display.

## The colour model (19)

`Color Red`, `Color "#FF8000"`, `Color Rgb 255 128 0`, `Color Cmy 0 60 100`,
`Color Hsb 30 100 50` and `Color 3200K` write the selection's colour in the
fixture's own system: additive RGB (with white extraction on RGBW), subtractive
CMY, or the nearest named set on a colour wheel. `Fixture 1 Color …` and
`Group 1 Color …` are the same command through a target, and bare `Color` lists
each selected fixture's system, components and hex. The desktop Fixture Sheet
shows those same colour attributes as parameter columns — percent levels for
additive or CMY components, set names for a wheel — so a CMY fixture is no
longer reported as black. No show or desk field is added; the written values are ordinary
programmer levels that cues, presets, undo and the journal already understand.

The model is one sRGB space with a fixed named table. It is not a gel library
and not a colour-managed pipeline: a wheel set is matched by its name, and a
set with no colour word is still addressed with `Fixture 1 ColorWheel1 <set>`.
RGBW extraction uses `W = min(r, g, b)` without power normalisation, so white
is one emitter at full rather than four.

## Executor pages (20)

Executors now live on named pages. `Store Page 2 "Specials"` creates or renames
a page, `Page 2` and `Page Next`/`Page Prev` switch the desk's page, and
`Assign Page 2 Executor 1 Sequence 3` assigns elsewhere without leaving the
current page. `Assign Executor 1 Sequence 3` addresses the active page, as do
`Executor 1`, `Go Executor 1` and the flash, solo and fader commands. `Page`
lists every bank with its executor count and any solo, `Executor` lists only the
active page, and `Status` names the page.

A page is a bank of handles, not a second owner of programming: the show keeps
one validated executor list and each executor carries its page. A run's target
is `(page, executor)`, so page 1's executor 1 can keep running while page 2's
executor 1 is started, faded and released. Fader, flash and solo handles are
kept per page; a solo stays a global merge rule, which is why the page listing
marks where it is held. Deleting a page releases its runs and drops its
assignments in one undo step; undo brings the programming back but not the
released position. The last page cannot be deleted.

Show format v13 adds `pages` and each executor's page; page one is implicit on
disk and every older show loads with its executors on page 1 "Main". The desk
file stays v1: its flat v1 handle map is read as page 1, the active page is a
new field, and new handles are written under `page_executors`. `DeskView`,
the GUI fader pane and the web remote all follow the active page, and saved run
positions remember the page they came from.

## DMX in and merge (21)

The output path can now read as well as write. `--input 1=virtual` or
`--input 1=enttec:/dev/ttyUSB0` binds a reader to a universe; the ENTTEC
reader configures 57600 8N1, puts the widget in send-always receive mode and
parses its label-5 frames. `Dmx`, `Dmx In` and `Dmx 1` show the transport,
signal age, peak, frame and error counters, merge policy and trigger; `Status`
and the remote state carry the same input summary. A reader gets its own
thread, so a blocked or failed port cannot stall the engine tick or an output
worker.

Merge is per universe and stored in the show: `Dmx 1 Merge Off|Htp|Ltp`,
`Dmx 1 Priority Local|Input`, `Dmx 1 Loss Hold|Zero|Fade <s>` and
`Dmx 1 Timeout <s>`. HTP takes the higher value slot by slot. LTP remembers
which source owns each slot and when it last changed, so a local cue moving one
channel does not take the other 511 from the input; source priority breaks a
tie when both changed between renders. Loss of signal holds, drops or fades the
input by itself, while the local look keeps running. A raw slot can fire
`Dmx 1 Trigger <slot> Sequence <n> [Threshold <v>]` on a rising edge, and
`Dmx 1 Snapshot` captures the incoming look into the programmer through the
patched profiles, including fine channels.

Show format v14 adds the merge fields and the trigger to each universe; older
shows load with merging off, local priority, hold-on-loss and a one-second
timeout. The desk file is unchanged. The read path is hardware-gated: the
ENTTEC reader is tested against a fake serial link, not a widget, and a bare
`generic:` input is deliberately refused until break detection is proven on
real adapters. The hardware matrix remains the release gate.

## MAtricks, Shuffle and Align (22)

Selections now have a working shape. `MAtricks XBlock 2`, `XGroup 2`,
`XWings 2` and `XWidth 3` divide the selection into cells; blocks merge
consecutive fixtures, groups deal them into interleaved lanes, wings fold the
ends, and width transposes wrapped rows into columns. `MAtricks Transform
Mirror` reflects aligned values, and `MAtricks Reset` restores the defaults.
The shape is desk state: it is saved beside the show, does not change the show
format, and is repaired with warnings if a hand-edited desk file contains
impossible values.

`Shuffle [Seed n|Off]` permutes the selection deterministically: the same seed
and selection always produce the same order, and a bare `Shuffle` advances the
seed. `Align [<attribute>] <from> Thru <to> [Transition Linear|Sinus|Slow|Fast]`
interpolates one attribute across the resulting cells and writes the values to
the programmer. `AlignTransition` sets the default curve. The programmer keeps
normalised `f64` values, so profiles with fine channels receive the full
interpolation resolution; the three-fixture Pan test checks the coarse/fine
bytes rather than only an eight-bit level.

This is a one-dimensional selection tool. It does not implement the Y/Z axes,
a real Selection Grid window, a MAtricks pool, per-axis shuffle modes or the
encoder `<`/`>`/`><`/`<>` align modes; those need the grid and encoder surfaces.
The hardware and display proof remains the release gate.

## Windows serial backend (23)

Windows now has a real COM backend behind the same `SerialLink` contract as
Linux and macOS. `generic:COM3` opens the port with `CreateFileW`, configures
250000 8N2 with no flow control through `SetCommState`, and frames each
universe with `SetCommBreak`, the 176 µs hold, `ClearCommBreak`, the 12 µs
mark-after-break, one start-code-plus-512-slot write and `FlushFileBuffers`.
`enttec:COM3` uses 57600 8N1 and lets the widget own the DMX timing. COM10 and
above accept the `\\.\` device prefix, and `reopen` reopens the original name
after an unplug.

`--probe` discovers active ports from
`HKEY_LOCAL_MACHINE\HARDWARE\DEVICEMAP\SERIALCOMM`, so the probe covers the
same port list Device Manager shows. The path, DCB and registry-decoding tests
run on the Windows CI job; the module has also been cross-compiled for
`x86_64-pc-windows-gnu` here. A portable ZIP builder and per-user PowerShell
install/uninstall scripts live under `packaging/windows/`; they do not need
administrator rights and do not modify the machine PATH.

No Windows adapter, driver or logic analyser was available. The Windows
support claim is therefore **built, not hardware-verified**: break timing,
actual achieved Hz, jitter, hot-unplug recovery and ENTTEC traffic on COM
remain part of the hardware release gate. The backend also deliberately leaves
`generic:` input unsupported until break detection is proven on hardware.

## File management, backups and templates (24)

A save over an existing show now takes a timestamped show-only backup in a
`backups/` folder beside it. The newest ten are kept; the atomic writer still
keeps the immediate `.bak` generation. `Backup ["path"]` takes one explicitly,
and `Files ["folder"]` lists the `.olshow` files with size and UTC modification
time without parsing every document.

`Save As` is the explicit-name save under its familiar spelling. `Copy Show`
and `Rename Show` treat the show and its `.oldesk` companion as one unit and
refuse to overwrite an existing destination; `Delete Show` removes the working
pair but leaves `.bak` and `backups/` for recovery. `Save Template` writes the
show without its desk, and `Load Template` reads it without a companion desk.
A template is an ordinary show file, so `Files` can list a template folder and
the same copy/rename commands work on it.

The engine still has no active-show field: `Save As`, backup and template
writes do not rebind the App's show path, journal or autosave file. The copy,
rename and delete commands operate on the files on disk, so the in-memory show
must be saved first when those files are meant to be current. Show and desk
formats are unchanged. The hardware and display proof remains the release gate.

## Window workspace (25)

The desktop window no longer opens as a fixed five-pane viewer. It starts on a
blank **Screen 1** with a 12 × 8 snap grid: dark screen, dotted cell-edge grid
lines and the empty-state text. The workspace model keeps the 28 window kinds —
3D Viewer, Beam, Color, Command Line, Command Line History, Control, Dimmer,
DMX Sheet, Dynamic, Effects, Encoder Bar, Filters, Fixture Sheet, Focus, Gobo,
Groups, Masters, Patch, Playbacks, Pools, Position, Presets, Running Playbacks,
Sequence Sheet, Shapers, Status, Timecode Viewer and Worlds — with their
default sizes, minimum sizes and tab grouping (Common, Pools, Presets,
Playback, Tools, All), and it keeps placement, non-overlap, move, resize and
close. That model is headless and unit-tested.

The window's chrome is still deliberately gone: the top bar, left control rail
and global command line were removed so the UI can be rebuilt one piece at a
time on the operator's direction. The Add Window picker has returned with
category tabs and a tile for every kind in the catalogue, opened at the clicked
point; choosing a tile places that window at the clicked cell and closes the
picker. Every window now draws its pane from the snapshot — sheet, patch,
sequence sheet, pools, timecode, playbacks, masters, running playbacks, DMX
sheet, status and command line history — and its board keys append to the
command line, with Please or Enter running it. Window tiles draw, drag, resize
and close.

The original catalogue is still recorded in
[`design/25-window-workspace.md`](design/25-window-workspace.md), including the
official grandMA3 windows this build cannot fill — layout viewers,
content/phaser/recipe editors, MAtricks, selection grids, media and user pools,
menus, saved views and quickeys — and the subsystem each one waits for. Item 26
fills the 3D Viewer slot with the minimal stage described below.

`Model` keeps the command-only mutation path: selecting a fixture, recalling a
pool or moving a fader writes command text through `App::execute`, and a
bounded 100-entry command history is still in the model. The GUI feature
compiles and passes clippy, but no frame, drag or resize has been seen on a real
display here.

## 3D viewer (26)

A fixture now has a place on a stage. `Fixture 1 Position 2 0 -3` and
`Group 1 Position -2 1 4` store metres on a Z-up stage: +X stage left, +Y
upstage, +Z height, floor at zero. The origin is the default, the reply prints
no unit, and the write goes through the same validated, undoable, journaled and
lock-aware path as every other edit. Show format v16 added the per-fixture
`position`; it is omitted while it is the origin, a v15 show loads at the
origin, and the current format is v18.

`Add Window → 3D Viewer` places an ordinary tile: title bar, close button,
title-bar drag and corner resize are the shared gestures, and each window owns
its own camera. The wheel dollies along the line of sight (about a metre per
notch), a left drag turns the camera in place at 0.3° per point with pitch
clamped at ±89°, and a right drag pans on the camera's right/up basis so the
content follows the pointer. Cameras are session state: never in the show,
never in the desk, never sent as a command.

The body is one clipped stage image drawn by the pure-Rust headless renderer in
`view3d/light.rs`, with crisp egui markers and numbers on the 64 nearest fixture
positions. A depth buffer draws the dark floor, one-metre grid, origin marker
and fixture bodies. Light is added linearly from the same shared `BeamModel`:
exact cone/floor pools, fixture-body hits, volumetric shafts and gobo
projections. Colour is converted to linear once per snapshot, multiplied by
dimmer, added, tone-mapped and encoded to sRGB, so white emits white, coloured
beams keep their hue, overlapping beams brighten and dark gobo areas remove
light. Focus drives logarithmic near/far distance and defocus blur; the focused
distance changes with surface distance and Zoom, and a gobo has a separate
focal plane from the beam edge. The generic moving spot has real Breakup, Dots,
Star, Ring and Slit gobos, while old `Gobo 1`…`Gobo 5` names get deterministic
fallback patterns. The floor grid is thin, anti-aliased and low-contrast, and
solid floor, grid and bodies render at full display resolution (capped only at
3 000 000 pixels). Projection, near-plane
clipping and beam economics stay pure Rust in `view3d.rs` with no egui or engine
dependency, no GL call, no new dependency and no `unsafe`. Pan and tilt are
physical degrees centred on the channel's midpoint, so a symmetric `-270..270`
profile and an imported `0..540` profile both read 0° at 50 %.

The Fixture Sheet and the rig are built from one `Stage`, so a cue or effect
cannot show one value in the sheet and another in the viewer. Built-in RGB,
RGBW, moving wash and moving spot profiles default every additive colour
channel to 100 % (255 raw, 1.0 home), so an unprogrammed bright fixture is
visible instead of black; profile construction and legacy built-in upgrades do
the same, while subtractive CMY stays at 0. Profiles are `.olft`
v2 with optional `optics` and channel-set `gobo` fields; v1 loads with defaults
and saves as v2. Show format v18 embeds those fields and upgrades untouched old
built-in profiles on load; untouched old library files upgrade on start while
edited or imported profiles are kept. The library loader and old show/profile
loaders are tested. Show v18 and `.olft` v2 are one-way: make backups before
downgrading.

Each viewer caches its projection, texture, solid scene and gobo blur levels;
it re-renders only when the tile, camera or rig changes. Beams are restricted to
projected row spans, off-screen and dark fixtures are skipped, and floor, grid,
bodies and normal-rig gobo pools stay at display resolution. Only very large
rigs step their floor surface-light buffer and soft volumetric shaft buffer
down deterministically (0.34/0.22/0.12 linear for surface light and
0.75/0.32/0.22/0.13/0.09/0.05 for shafts) without dropping beams at the normal
64-beam limit; body-surface light is computed up to 256 beams and larger rigs
keep their solid body shading. Shaft rays intersect the fixed geometric cone
analytically and integrate the shared edge profile with Gauss-Legendre depth
samples. Focus sets one fixed angular edge softness for the whole beam from the
defocus at its surface distance, so the edge profile stays fixed along every
straight ray from the fixture to the floor. The shaft and its floor pool share
that profile at every Focus level, stay straight and meet exactly. Conservative
smooth hulls keep wide and tilted beams from clipping or showing polygon
facets. Beam hulls, spans and row bands render in parallel with
scoped standard-library threads. The ignored `measure_light_render_cost`
benchmark records roughly 118 ms full / 84 ms light-only at 16 fixtures, 105 /
76 ms at 64, 108 / 83 ms at 500 and 154 / 105 ms at 4 096 on the development
host (release, 960 × 675 display tile; times vary by roughly ten milliseconds
between runs). While a
viewer is open on a rig over 64 fixtures the desktop takes a rig-only snapshot
every 50 ms, with the full snapshot still every 250 ms. Each further block of
512 fixtures adds another 250 ms and 50 ms to those floors, because the rig read
grows with the patch: 4 096 fixtures refresh the rig every 400 ms and the full
snapshot every 2 s. The engine lock is held while a snapshot is built, never
while painting.

What is deliberately missing: walls or trusses, shadows between fixtures,
external gobo image files, prism beams, strobe animation, fixture rotation,
stage presets, MVR matrix/mesh import, pixel mapping, saved cameras, render
quality settings and shadow quality. The display pass on a real screen is still
required; headless pixel tests, not a viewed window, verify the image here.

## Pool tiles and Store

The Add Window picker has a **Presets** tab with one window per preset type —
Dimmer, Position, Gobo, Color, Beam, Focus, Control and Shapers — plus
**Presets** and **Dynamic** (the pool of the Encoder Bar tab selected now; the
selected tab is desk state shared by every Encoder Bar window). Every typed
preset window shows one feature pool and **Dynamic** follows the selected tab.
The **Presets** window is one multi-type pool: one preset number holds several
value types in one tile, labelled with its stored name (or `Preset <n>`);
clicking it runs `At Preset <n>` to apply every feature pool stored at that
number, and a right-click asks before `Delete Preset <n>`. The engine adds
these multi-type forms next to the typed ones: `Store Preset <n> ["name"]`
stores every feature pool that has programmer values at number `<n>`,
`At Preset <n>` applies them all, and `Delete Preset <n>` removes them all;
`Store Preset <Feature> <n>`, `At Preset <Feature> <n>` and
`Delete Preset <Feature> <n>` are unchanged.

Every single-pool window — the typed preset windows, Presets, Dynamic, Groups,
Worlds, Filters and Effects — is a bare grid with no separate title bar, band
header or programmer message line: its tiles fill the window's whole grid
footprint, aligned to the workspace background grid cells (one cell per tile,
thin 2-point seam). A window 3 cells wide and 5 tall shows 3 columns of 5 rows,
and the title, drag strip and close `×` are a compact overlay on its top row
with the resize grip bottom-right. The grid is endless and dynamic: it shows
the cells that fit the window's current size. With two or more rows, tiles
reflow into the fitted columns (1-3 on the top row, 4-6 on the next, and so
on) and scroll down through every slot; a window one cell tall (minimum 2 × 1)
is one endless row that scrolls horizontally only. Scroll bars stay hidden, the
wheel scrolls, and a window re-fits the cells and returns to its first slot
when it is first added or resized. A slot that holds an object is a lighter
tile with the object's name; an empty slot is dark and blank apart from its
small slot number. A multi-type Presets tile with mixed feature names joins
them with ` / `; its Store dialog starts with an empty name so an empty store
keeps each feature's own name.

The Pools window stacks bands: the multi-type **Presets** pool first (teal
header captioned `Preset Pool`), then Sequences, Groups, Worlds, Filters and
Effects, with a header block left of each pool's grid and the same
background-grid tiles. Its bands reflow their columns to the window and scroll
down with hidden scroll bars. Clicking an object tile runs its recall command
through the model (a typed preset applies to the programmer, a multi-type
preset applies every stored pool, a group selects, a world or filter switches
on or off, an effect starts or stops, a sequence becomes the active sequence),
and right-clicking an occupied tile asks before running its `Delete` command.

There is no Store toggle: the command line is the switch. With `Store` in the
command line, the next tile click opens a dialog that asks for the object's
name (prefilled on an occupied tile): `Please` or Enter runs the pool's
`Store` command — `Store Preset <Feature> <n> …` for a typed preset pool,
`Store Preset <n> …` for a multi-type Presets tile, `Store Group`,
`Store World`, `Store Effect` with the engine defaults, `Store Filter` with
the feature pools the fixture types declare as chips, or `Store Cue 1
"<name>" Sequence <n>` from a sequence tile (the field is `Cue 1 name`, so a
new sequence appears with cue 1) — and the new or updated tile then shows the
stored name. A typed preset store captures only the values of its own feature
pool and ignores every other attribute in the programmer; a multi-type store
captures each feature pool that has programmer values (both covered by engine
tests). A failed command keeps the dialog open with its error and keeps Store
in the command line; a successful store clears the command line, and Escape or
Cancel closes the dialog and clears Store. Both dialogs share one modal
scaffold (backdrop, centred position, focus-checked Enter), recall dispatch
sits on the `Pool` enum, and the engine's `Listings` gains `preset_pools`, the
feature pools the loaded fixture types can fill; the desktop adds stored-preset
pools and orders the bands. Show and desk formats are unchanged. The tile grid
is headless and tested, and headless egui tests click real tiles and dialog
buttons, scroll endless rows and resize-reflow the fitted cells; the window
has still not been viewed on a real display here.

## Presets and update clarity

Every lighting preset is now called a **Preset** everywhere: commands are
`Store Preset`, `At Preset`, `Delete Preset`, `Preset`/`Presets`, and
`Report Presets`; the show field and API use `Preset`/`presets`. Show format
v17 writes `presets`, and a v16 or older show migrates its old preset-pool key
on load. The retired pool name is gone from code, commands and docs. The
untyped forms `Store Preset <n> ["name"]`, `At Preset <n>` and
`Delete Preset <n>` address one preset number across every feature pool; a
number can now hold several typed `Preset` entries at once, and the typed
commands keep their per-feature meaning.

`Update Cue` reads the whole current programmer. The earlier design wording
called these "touched attributes", but the desk has no separate touched-set
state. Attributes present in the programmer are merged into the cue; attributes
absent from it keep their tracked values. The `Update` tests now state and
prove that behavior.

## Known limitations

- **No DMX hardware in the test environment.** Timing is exercised against a
  pty and a virtual transport, and input has only been seen through the virtual
  reader and fake serial links; electrical timing, real adapters and a widget in
  receive mode remain unproven.
- **Recovery is path-based.** A snapshot's revision belongs to the journal it
  was taken with; moving a show and its journal to another directory is not a
  supported recovery workflow.
- **Home is per fixture and attribute.** There is no per-mode home table, no
  park/default distinction and no automatic re-seed when a profile is
  re-imported.
- **The desktop window has not been opened on a real display here.** The
  workspace model and command mapping are tested headless, the GUI feature
  compiles and passes clippy, and the X11/Wayland builds are wired, but window
  creation, first-frame latency, visual layout, title-bar drag feel and resize
  feel were not observed in this environment, and the 3D Viewer's camera feel
  and beam contrast are equally unseen. The build host has no display, so the
  glow renderer has not rendered a frame. See [`DESKTOP.md`](DESKTOP.md).
- **The hardware probe has not met a real adapter.** Its timing, timeout and
  report logic are tested against a pty and a blocking fake, and the macOS and
  Windows backends are compile-checked, but electrical timing on actual
  USB-serial hardware remains unmeasured. `--probe` is the tool for the first
  person who can run it; report the numbers rather than assuming them.
- **The ENTTEC input reader has not met a widget.** Its label-8 receive-mode
  request, label-5 framing, short-payload padding and resynchronisation are
  covered through a fake serial link, but receive mode, the 57600 baud
  handshake and hot-unplug recovery are still part of the hardware gate.
- **The Windows COM backend has not met an adapter.** It compiles, its DCB and
  path mapping are unit-tested on Windows CI, and the probe enumerates active
  COM ports, but `SetCommBreak` timing, achieved frame rate, jitter and
  hot-unplug recovery on real drivers remain unmeasured. Treat Windows output
  as built and hardware-gated, not verified. `generic:` input is still refused.
- **Fuzzing is a nightly job, not a pull-request gate.** The property tests run
  on every test invocation; the fuzz corpus only grows when the nightly job
  finds a regression.
- **Benchmark numbers are host-specific.** They are a regression check for a
  developer, not an assertion in CI.
- **MTC was tested with synthetic bytes, not hardware.** Quarter-frame and
  full-frame decoding, drop-frame maths and the reader thread are covered by
  unit tests; a real MIDI interface remains unverified.
- **Macros are linear statement lists.** No variables, conditionals, loops or
  key/button triggers; a macro runs through the ordinary command path and stops
  at the first error.
- **MVR is a patch/profile carrier.** Geometry, models, trusses and layers as
groups are ignored, and there is no MVR export. Real archives vary in
dialect; the parser accepts namespaces and a missing `<Scene>` wrapper, but it
has not been run against a large vendor library.
- **The remote is plain HTTP and loopback by default.** There is no TLS; a
  token on a trusted show network is the security model, and `--remote-bind
  0.0.0.0` is an explicit opt-in. OSC has no authentication at all, so expose
  its port only on a trusted network.
