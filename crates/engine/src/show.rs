//! The show file.
//!
//! A show is self-contained: fixture types are embedded, so a show opened on
//! another machine never depends on a local fixture library. The format is
//! versioned and every document is validated on load and before save.
//!
//! Version 2 adds presets, sequences and executors. Version 3 adds groups,
//! worlds, filters and effects. Version 4 adds timecode shows. Version 5 moves
//! the programmer, the masters and the executor faders out of the show and into
//! the desk file, because they are handles rather than programming. Version 6
//! adds cue triggers and executor modes. Version 7 adds per-attribute timing,
//! curves and stagger. Version 8 adds each fixture's home look, the base that
//! renders when neither the programmer nor playback has a value. Version 9 adds
//! cue `blocked` and `shield`, the two ways an operator stops tracking from
//! rippling through the rest of the list. Version 10 adds a fine DMX offset to
//! each channel, turning a profile's second byte into real 16-bit precision.
//! Version 11 gives effects several targets with per-target phase and size, and
//! an optional musical rate evaluated against the desk tempo. Version 12 turns
//! each timecode's flat event list into tracks, adds effect actions, markers and
//! an external source. Version 13 puts executors on pages, so the same number
//! can address a different cue list on each bank. Version 14 adds DMX input
//! merging and triggers to each universe. Version 15 adds the per-fixture pan
//! and tilt inverts. Version 16 adds each fixture's virtual stage position, in
//! metres. Version 17 renames the preset pool in the document from its older
//! key. Older files still load: new sections default to empty, a missing fine
//! offset means 8-bit, a missing page means page one, the v5 upgrade hands the
//! values it finds in an old file to the desk through a [`LoadReport`], and the
//! v8 upgrade reports any fixture whose profile default is not zero.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::effect::{Effect, MAX_EFFECTS, MAX_RATE_HZ, MAX_SPREAD_DEGREES};
use crate::fixture_type::{FixtureType, Mode};
use crate::levels::Levels;
use crate::limits::{MAX_SHOW_BYTES, MAX_SHOW_TYPES};
use crate::patch::{self, PatchRange};
use crate::playback::{format_cue_number, Executor, Sequence, MAX_CUE_NUMBER, MAX_TIME};
use crate::pools::{Filter, Group, World, MAX_GROUP_FIXTURES, MAX_POOL_OBJECTS};
use crate::preset::{MultiPreset, Preset};
use crate::timecode::{
    self, Action, TimecodeShow, TimecodeSource, MAX_FPS, MAX_TIMECODES, MAX_TIMECODE_EVENTS,
    MAX_TIMECODE_TRACKS, MIN_FPS,
};

pub const SHOW_FORMAT: &str = "openlight-show";
pub const SHOW_VERSION: u32 = 19;
/// Older documents that still load, oldest first.
pub const READABLE_VERSIONS: &[u32] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
];
/// Fastest rate master accepted, as a factor (400%).
pub const MAX_RATE_MASTER: f64 = 4.0;
pub const MAX_UNIVERSE_SIZE: u16 = 512;
pub const MAX_UNIVERSE_NUMBER: u16 = 63_999;
pub const MAX_FIXTURES: usize = 4096;
/// Furthest a fixture may be placed from the stage origin, in metres. The
/// viewer is not a CAD program; this only keeps a bad file from projecting to
/// infinity or losing precision.
pub const MAX_RIG_COORDINATE: f64 = 10_000.0;
pub const MAX_PRESETS: usize = 100_000;
pub const MAX_SEQUENCES: usize = 4096;
pub const MAX_CUES: usize = 65_536;
pub const MAX_EXECUTORS: usize = 4096;
pub const MAX_PAGES: usize = 64;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Show {
    pub format: String,
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub fixture_types: Vec<FixtureType>,
    #[serde(default)]
    pub universes: Vec<Universe>,
    #[serde(default)]
    pub fixtures: Vec<Fixture>,
    #[serde(default)]
    pub presets: Vec<Preset>,
    /// The separate multi-type Presets pool: each entry is its own preset
    /// that holds several feature pools.
    #[serde(default)]
    pub multi_presets: Vec<MultiPreset>,
    #[serde(default)]
    pub sequences: Vec<Sequence>,
    /// Named executor banks. Every show has at least one; page one is "Main"
    /// unless renamed.
    #[serde(default)]
    pub pages: Vec<Page>,
    #[serde(default)]
    pub executors: Vec<Executor>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub worlds: Vec<World>,
    #[serde(default)]
    pub filters: Vec<Filter>,
    #[serde(default)]
    pub effects: Vec<Effect>,
    #[serde(default)]
    pub timecodes: Vec<TimecodeShow>,
}

/// How a universe merges its local output with an incoming DMX frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MergeMode {
    /// Read and meter the input, but do not merge it.
    #[default]
    Off,
    /// Per slot, the higher of local and input wins.
    Htp,
    /// Per slot, the source that changed most recently wins.
    Ltp,
}

impl MergeMode {
    pub fn label(self) -> &'static str {
        match self {
            MergeMode::Off => "Off",
            MergeMode::Htp => "HTP",
            MergeMode::Ltp => "LTP",
        }
    }
}

/// Which source owns an LTP slot when both changed in the same frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum InputPriority {
    #[default]
    Local,
    Input,
}

impl InputPriority {
    pub fn label(self) -> &'static str {
        match self {
            InputPriority::Local => "Local",
            InputPriority::Input => "Input",
        }
    }
}

/// What happens to an input after its universe's timeout.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum LossPolicy {
    /// Keep the last input values indefinitely.
    #[default]
    Hold,
    /// Remove the input contribution at once.
    Zero,
    /// Scale the input to zero over this many seconds, then remove it.
    Fade(f64),
}

impl LossPolicy {
    pub fn label(self) -> String {
        match self {
            LossPolicy::Hold => "Hold".into(),
            LossPolicy::Zero => "Zero".into(),
            LossPolicy::Fade(seconds) => format!("Fade {seconds} s"),
        }
    }
}

fn default_input_timeout_ms() -> u64 {
    1_000
}

/// One raw input slot that fires a playback action on a rising edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputTrigger {
    /// 1-based DMX address in the incoming frame.
    pub address: u16,
    /// Fire when the slot reaches this value (1..=255).
    pub threshold: u8,
    /// Sequence to `Go` on the rising edge.
    pub sequence: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Universe {
    pub number: u16,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_universe_size")]
    pub size: u16,
    #[serde(default)]
    pub merge: MergeMode,
    #[serde(default)]
    pub priority: InputPriority,
    #[serde(default)]
    pub loss: LossPolicy,
    #[serde(default = "default_input_timeout_ms")]
    pub input_timeout_ms: u64,
    #[serde(default)]
    pub input_trigger: Option<InputTrigger>,
}

impl Default for Universe {
    fn default() -> Self {
        Self {
            number: 1,
            label: String::new(),
            size: MAX_UNIVERSE_SIZE,
            merge: MergeMode::Off,
            priority: InputPriority::Local,
            loss: LossPolicy::Hold,
            input_timeout_ms: default_input_timeout_ms(),
            input_trigger: None,
        }
    }
}

/// One named bank of executor assignments. Pages are labels and selections;
/// the executors themselves stay in one validated list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub number: u16,
    #[serde(default)]
    pub name: String,
}

impl Page {
    pub fn new(number: u16) -> Self {
        Self {
            number,
            name: if number == 1 {
                "Main".to_string()
            } else {
                format!("Page {number}")
            },
        }
    }
}

/// The axis a patch invert applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Pan,
    Tilt,
}

impl Axis {
    pub fn label(self) -> &'static str {
        match self {
            Axis::Pan => "Pan",
            Axis::Tilt => "Tilt",
        }
    }
}

/// Patch inverts, stored per fixture so they survive a save.
///
/// The DMX flags flip the bytes the renderer writes for that axis. The encoder
/// flags are kept with the patch for front ends that drive encoders; no window
/// drives one yet, so they have no output effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Invert {
    pub pan_dmx: bool,
    pub tilt_dmx: bool,
    pub pan_encoder: bool,
    pub tilt_encoder: bool,
}

impl Invert {
    /// True when every flag is off, so a show can leave the field out.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn dmx(self, axis: Axis) -> bool {
        match axis {
            Axis::Pan => self.pan_dmx,
            Axis::Tilt => self.tilt_dmx,
        }
    }

    pub fn encoder(self, axis: Axis) -> bool {
        match axis {
            Axis::Pan => self.pan_encoder,
            Axis::Tilt => self.tilt_encoder,
        }
    }

    pub fn set(&mut self, axis: Axis, encoder: bool, on: bool) {
        match (axis, encoder) {
            (Axis::Pan, false) => self.pan_dmx = on,
            (Axis::Tilt, false) => self.tilt_dmx = on,
            (Axis::Pan, true) => self.pan_encoder = on,
            (Axis::Tilt, true) => self.tilt_encoder = on,
        }
    }
}

/// A fixture's virtual placement on the stage, in metres.
///
/// The axes are the grandMA3 stage axes: +X is stage left, +Y is upstage and
/// +Z is height above the stage floor. The origin is the centre of the stage
/// floor, so a new fixture starts at `(0, 0, 0)`. Rotation is deliberately not
/// part of this item; a fixture's pan and tilt still aim its beam.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RigPosition {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl RigPosition {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub const fn is_default(&self) -> bool {
        self.x == 0.0 && self.y == 0.0 && self.z == 0.0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    pub number: u16,
    #[serde(default)]
    pub name: String,
    pub type_key: String,
    pub mode: String,
    pub universe: u16,
    pub address: u16,
    /// Virtual stage placement. Missing means the origin, so a v15 document
    /// opens with every fixture on the stage centre.
    #[serde(default, skip_serializing_if = "RigPosition::is_default")]
    pub position: RigPosition,
    /// Base look: attribute → normalised level. Missing attributes fall back to
    /// the profile's channel default, so an edited home only stores overrides.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub home: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Invert::is_default")]
    pub invert: Invert,
}

const fn default_universe_size() -> u16 {
    MAX_UNIVERSE_SIZE
}

impl Default for Show {
    fn default() -> Self {
        Self::new()
    }
}

impl Show {
    pub fn new() -> Self {
        Self {
            format: SHOW_FORMAT.to_string(),
            version: SHOW_VERSION,
            name: "Untitled Show".into(),
            fixture_types: Vec::new(),
            universes: vec![Universe {
                number: 1,
                label: "Universe 1".into(),
                size: MAX_UNIVERSE_SIZE,
                ..Universe::default()
            }],
            fixtures: Vec::new(),
            presets: Vec::new(),
            multi_presets: Vec::new(),
            sequences: Vec::new(),
            pages: vec![Page::new(1)],
            executors: Vec::new(),
            groups: Vec::new(),
            worlds: Vec::new(),
            filters: Vec::new(),
            effects: Vec::new(),
            timecodes: Vec::new(),
        }
    }

    pub fn fixture(&self, number: u16) -> Option<&Fixture> {
        self.fixture_index(number)
            .map(|index| &self.fixtures[index])
    }

    pub fn fixture_index(&self, number: u16) -> Option<usize> {
        self.fixtures
            .iter()
            .position(|fixture| fixture.number == number)
    }

    pub fn universe(&self, number: u16) -> Option<&Universe> {
        self.universes
            .iter()
            .find(|universe| universe.number == number)
    }

    pub fn universe_mut(&mut self, number: u16) -> Option<&mut Universe> {
        self.universes
            .iter_mut()
            .find(|universe| universe.number == number)
    }

    /// One preset in the separate multi-type Presets pool.
    pub fn multi_preset(&self, number: u16) -> Option<&MultiPreset> {
        self.multi_presets
            .iter()
            .find(|preset| preset.number == number)
    }

    pub fn preset(&self, feature: &str, number: u16) -> Option<&Preset> {
        self.presets.iter().find(|preset| {
            preset.number == number && preset.feature.eq_ignore_ascii_case(feature.trim())
        })
    }

    pub fn sequence(&self, number: u16) -> Option<&Sequence> {
        self.sequences
            .iter()
            .find(|sequence| sequence.number == number)
    }

    pub fn sequence_index(&self, number: u16) -> Option<usize> {
        self.sequences
            .iter()
            .position(|sequence| sequence.number == number)
    }

    pub fn executor(&self, page: u16, number: u16) -> Option<&Executor> {
        self.executors
            .iter()
            .find(|executor| executor.page == page && executor.number == number)
    }

    /// Every executor on one page, in document order. The engine keeps the
    /// list sorted by page and number; a hand-written document may not be.
    pub fn executors_on(&self, page: u16) -> impl Iterator<Item = &Executor> {
        self.executors
            .iter()
            .filter(move |executor| executor.page == page)
    }

    pub fn page(&self, number: u16) -> Option<&Page> {
        self.pages.iter().find(|page| page.number == number)
    }

    pub fn page_mut(&mut self, number: u16) -> Option<&mut Page> {
        self.pages.iter_mut().find(|page| page.number == number)
    }

    /// The page with this number, creating it with its default name if needed.
    pub fn page_or_insert(&mut self, number: u16) -> &mut Page {
        if self.page(number).is_none() {
            self.pages.push(Page::new(number));
            self.pages.sort_by_key(|page| page.number);
        }
        self.page_mut(number).expect("the page was just inserted")
    }

    pub fn group(&self, number: u16) -> Option<&Group> {
        self.groups.iter().find(|group| group.number == number)
    }

    pub fn world(&self, number: u16) -> Option<&World> {
        self.worlds.iter().find(|world| world.number == number)
    }

    pub fn filter(&self, number: u16) -> Option<&Filter> {
        self.filters.iter().find(|filter| filter.number == number)
    }

    pub fn effect(&self, number: u16) -> Option<&Effect> {
        self.effects.iter().find(|effect| effect.number == number)
    }

    pub fn timecode(&self, number: u16) -> Option<&TimecodeShow> {
        self.timecodes
            .iter()
            .find(|timecode| timecode.number == number)
    }

    pub fn find_type(&self, key: &str) -> Option<&FixtureType> {
        self.fixture_types
            .iter()
            .find(|fixture_type| fixture_type.key().eq_ignore_ascii_case(key.trim()))
    }

    /// A fixture's home level for one attribute: the stored override, else the
    /// channel's GDTF default, else zero.
    pub fn home_level(&self, fixture: &Fixture, attribute: &str) -> f64 {
        if let Some((_, level)) = fixture
            .home
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(attribute))
        {
            return *level;
        }
        let Ok((fixture_type, mode)) = self.mode_for(fixture) else {
            return 0.0;
        };
        if mode.channel_for(attribute).is_some() {
            if let Some((_, level)) = fixture_type
                .home
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(attribute))
            {
                return *level;
            }
        }
        mode.channel_for(attribute)
            .map(|channel| {
                if channel.default_raw == 0
                    && crate::fixture_type::is_additive_colour(&channel.attribute)
                {
                    1.0
                } else {
                    channel.level_from_raw(channel.default_raw)
                }
            })
            .unwrap_or(0.0)
    }

    /// Whether a home exists for this attribute, even when it is zero.
    pub fn has_home(&self, fixture: &Fixture, attribute: &str) -> bool {
        fixture
            .home
            .keys()
            .any(|name| name.eq_ignore_ascii_case(attribute))
            || self
                .mode_for(fixture)
                .map(|(_, mode)| mode.channel_for(attribute).is_some())
                .unwrap_or(false)
    }

    /// Resolve the fixture type and mode of a patched fixture.
    pub fn mode_for(&self, fixture: &Fixture) -> Result<(&FixtureType, &Mode), String> {
        let fixture_type = self
            .find_type(&fixture.type_key)
            .ok_or_else(|| format!("fixture type `{}` is not in the show", fixture.type_key))?;
        let mode = fixture_type.mode(&fixture.mode).ok_or_else(|| {
            format!(
                "mode `{}` is not in fixture type `{}`",
                fixture.mode,
                fixture_type.key()
            )
        })?;
        Ok((fixture_type, mode))
    }

    /// Every problem that would make this show unsafe to output or save.
    pub fn validate(&self) -> Vec<String> {
        let mut problems = Vec::new();

        if self.format != SHOW_FORMAT {
            problems.push(format!(
                "format is `{}`, expected `{SHOW_FORMAT}`",
                self.format
            ));
        }
        if self.version != SHOW_VERSION {
            problems.push(format!(
                "version is {}, this build reads and writes {SHOW_VERSION}",
                self.version
            ));
        }
        if self.name.trim().is_empty() {
            problems.push("show name is empty".into());
        }
        if self.fixture_types.len() > MAX_SHOW_TYPES {
            problems.push(format!(
                "{} fixture types, the limit is {MAX_SHOW_TYPES}",
                self.fixture_types.len()
            ));
        }

        let mut universe_numbers = BTreeSet::new();
        let mut universe_sizes = BTreeMap::new();
        for universe in &self.universes {
            if universe.number == 0 || universe.number > MAX_UNIVERSE_NUMBER {
                problems.push(format!(
                    "universe {}: number must be 1..={MAX_UNIVERSE_NUMBER}",
                    universe.number
                ));
            }
            if universe.size == 0 || universe.size > MAX_UNIVERSE_SIZE {
                problems.push(format!(
                    "universe {}: size {} must be 1..={MAX_UNIVERSE_SIZE}",
                    universe.number, universe.size
                ));
            }
            if !universe_numbers.insert(universe.number) {
                problems.push(format!("universe {}: defined twice", universe.number));
            }
            universe_sizes.insert(universe.number, universe.size);
            if universe.input_timeout_ms == 0 || universe.input_timeout_ms > 60_000 {
                problems.push(format!(
                    "universe {}: input timeout must be 1..=60000 ms",
                    universe.number
                ));
            }
            if let LossPolicy::Fade(seconds) = universe.loss {
                if !seconds.is_finite() || !(0.0..=60.0).contains(&seconds) {
                    problems.push(format!(
                        "universe {}: input fade must be 0..=60 seconds",
                        universe.number
                    ));
                }
            }
            if let Some(trigger) = universe.input_trigger {
                if !(1..=MAX_UNIVERSE_SIZE).contains(&trigger.address) {
                    problems.push(format!(
                        "universe {}: trigger address {} must be 1..={MAX_UNIVERSE_SIZE}",
                        universe.number, trigger.address
                    ));
                }
                if trigger.threshold == 0 {
                    problems.push(format!(
                        "universe {}: trigger threshold must be 1..=255",
                        universe.number
                    ));
                }
                if self.sequence(trigger.sequence).is_none() {
                    problems.push(format!(
                        "universe {}: trigger targets sequence {}, which does not exist",
                        universe.number, trigger.sequence
                    ));
                }
            }
        }

        let mut type_keys = BTreeSet::new();
        for fixture_type in &self.fixture_types {
            let key = fixture_type.key();
            if key.is_empty() {
                problems.push("fixture type with empty manufacturer and name".into());
            }
            if !type_keys.insert(key.to_ascii_lowercase()) {
                problems.push(format!("fixture type `{key}`: defined twice"));
            }
            if fixture_type.modes.is_empty() {
                problems.push(format!("fixture type `{key}`: no DMX modes"));
            }
            if let Err(error) = fixture_type.optics.validate() {
                problems.push(format!("fixture type `{key}`: {error}"));
            }
            for (attribute, level) in &fixture_type.home {
                if fixture_type.attribute(attribute).is_none() {
                    problems.push(format!(
                        "fixture type `{key}`: home for undeclared attribute `{attribute}`"
                    ));
                }
                if !level.is_finite() || !(0.0..=1.0).contains(level) {
                    problems.push(format!(
                        "fixture type `{key}`: home `{attribute}` is {level}, expected 0..=1"
                    ));
                }
            }
            let mut mode_names = BTreeSet::new();
            for mode in &fixture_type.modes {
                if mode.name.trim().is_empty() {
                    problems.push(format!("fixture type `{key}`: mode without a name"));
                }
                if !mode_names.insert(mode.name.to_ascii_lowercase()) {
                    problems.push(format!(
                        "fixture type `{key}`: mode `{}` defined twice",
                        mode.name
                    ));
                }
                if mode.channels.is_empty() {
                    problems.push(format!(
                        "fixture type `{key}`, mode `{}`: no DMX channels",
                        mode.name
                    ));
                }
                // Every slot a mode writes — coarse or fine — is owned by
                // exactly one channel. A collision is a broken profile, so it
                // is rejected at load rather than silently overwriting a byte.
                let mut slots: BTreeMap<u16, &str> = BTreeMap::new();
                for channel in &mode.channels {
                    if channel.offset == 0 || channel.offset > MAX_UNIVERSE_SIZE {
                        problems.push(format!(
                            "fixture type `{key}`, mode `{}`: channel offset {} out of range",
                            mode.name, channel.offset
                        ));
                    }
                    if let Some(fine) = channel.fine_offset {
                        if fine == 0 || fine > MAX_UNIVERSE_SIZE {
                            problems.push(format!(
                                "fixture type `{key}`, mode `{}`: fine offset {fine} out of range",
                                mode.name
                            ));
                        }
                        if fine == channel.offset {
                            problems.push(format!(
                                "fixture type `{key}`, mode `{}`: `{}` uses slot {} as both coarse and fine",
                                mode.name, channel.attribute, fine
                            ));
                        }
                    }
                    let fine = channel.fine_offset.filter(|fine| *fine != channel.offset);
                    for slot in std::iter::once(channel.offset).chain(fine) {
                        if let Some(other) = slots.insert(slot, &channel.attribute) {
                            problems.push(format!(
                                "fixture type `{key}`, mode `{}`: slot {slot} used by `{other}` and `{}`",
                                mode.name, channel.attribute
                            ));
                        }
                    }
                    if channel.attribute.trim().is_empty() {
                        problems.push(format!(
                            "fixture type `{key}`, mode `{}`: channel without an attribute",
                            mode.name
                        ));
                    }
                    for function in &channel.functions {
                        if function.dmx_to < function.dmx_from {
                            problems.push(format!(
                                "fixture type `{key}`, mode `{}`: function `{}` has DMX {}..{}",
                                mode.name, function.name, function.dmx_from, function.dmx_to
                            ));
                        }
                        if !function.physical_from.is_finite() || !function.physical_to.is_finite()
                        {
                            problems.push(format!(
                                "fixture type `{key}`, mode `{}`: function `{}` has a non-finite physical range",
                                mode.name, function.name
                            ));
                        }
                        if let Some(gobo) = &function.gobo {
                            if !crate::fixture_type::is_gobo_pattern(gobo) {
                                problems.push(format!(
                                    "fixture type `{key}`, mode `{}`: function `{}` has unknown gobo `{gobo}`",
                                    mode.name, function.name
                                ));
                            }
                        }
                    }
                }
            }
        }

        if self.fixtures.len() > MAX_FIXTURES {
            problems.push(format!(
                "{} fixtures patched, the limit is {MAX_FIXTURES}",
                self.fixtures.len()
            ));
        }

        let mut fixture_numbers = BTreeSet::new();
        let mut ranges: Vec<(u16, PatchRange)> = Vec::new();
        for fixture in &self.fixtures {
            if fixture.number == 0 {
                problems.push("fixture number 0 is not allowed".into());
            }
            if !fixture_numbers.insert(fixture.number) {
                problems.push(format!("fixture {}: number used twice", fixture.number));
            }
            for (attribute, level) in &fixture.home {
                if attribute.trim().is_empty() {
                    problems.push(format!(
                        "fixture {}: home value without an attribute",
                        fixture.number
                    ));
                }
                if !level.is_finite() || !(0.0..=1.0).contains(level) {
                    problems.push(format!(
                        "fixture {}: home `{attribute}` is {level}, expected 0..=1",
                        fixture.number
                    ));
                }
            }
            let position = fixture.position;
            if !position.x.is_finite() || !position.y.is_finite() || !position.z.is_finite() {
                problems.push(format!(
                    "fixture {}: position must be finite",
                    fixture.number
                ));
            } else if position.x.abs() > MAX_RIG_COORDINATE
                || position.y.abs() > MAX_RIG_COORDINATE
                || position.z.abs() > MAX_RIG_COORDINATE
            {
                problems.push(format!(
                    "fixture {}: position ({}, {}, {}) is outside -{MAX_RIG_COORDINATE}..{MAX_RIG_COORDINATE}",
                    fixture.number, position.x, position.y, position.z
                ));
            }
            let Some(&universe_size) = universe_sizes.get(&fixture.universe) else {
                problems.push(format!(
                    "fixture {}: universe {} is not defined",
                    fixture.number, fixture.universe
                ));
                continue;
            };
            let Some(fixture_type) = self.find_type(&fixture.type_key) else {
                problems.push(format!(
                    "fixture {}: fixture type `{}` is not in the show",
                    fixture.number, fixture.type_key
                ));
                continue;
            };
            let Some(mode) = fixture_type.mode(&fixture.mode) else {
                problems.push(format!(
                    "fixture {}: mode `{}` is not in fixture type `{}`",
                    fixture.number,
                    fixture.mode,
                    fixture_type.key()
                ));
                continue;
            };
            let Some(range) = PatchRange::new(fixture.universe, fixture.address, mode.footprint())
            else {
                problems.push(format!(
                    "fixture {}: invalid patch address {}",
                    fixture.number, fixture.address
                ));
                continue;
            };
            if !range.fits(universe_size) {
                problems.push(format!(
                    "fixture {}: {} channels at {}.{:03} overrun universe {} ({} slots)",
                    fixture.number,
                    range.footprint(),
                    fixture.universe,
                    fixture.address,
                    fixture.universe,
                    universe_size
                ));
            }
            ranges.push((fixture.number, range));
        }

        for (first, second) in patch::conflicts(&ranges) {
            problems.push(format!(
                "fixtures {first} and {second}: overlapping DMX addresses"
            ));
        }

        self.validate_presets(&mut problems);
        self.validate_sequences(&mut problems);
        self.validate_pages(&mut problems);
        self.validate_executors(&mut problems);
        self.validate_groups(&mut problems);
        self.validate_worlds(&mut problems);
        self.validate_filters(&mut problems);
        self.validate_effects(&mut problems);
        self.validate_timecodes(&mut problems);

        problems
    }

    fn validate_presets(&self, problems: &mut Vec<String>) {
        if self.presets.len() > MAX_PRESETS {
            problems.push(format!(
                "{} presets, the limit is {MAX_PRESETS}",
                self.presets.len()
            ));
        }
        if self.multi_presets.len() > MAX_PRESETS {
            problems.push(format!(
                "{} Presets-pool presets, the limit is {MAX_PRESETS}",
                self.multi_presets.len()
            ));
        }
        let mut pool_numbers = BTreeSet::new();
        for preset in &self.multi_presets {
            if preset.number == 0 {
                problems.push(format!(
                    "Presets pool: preset number 0 ({})",
                    preset.display_name()
                ));
            }
            if !pool_numbers.insert(preset.number) {
                problems.push(format!(
                    "Presets pool preset {}: defined twice",
                    preset.number
                ));
            }
            if preset.pools.is_empty() {
                problems.push(format!(
                    "Presets pool preset {}: no feature pools",
                    preset.number
                ));
            }
            for (feature, values) in &preset.pools {
                if feature.trim().is_empty() {
                    problems.push(format!(
                        "Presets pool preset {}: feature pool is empty",
                        preset.number
                    ));
                }
                if values.is_empty() {
                    problems.push(format!(
                        "Presets pool preset {}, pool `{feature}`: no values",
                        preset.number
                    ));
                }
                for (type_key, values) in values {
                    if self.find_type(type_key).is_none() {
                        problems.push(format!(
                            "Presets pool preset {}: fixture type `{type_key}` is not in the show",
                            preset.number
                        ));
                    }
                    if values.is_empty() {
                        problems.push(format!(
                            "Presets pool preset {}, pool `{feature}`, type `{type_key}`: no values",
                            preset.number
                        ));
                    }
                    for (attribute, level) in values {
                        if attribute.trim().is_empty() {
                            problems.push(format!(
                                "Presets pool preset {}: value without an attribute",
                                preset.number
                            ));
                        }
                        if !level.is_finite() || !(0.0..=1.0).contains(level) {
                            problems.push(format!(
                                "Presets pool preset {}, attribute `{attribute}`: level {level} is outside 0..=1",
                                preset.number
                            ));
                        }
                    }
                }
            }
        }
        let mut keys = BTreeSet::new();
        for preset in &self.presets {
            if preset.feature.trim().is_empty() {
                problems.push(format!("preset {}: feature pool is empty", preset.number));
            }
            if preset.number == 0 {
                problems.push(format!(
                    "preset {} ({}): number 0 is not allowed",
                    preset.label(),
                    preset.feature
                ));
            }
            if !keys.insert((preset.feature.to_ascii_lowercase(), preset.number)) {
                problems.push(format!("preset {}: defined twice", preset.label()));
            }
            for (type_key, values) in &preset.values {
                if self.find_type(type_key).is_none() {
                    problems.push(format!(
                        "preset {}: fixture type `{type_key}` is not in the show",
                        preset.label()
                    ));
                }
                if values.is_empty() {
                    problems.push(format!(
                        "preset {}, type `{type_key}`: no values",
                        preset.label()
                    ));
                }
                for (attribute, level) in values {
                    if attribute.trim().is_empty() {
                        problems.push(format!(
                            "preset {}: value without an attribute",
                            preset.label()
                        ));
                    }
                    if !level.is_finite() || !(0.0..=1.0).contains(level) {
                        problems.push(format!(
                            "preset {}, attribute `{attribute}`: level {level} is outside 0..=1",
                            preset.label()
                        ));
                    }
                }
            }
        }
    }

    fn validate_sequences(&self, problems: &mut Vec<String>) {
        if self.sequences.len() > MAX_SEQUENCES {
            problems.push(format!(
                "{} sequences, the limit is {MAX_SEQUENCES}",
                self.sequences.len()
            ));
        }
        let mut numbers = BTreeSet::new();
        for sequence in &self.sequences {
            if sequence.number == 0 {
                problems.push("sequence number 0 is not allowed".into());
            }
            if !numbers.insert(sequence.number) {
                problems.push(format!("sequence {}: number used twice", sequence.number));
            }
            if sequence.cues.len() > MAX_CUES {
                problems.push(format!(
                    "sequence {}: {} cues, the limit is {MAX_CUES}",
                    sequence.number,
                    sequence.cues.len()
                ));
            }
            // The state a cue leaves behind, so a shield can be checked against
            // the attributes the cue actually has. Kept in step with
            // `Sequence::rebase`, which is what makes a stored shield hold.
            let mut state = Levels::new();
            for cue in &sequence.cues {
                let label = format_cue_number(cue.number);
                if !cue.number.is_finite() || !(0.0..=MAX_CUE_NUMBER).contains(&cue.number) {
                    problems.push(format!(
                        "sequence {}: cue number {label} is outside 0..={MAX_CUE_NUMBER}",
                        sequence.number
                    ));
                }
                for (name, value) in [
                    ("fade", cue.fade),
                    ("delay", cue.delay),
                    ("trigger time", cue.trigger_time),
                    ("stagger", cue.stagger),
                ] {
                    if !value.is_finite() || !(0.0..=MAX_TIME).contains(&value) {
                        problems.push(format!(
                            "sequence {} cue {label}: {name} {value} is outside 0..={MAX_TIME} seconds",
                            sequence.number
                        ));
                    }
                }
                for (fixture, attributes) in cue.levels.fixtures() {
                    for (attribute, level) in attributes {
                        if attribute.trim().is_empty() {
                            problems.push(format!(
                                "sequence {} cue {label}: value without an attribute",
                                sequence.number
                            ));
                        }
                        if !level.is_finite() || !(0.0..=1.0).contains(level) {
                            problems.push(format!(
                                "sequence {} cue {label}: fixture {fixture} `{attribute}` is {level}, expected 0..=1",
                                sequence.number
                            ));
                        }
                    }
                }
                for (attribute, timing) in &cue.timing {
                    if attribute.trim().is_empty() {
                        problems.push(format!(
                            "sequence {} cue {label}: timing without an attribute",
                            sequence.number
                        ));
                    }
                    for (name, value) in [("fade", timing.fade), ("delay", timing.delay)] {
                        if let Some(value) = value {
                            if !value.is_finite() || !(0.0..=MAX_TIME).contains(&value) {
                                problems.push(format!(
                                    "sequence {} cue {label}: `{attribute}` timing {name} {value} is outside 0..={MAX_TIME} seconds",
                                    sequence.number
                                ));
                            }
                        }
                    }
                }
                // A cue with values can only time attributes its own fixture
                // modes have, so a typo is caught at save rather than silently
                // never applying. A cue with no values may carry any timing; it
                // takes effect the next time that attribute appears.
                let mut types = Vec::new();
                for (fixture, _) in cue.levels.fixtures() {
                    if let Some(fixture) = self.fixture(fixture) {
                        if let Ok((fixture_type, _)) = self.mode_for(fixture) {
                            types.push(fixture_type);
                        }
                    }
                }
                for attribute in cue.timing.keys() {
                    if !types.is_empty()
                        && !types
                            .iter()
                            .any(|fixture_type| fixture_type.attribute(attribute).is_some())
                    {
                        problems.push(format!(
                            "sequence {} cue {label}: `{attribute}` is not an attribute of the cue's fixtures",
                            sequence.number
                        ));
                    }
                }

                // Blocked cues store the whole state; tracking cues store a
                // delta. A shield is an assertion, so its attribute must exist
                // in the state the cue leaves behind; rebase applies the level
                // to every fixture that has it.
                let mut absolute = if cue.blocked {
                    cue.levels.clone()
                } else {
                    let mut absolute = state.clone();
                    absolute.overlay(&cue.levels);
                    absolute
                };
                let mut shield_names = BTreeSet::new();
                for (attribute, level) in &cue.shield {
                    if attribute.trim().is_empty() {
                        problems.push(format!(
                            "sequence {} cue {label}: shield without an attribute",
                            sequence.number
                        ));
                    }
                    if !shield_names.insert(attribute.trim().to_ascii_lowercase()) {
                        problems.push(format!(
                            "sequence {} cue {label}: shield `{attribute}` is listed twice",
                            sequence.number
                        ));
                    }
                    if !level.is_finite() || !(0.0..=1.0).contains(level) {
                        problems.push(format!(
                            "sequence {} cue {label}: shield `{attribute}` is {level}, expected 0..=1",
                            sequence.number
                        ));
                    }
                    let known = absolute.fixtures().any(|(_, attributes)| {
                        attributes
                            .keys()
                            .any(|name| name.eq_ignore_ascii_case(attribute))
                    });
                    if !known {
                        problems.push(format!(
                            "sequence {} cue {label}: shield `{attribute}` is not an attribute of the cue's fixtures",
                            sequence.number
                        ));
                    }
                }
                for (attribute, level) in &cue.shield {
                    let fixtures: Vec<u16> = absolute
                        .fixtures()
                        .filter(|(_, attributes)| {
                            attributes
                                .keys()
                                .any(|name| name.eq_ignore_ascii_case(attribute))
                        })
                        .map(|(number, _)| number)
                        .collect();
                    for fixture in fixtures {
                        absolute.set(fixture, attribute, *level);
                    }
                }
                state = absolute;
            }
            // Playback advances through the list in order, so a cue that is out
            // of order or repeated is rejected here, not discovered mid-show.
            // Cues are sorted, which makes this an O(n) adjacent check.
            for pair in sequence.cues.windows(2) {
                let (previous, next) = (&pair[0], &pair[1]);
                if (next.number - previous.number).abs() < 1e-9 {
                    problems.push(format!(
                        "sequence {}: cue {} is defined twice",
                        sequence.number,
                        format_cue_number(next.number)
                    ));
                } else if next.number < previous.number {
                    problems.push(format!(
                        "sequence {}: cue {} comes after cue {} and is not in ascending order",
                        sequence.number,
                        format_cue_number(next.number),
                        format_cue_number(previous.number)
                    ));
                }
            }
        }
    }

    fn validate_pages(&self, problems: &mut Vec<String>) {
        if self.pages.is_empty() {
            problems.push("the show has no executor pages".into());
        }
        if self.pages.len() > MAX_PAGES {
            problems.push(format!(
                "{} executor pages, the limit is {MAX_PAGES}",
                self.pages.len()
            ));
        }
        let mut numbers = BTreeSet::new();
        for page in &self.pages {
            if page.number == 0 {
                problems.push("page number 0 is not allowed".into());
            }
            if page.name.trim().is_empty() {
                problems.push(format!("page {}: name is empty", page.number));
            }
            if !numbers.insert(page.number) {
                problems.push(format!("page {}: number used twice", page.number));
            }
        }
    }

    fn validate_executors(&self, problems: &mut Vec<String>) {
        if self.executors.len() > MAX_EXECUTORS {
            problems.push(format!(
                "{} executors, the limit is {MAX_EXECUTORS}",
                self.executors.len()
            ));
        }
        let mut numbers = BTreeSet::new();
        for executor in &self.executors {
            if executor.number == 0 {
                problems.push("executor number 0 is not allowed".into());
            }
            if self.page(executor.page).is_none() {
                problems.push(format!(
                    "executor {}: page {} is not in the show",
                    executor.number, executor.page
                ));
            }
            if !numbers.insert((executor.page, executor.number)) {
                problems.push(format!(
                    "executor {} on page {}: number used twice",
                    executor.number, executor.page
                ));
            }
            if self.sequence(executor.sequence).is_none() {
                problems.push(format!(
                    "executor {}: sequence {} is not in the show",
                    executor.number, executor.sequence
                ));
            }
        }
    }

    fn validate_groups(&self, problems: &mut Vec<String>) {
        if self.groups.len() > MAX_POOL_OBJECTS {
            problems.push(format!(
                "{} groups, the limit is {MAX_POOL_OBJECTS}",
                self.groups.len()
            ));
        }
        let mut numbers = BTreeSet::new();
        for group in &self.groups {
            if group.number == 0 {
                problems.push("group number 0 is not allowed".into());
            }
            if !numbers.insert(group.number) {
                problems.push(format!("group {}: number used twice", group.number));
            }
            if group.fixtures.len() > MAX_GROUP_FIXTURES {
                problems.push(format!(
                    "group {}: {} fixtures, the limit is {MAX_GROUP_FIXTURES}",
                    group.number,
                    group.fixtures.len()
                ));
            }
            let mut members = BTreeSet::new();
            for fixture in &group.fixtures {
                if *fixture == 0 {
                    problems.push(format!("group {}: fixture 0 is not allowed", group.number));
                }
                if !members.insert(*fixture) {
                    problems.push(format!(
                        "group {}: fixture {fixture} is listed twice",
                        group.number
                    ));
                }
            }
        }
    }

    fn validate_worlds(&self, problems: &mut Vec<String>) {
        if self.worlds.len() > MAX_POOL_OBJECTS {
            problems.push(format!(
                "{} worlds, the limit is {MAX_POOL_OBJECTS}",
                self.worlds.len()
            ));
        }
        let mut numbers = BTreeSet::new();
        for world in &self.worlds {
            if world.number == 0 {
                problems.push("world number 0 is not allowed".into());
            }
            if !numbers.insert(world.number) {
                problems.push(format!("world {}: number used twice", world.number));
            }
            if world.fixtures.is_empty() {
                problems.push(format!("world {}: no fixtures", world.number));
            }
            if world.fixtures.len() > MAX_GROUP_FIXTURES {
                problems.push(format!(
                    "world {}: {} fixtures, the limit is {MAX_GROUP_FIXTURES}",
                    world.number,
                    world.fixtures.len()
                ));
            }
            if world.fixtures.contains(&0) {
                problems.push(format!("world {}: fixture 0 is not allowed", world.number));
            }
        }
    }

    fn validate_filters(&self, problems: &mut Vec<String>) {
        if self.filters.len() > MAX_POOL_OBJECTS {
            problems.push(format!(
                "{} filters, the limit is {MAX_POOL_OBJECTS}",
                self.filters.len()
            ));
        }
        let mut numbers = BTreeSet::new();
        for filter in &self.filters {
            if filter.number == 0 {
                problems.push("filter number 0 is not allowed".into());
            }
            if !numbers.insert(filter.number) {
                problems.push(format!("filter {}: number used twice", filter.number));
            }
            if filter.features.is_empty() {
                problems.push(format!("filter {}: no features", filter.number));
            }
            let mut features = BTreeSet::new();
            for feature in &filter.features {
                if feature.trim().is_empty() {
                    problems.push(format!("filter {}: empty feature name", filter.number));
                }
                if !features.insert(feature.trim().to_ascii_lowercase()) {
                    problems.push(format!(
                        "filter {}: feature `{feature}` is listed twice",
                        filter.number
                    ));
                }
            }
        }
    }

    fn validate_effects(&self, problems: &mut Vec<String>) {
        if self.effects.len() > MAX_EFFECTS {
            problems.push(format!(
                "{} effects, the limit is {MAX_EFFECTS}",
                self.effects.len()
            ));
        }
        let mut numbers = BTreeSet::new();
        for effect in &self.effects {
            if effect.number == 0 {
                problems.push("effect number 0 is not allowed".into());
            }
            if !numbers.insert(effect.number) {
                problems.push(format!("effect {}: number used twice", effect.number));
            }
            if effect.targets.is_empty() {
                problems.push(format!("effect {}: no targets", effect.number));
            }
            let mut attributes = BTreeSet::new();
            for target in &effect.targets {
                if target.attribute.trim().is_empty() {
                    problems.push(format!(
                        "effect {}: a target has no attribute",
                        effect.number
                    ));
                }
                if !attributes.insert(target.attribute.to_ascii_lowercase()) {
                    problems.push(format!(
                        "effect {}: target `{}` listed twice",
                        effect.number, target.attribute
                    ));
                }
                if !target.size.is_finite() || !(0.0..=1.0).contains(&target.size) {
                    problems.push(format!(
                        "effect {}: target `{}` size {} is outside 0..=1",
                        effect.number, target.attribute, target.size
                    ));
                }
                if !target.phase.is_finite() || !(0.0..=MAX_SPREAD_DEGREES).contains(&target.phase)
                {
                    problems.push(format!(
                        "effect {}: target `{}` phase {} is outside 0..={MAX_SPREAD_DEGREES} degrees",
                        effect.number, target.attribute, target.phase
                    ));
                }
            }
            if !effect.rate_hz.is_finite() || effect.rate_hz <= 0.0 || effect.rate_hz > MAX_RATE_HZ
            {
                problems.push(format!(
                    "effect {}: rate {} Hz is outside 0..={MAX_RATE_HZ}",
                    effect.number, effect.rate_hz
                ));
            }
            if let Some(tempo) = &effect.tempo {
                if !tempo.bpm.is_finite()
                    || !(crate::effect::MIN_BPM..=crate::effect::MAX_BPM).contains(&tempo.bpm)
                {
                    problems.push(format!(
                        "effect {}: tempo {} BPM is outside {}..={} BPM",
                        effect.number,
                        tempo.bpm,
                        crate::effect::MIN_BPM,
                        crate::effect::MAX_BPM
                    ));
                }
            }
            if !effect.spread.is_finite() || !(0.0..=MAX_SPREAD_DEGREES).contains(&effect.spread) {
                problems.push(format!(
                    "effect {}: spread {} is outside 0..={MAX_SPREAD_DEGREES} degrees",
                    effect.number, effect.spread
                ));
            }
        }
    }

    fn validate_timecodes(&self, problems: &mut Vec<String>) {
        if self.timecodes.len() > MAX_TIMECODES {
            problems.push(format!(
                "{} timecode shows, the limit is {MAX_TIMECODES}",
                self.timecodes.len()
            ));
        }
        let mut numbers = BTreeSet::new();
        for timecode in &self.timecodes {
            if timecode.number == 0 {
                problems.push("timecode number 0 is not allowed".into());
            }
            if !numbers.insert(timecode.number) {
                problems.push(format!("timecode {}: number used twice", timecode.number));
            }
            if !(MIN_FPS..=MAX_FPS).contains(&timecode.fps) {
                problems.push(format!(
                    "timecode {}: {} fps is outside {MIN_FPS}..={MAX_FPS}",
                    timecode.number, timecode.fps
                ));
            }
            if let TimecodeSource::Mtc { port } = &timecode.source {
                if port.trim().is_empty() {
                    problems.push(format!(
                        "timecode {}: MTC source has no serial port",
                        timecode.number
                    ));
                }
            }
            if timecode.tracks.len() > MAX_TIMECODE_TRACKS {
                problems.push(format!(
                    "timecode {}: {} tracks, the limit is {MAX_TIMECODE_TRACKS}",
                    timecode.number,
                    timecode.tracks.len()
                ));
            }
            if timecode.event_count() > MAX_TIMECODE_EVENTS {
                problems.push(format!(
                    "timecode {}: {} events, the limit is {MAX_TIMECODE_EVENTS}",
                    timecode.number,
                    timecode.event_count()
                ));
            }
            let fps = timecode.frame_rate();
            let mut track_numbers = BTreeSet::new();
            for track in &timecode.tracks {
                if track.number == 0 {
                    problems.push(format!(
                        "timecode {}: track number 0 is not allowed",
                        timecode.number
                    ));
                }
                if !track_numbers.insert(track.number) {
                    problems.push(format!(
                        "timecode {}: track {} is listed twice",
                        timecode.number, track.number
                    ));
                }
                let mut seen = BTreeSet::new();
                let mut previous = None;
                for event in &track.events {
                    let frames = match timecode::parse(&event.at, fps) {
                        Ok(frames) => frames,
                        Err(error) => {
                            problems.push(format!(
                                "timecode {} track {}: {error}",
                                timecode.number, track.number
                            ));
                            continue;
                        }
                    };
                    if !seen.insert(frames) {
                        problems.push(format!(
                            "timecode {} track {}: two events at {}",
                            timecode.number, track.number, event.at
                        ));
                    }
                    if let Some(previous) = previous {
                        if frames < previous {
                            problems.push(format!(
                                "timecode {} track {}: event {} is not in ascending order",
                                timecode.number, track.number, event.at
                            ));
                        }
                    }
                    previous = Some(frames);
                    match &event.action {
                        Action::Cue { sequence, cue } => match self.sequence(*sequence) {
                            None => problems.push(format!(
                                "timecode {} track {}: event {} references sequence {} which is not in the show",
                                timecode.number, track.number, event.at, sequence
                            )),
                            Some(sequence) => {
                                if sequence.cue_index(*cue).is_none() {
                                    problems.push(format!(
                                        "timecode {} track {}: event {} references cue {} which sequence {} does not have",
                                        timecode.number,
                                        track.number,
                                        event.at,
                                        format_cue_number(*cue),
                                        sequence.number
                                    ));
                                }
                            }
                        },
                        Action::Effect {
                            effect,
                            fixtures,
                            ..
                        } => {
                            if self.effect(*effect).is_none() {
                                problems.push(format!(
                                    "timecode {} track {}: event {} references effect {} which is not in the show",
                                    timecode.number, track.number, event.at, effect
                                ));
                            }
                            if let Some(fixtures) = fixtures {
                                if fixtures.is_empty() {
                                    problems.push(format!(
                                        "timecode {} track {}: event {} names no fixtures",
                                        timecode.number, track.number, event.at
                                    ));
                                }
                                for fixture in fixtures {
                                    if self.fixture(*fixture).is_none() {
                                        problems.push(format!(
                                            "timecode {} track {}: event {} names fixture {} which is not patched",
                                            timecode.number, track.number, event.at, fixture
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            for marker in &timecode.markers {
                if let Err(error) = timecode::parse(&marker.at, fps) {
                    problems.push(format!("timecode {}: marker {error}", timecode.number));
                }
                if marker.name.trim().is_empty() {
                    problems.push(format!(
                        "timecode {}: marker at {} has no name",
                        timecode.number, marker.at
                    ));
                }
            }
        }
    }

    /// Write the show atomically: full document first, then rename over the target.
    pub fn save(&self, path: &Path) -> Result<(), ShowError> {
        let problems = self.validate();
        if !problems.is_empty() {
            return Err(ShowError::Invalid {
                path: path.to_path_buf(),
                problems,
            });
        }
        let json = serde_json::to_string_pretty(self).map_err(|source| ShowError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
        crate::store::write_atomic(path, json.as_bytes()).map_err(|source| ShowError::Io {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Read and validate a show. A failed load never leaves a half-built show.
    pub fn load(path: &Path) -> Result<Show, ShowError> {
        Self::load_with_report(path).map(|(show, _)| show)
    }

    /// Read a show, also returning anything the reader upgraded.
    ///
    /// The report exists because some old fields belong to somebody else now: a
    /// v4 programmer and its master positions move to the desk, and the loader
    /// hands them over rather than keeping dead fields in the document.
    pub fn load_with_report(path: &Path) -> Result<(Show, LoadReport), ShowError> {
        // Refuse a runaway document before serde allocates for it. `metadata`
        // is a stat, so a 10 GiB file costs one syscall, not 10 GiB of memory.
        let size = fs::metadata(path)
            .map_err(|source| ShowError::Io {
                path: path.to_path_buf(),
                source,
            })?
            .len();
        if size > MAX_SHOW_BYTES {
            return Err(ShowError::TooLarge {
                path: path.to_path_buf(),
                size,
                limit: MAX_SHOW_BYTES,
            });
        }
        // Read through `take` as well as checking the metadata: a file that
        // grows between the stat and the read must not allocate past the limit.
        let mut text = String::new();
        fs::File::open(path)
            .and_then(|file| {
                file.take(MAX_SHOW_BYTES + 1)
                    .read_to_string(&mut text)
                    .map(|_| ())
            })
            .map_err(|source| ShowError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        if text.len() as u64 > MAX_SHOW_BYTES {
            return Err(ShowError::TooLarge {
                path: path.to_path_buf(),
                size: text.len() as u64,
                limit: MAX_SHOW_BYTES,
            });
        }
        Self::parse_text(&text, path)
    }

    /// Parse a show document already in memory, validating it like a file.
    fn parse_text(text: &str, path: &Path) -> Result<(Show, LoadReport), ShowError> {
        let mut value: serde_json::Value =
            serde_json::from_str(text).map_err(|source| ShowError::Parse {
                path: path.to_path_buf(),
                source,
            })?;

        let format = value
            .get("format")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_string();
        if format != SHOW_FORMAT {
            return Err(ShowError::WrongFormat {
                path: path.to_path_buf(),
                found: format,
            });
        }
        let version = value
            .get("version")
            .and_then(|value| value.as_u64())
            .unwrap_or_default() as u32;
        if !READABLE_VERSIONS.contains(&version) {
            return Err(ShowError::UnsupportedVersion {
                path: path.to_path_buf(),
                found: version,
                supported: SHOW_VERSION,
            });
        }

        let mut report = upgrade(&mut value, version, path)?;
        let mut show: Show = serde_json::from_value(value).map_err(|source| ShowError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
        // Older versions lack the newer sections. Everything defaults (empty
        // pools, no timecode), so the document is upgraded in place on read and
        // saved as the current version.
        if version < 18 {
            for fixture_type in &mut show.fixture_types {
                fixture_type.upgrade_legacy_builtin();
            }
        }
        show.version = SHOW_VERSION;
        let problems = show.validate();
        if !problems.is_empty() {
            return Err(ShowError::Invalid {
                path: path.to_path_buf(),
                problems,
            });
        }
        if version < 8 {
            if let Some(warning) = home_upgrade_warning(&show) {
                report.warnings.push(warning);
            }
        }
        Ok((show, report))
    }
}

/// A show document can come from a file, a journal line or a test. Parsing it
/// through the same validator as [`Show::load`] is what makes a property test
/// meaningful: anything that parses is a document the desk could open.
impl std::str::FromStr for Show {
    type Err = ShowError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse_text(text, Path::new("<memory>")).map(|(show, _)| show)
    }
}

/// The v8 upgrade note: the base look now comes from the profiles, so say which
/// fixtures move before the operator sees them move.
fn home_upgrade_warning(show: &Show) -> Option<String> {
    let mut moved = Vec::new();
    for fixture in &show.fixtures {
        let Ok((_, mode)) = show.mode_for(fixture) else {
            continue;
        };
        if let Some((channel, level)) = mode.channels.iter().find_map(|channel| {
            let level = show.home_level(fixture, &channel.attribute);
            (level > 0.0).then_some((channel, level))
        }) {
            moved.push(format!(
                "fixture {}: {} {}%",
                fixture.number,
                channel.attribute,
                (level * 100.0).round() as i64
            ));
        }
    }
    if moved.is_empty() {
        return None;
    }
    let examples = moved.join("; ");
    Some(format!(
        "Home seeded from profiles: {} {} a non-zero default ({examples})",
        moved.len(),
        if moved.len() == 1 {
            "fixture has"
        } else {
            "fixtures have"
        },
    ))
}

/// Values an older show carried that now belong to the desk.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeskSeed {
    pub programmer: Levels,
    pub grand: Option<f64>,
    pub rate: Option<f64>,
    pub groups: BTreeMap<u16, f64>,
    pub executors: BTreeMap<u16, f64>,
}

impl DeskSeed {
    pub fn is_empty(&self) -> bool {
        self.programmer.is_empty()
            && self.grand.is_none()
            && self.rate.is_none()
            && self.groups.is_empty()
            && self.executors.is_empty()
    }
}

/// What a load had to change, and what it found for the desk.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadReport {
    pub warnings: Vec<String>,
    pub desk_seed: DeskSeed,
}

/// Old show files stored the preset pool under an earlier JSON key. Keep
/// reading those files without keeping the retired word in the new format.
const LEGACY_PRESET_KEY: &str = concat!("pal", "ettes");

/// Strip fields that moved out of the show, so a v1–v4 document still reads.
fn upgrade(
    value: &mut serde_json::Value,
    version: u32,
    path: &Path,
) -> Result<LoadReport, ShowError> {
    let mut report = LoadReport::default();
    if version >= SHOW_VERSION {
        return Ok(report);
    }
    if version < 17 {
        if let Some(object) = value.as_object_mut() {
            if let Some(pool) = object.remove(LEGACY_PRESET_KEY) {
                object.entry("presets".to_string()).or_insert(pool);
            }
        }
    }

    if let Some(fixtures) = value
        .get_mut("fixtures")
        .and_then(|value| value.as_array_mut())
    {
        for fixture in fixtures {
            let Some(object) = fixture.as_object_mut() else {
                continue;
            };
            let number = object
                .get("number")
                .and_then(|number| number.as_u64())
                .unwrap_or_default() as u16;
            let Some(levels) = object.remove("levels") else {
                continue;
            };
            // v4 stored the programmer as `attribute → level` on each fixture.
            let levels: BTreeMap<String, f64> =
                serde_json::from_value(levels).map_err(|source| ShowError::Parse {
                    path: path.to_path_buf(),
                    source,
                })?;
            for (attribute, level) in levels {
                report.desk_seed.programmer.set(number, &attribute, level);
            }
        }
    }

    if let Some(object) = value.as_object_mut() {
        report.desk_seed.grand = object.remove("grand_master").and_then(|v| v.as_f64());
        report.desk_seed.rate = object.remove("rate_master").and_then(|v| v.as_f64());

        if let Some(groups) = object
            .get_mut("groups")
            .and_then(|value| value.as_array_mut())
        {
            for group in groups {
                let Some(group) = group.as_object_mut() else {
                    continue;
                };
                let number = group
                    .get("number")
                    .and_then(|number| number.as_u64())
                    .unwrap_or_default() as u16;
                if let Some(master) = group.remove("master").and_then(|value| value.as_f64()) {
                    report.desk_seed.groups.insert(number, master);
                }
            }
        }
        if let Some(executors) = object
            .get_mut("executors")
            .and_then(|value| value.as_array_mut())
        {
            for executor in executors {
                let Some(executor) = executor.as_object_mut() else {
                    continue;
                };
                let number = executor
                    .get("number")
                    .and_then(|number| number.as_u64())
                    .unwrap_or_default() as u16;
                if let Some(fader) = executor.remove("fader").and_then(|value| value.as_f64()) {
                    report.desk_seed.executors.insert(number, fader);
                }
            }
        }
    }

    if let Some(object) = value.as_object_mut() {
        let had_executors = object
            .get("executors")
            .and_then(|value| value.as_array())
            .is_some_and(|executors| !executors.is_empty());
        let has_pages = object
            .get("pages")
            .and_then(|value| value.as_array())
            .is_some_and(|pages| !pages.is_empty());
        if !has_pages {
            object.insert(
                "pages".into(),
                serde_json::json!([{"number": 1, "name": "Main"}]),
            );
        }
        if version < 13 && had_executors {
            report.warnings.push(format!(
                "Upgraded from show v{version}: executors are on page 1"
            ));
        }
    }

    if !report.desk_seed.is_empty() {
        report.warnings.push(format!(
            "Upgraded from show v{version}: programmer and master positions moved to the desk"
        ));
    }
    Ok(report)
}

#[derive(Debug, thiserror::Error)]
pub enum ShowError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{}: {source}", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("{}: not an OpenLight show (format `{found}`)", path.display())]
    WrongFormat { path: PathBuf, found: String },
    #[error(
        "{}: show version {found} is not supported (this build reads 1..={supported})",
        path.display()
    )]
    UnsupportedVersion {
        path: PathBuf,
        found: u32,
        supported: u32,
    },
    #[error("{}: invalid show:\n  {}", path.display(), problems.join("\n  "))]
    Invalid {
        path: PathBuf,
        problems: Vec<String>,
    },
    #[error("{}: show file is {size} bytes; the limit is {limit} bytes", path.display())]
    TooLarge {
        path: PathBuf,
        size: u64,
        limit: u64,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{demo_fixture_type, demo_show};
    use std::io::Read;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "openlight-show-{}-{name}.olshow.json",
            std::process::id()
        ))
    }

    #[test]
    fn new_show_is_valid() {
        assert!(Show::new().validate().is_empty());
    }

    #[test]
    fn save_and_load_roundtrip() {
        let show = demo_show();
        let path = temp_path("roundtrip");
        show.save(&path).unwrap();
        let loaded = Show::load(&path).unwrap();
        assert_eq!(loaded, show);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn saved_document_is_self_contained_and_readable() {
        let show = demo_show();
        let path = temp_path("self-contained");
        show.save(&path).unwrap();
        let mut text = String::new();
        fs::File::open(&path)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert!(text.contains("\"format\": \"openlight-show\""));
        assert!(text.contains("\"version\": 19"));
        assert!(text.contains("OpenLight Demo Wash"), "types are embedded");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_v15_fixture_starts_at_the_stage_origin() {
        let mut show = demo_show();
        show.fixtures[0].position = RigPosition::new(1.5, -2.0, 3.0);
        let path = temp_path("v15-origin");
        show.save(&path).unwrap();
        let mut value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        value["version"] = serde_json::json!(15);
        value["fixtures"][0]
            .as_object_mut()
            .unwrap()
            .remove("position");
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let loaded = Show::load(&path).unwrap();
        assert_eq!(loaded.version, SHOW_VERSION);
        assert_eq!(loaded.fixtures[0].position, RigPosition::default());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn zero_position_is_omitted_and_a_placement_round_trips() {
        let mut show = demo_show();
        let path = temp_path("position");
        show.save(&path).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(
            value["fixtures"][0].get("position").is_none(),
            "the origin is the default and is not written"
        );

        show.fixtures[0].position = RigPosition::new(2.5, -1.25, 4.0);
        show.save(&path).unwrap();
        let loaded = Show::load(&path).unwrap();
        assert_eq!(
            loaded.fixtures[0].position,
            RigPosition::new(2.5, -1.25, 4.0)
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_non_finite_or_distant_position_is_invalid() {
        let mut show = demo_show();
        show.fixtures[0].position = RigPosition::new(f64::NAN, 0.0, 0.0);
        let problems = show.validate().join("\n");
        assert!(problems.contains("position must be finite"), "{problems}");

        show.fixtures[0].position = RigPosition::new(MAX_RIG_COORDINATE + 1.0, 0.0, 0.0);
        let problems = show.validate().join("\n");
        assert!(problems.contains("is outside -10000..10000"), "{problems}");
    }

    #[test]
    fn an_unknown_position_field_is_rejected() {
        let path = temp_path("bad-position");
        let mut value = serde_json::to_value(demo_show()).unwrap();
        value["fixtures"][0]["position"] = serde_json::json!({"x": 0, "y": 0, "z": 0, "w": 1});
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();
        assert!(matches!(
            Show::load(&path).unwrap_err(),
            ShowError::Parse { .. }
        ));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn from_str_parses_a_document_through_the_same_validator() {
        let show = demo_show();
        let text = serde_json::to_string(&show).unwrap();
        let parsed: Show = text.parse().unwrap();
        assert_eq!(parsed, show);
        assert!("not json".parse::<Show>().is_err());
    }

    #[test]
    fn a_show_over_the_read_limit_is_refused_before_parsing() {
        let path = temp_path("huge");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_SHOW_BYTES + 1).unwrap();
        drop(file);
        let error = Show::load(&path).unwrap_err();
        assert!(
            matches!(error, ShowError::TooLarge { size, limit, .. } if size == MAX_SHOW_BYTES + 1 && limit == MAX_SHOW_BYTES),
            "{error}"
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn too_many_fixture_types_are_reported_by_validate() {
        let mut show = Show::new();
        for index in 0..=MAX_SHOW_TYPES {
            let mut fixture_type = demo_fixture_type();
            fixture_type.manufacturer = format!("Maker {index}");
            show.fixture_types.push(fixture_type);
        }
        let problems = show.validate();
        assert!(
            problems.iter().any(|problem| problem.contains(&format!(
                "{} fixture types, the limit is {MAX_SHOW_TYPES}",
                MAX_SHOW_TYPES + 1
            ))),
            "{problems:?}"
        );
    }

    #[test]
    fn load_rejects_future_versions() {
        let path = temp_path("future");
        fs::write(
            &path,
            r#"{"format":"openlight-show","version":20,"name":"x","fixture_types":[],"universes":[],"fixtures":[]}"#,
        )
        .unwrap();
        let error = Show::load(&path).unwrap_err();
        assert!(matches!(
            error,
            ShowError::UnsupportedVersion { found: 20, .. }
        ));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_version_10_effect_becomes_one_target_with_phase_zero() {
        let mut show = demo_show();
        show.effects.push(crate::effect::Effect {
            number: 1,
            name: "Old".into(),
            waveform: crate::effect::Waveform::Triangle,
            targets: vec![crate::effect::EffectTarget {
                attribute: "Dimmer".into(),
                size: 0.4,
                phase: 0.0,
            }],
            tempo: None,
            rate_hz: 2.0,
            spread: 90.0,
        });
        let path = temp_path("v10-effect");
        show.save(&path).unwrap();
        let mut value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        value["version"] = serde_json::json!(10);
        let effect = value["effects"][0].as_object_mut().unwrap();
        effect.remove("targets");
        effect.insert("attribute".into(), serde_json::json!("Dimmer"));
        effect.insert("size".into(), serde_json::json!(0.4));
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let (loaded, report) = Show::load_with_report(&path).unwrap();
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert_eq!(loaded.version, SHOW_VERSION);
        assert_eq!(loaded.effects[0].targets.len(), 1);
        assert_eq!(loaded.effects[0].targets[0].attribute, "Dimmer");
        assert_eq!(loaded.effects[0].targets[0].size, 0.4);
        assert_eq!(loaded.effects[0].targets[0].phase, 0.0);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn an_unknown_beat_division_is_rejected_with_the_choices() {
        let path = temp_path("bad-division");
        fs::write(
            &path,
            r#"{"format":"openlight-show","version":11,"name":"x","fixture_types":[],"universes":[],"fixtures":[],"effects":[{"number":1,"name":"","waveform":"sine","targets":[{"attribute":"Dimmer","size":0.5,"phase":0}],"tempo":{"bpm":120,"division":"1/3"},"rate_hz":2.0,"spread":0}]}"#,
        )
        .unwrap();
        let error = Show::load(&path).unwrap_err();
        let ShowError::Parse { source, .. } = &error else {
            panic!("expected a parse error, got {error:?}");
        };
        let message = source.to_string();
        assert!(
            message.contains("1/1") && message.contains("1/16T"),
            "{message}"
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn load_rejects_unknown_fields() {
        let path = temp_path("unknown-field");
        fs::write(
            &path,
            r#"{"format":"openlight-show","version":1,"name":"x","fixture_types":[],"universes":[],"fixtures":[],"surprise":true}"#,
        )
        .unwrap();
        assert!(matches!(
            Show::load(&path).unwrap_err(),
            ShowError::Parse { .. }
        ));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn overlapping_patch_is_invalid() {
        let mut show = demo_show();
        show.fixtures.push(Fixture {
            number: 2,
            name: "Demo Wash".into(),
            type_key: "OpenLight Demo Wash".into(),
            mode: "4ch".into(),
            universe: 1,
            address: 3,
            home: BTreeMap::new(),
            position: Default::default(),
            invert: Default::default(),
        });
        let problems = show.validate();
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("overlapping")),
            "{problems:?}"
        );
    }

    #[test]
    fn patch_beyond_universe_is_invalid() {
        let mut show = demo_show();
        show.fixtures[0].address = 510;
        let problems = show.validate();
        assert!(
            problems.iter().any(|problem| problem.contains("overrun")),
            "{problems:?}"
        );
    }

    #[test]
    fn unknown_type_and_mode_are_reported() {
        let mut show = demo_show();
        show.fixture_types.clear();
        let problems = show.validate();
        assert!(problems.iter().any(|p| p.contains("is not in the show")));

        let mut without_modes = demo_fixture_type();
        without_modes.modes.clear();
        show.fixture_types.push(without_modes);
        let problems = show.validate();
        assert!(
            problems.iter().any(|p| p.contains("no DMX modes")),
            "{problems:?}"
        );

        show.fixture_types = vec![demo_fixture_type()];
        show.fixtures[0].mode = "99ch".into();
        let problems = show.validate();
        assert!(problems.iter().any(|p| p.contains("mode `99ch`")));
    }

    #[test]
    fn version_one_shows_load_and_are_upgraded() {
        let path = temp_path("v1");
        fs::write(
            &path,
            r#"{"format":"openlight-show","version":1,"name":"Old","fixture_types":[],"universes":[{"number":1}],"fixtures":[]}"#,
        )
        .unwrap();
        let show = Show::load(&path).unwrap();
        assert_eq!(show.version, SHOW_VERSION);
        assert!(show.presets.is_empty());
        assert!(show.sequences.is_empty());
        assert!(show.executors.is_empty());
        assert!(show.groups.is_empty());
        assert!(show.worlds.is_empty());
        assert!(show.filters.is_empty());
        assert!(show.effects.is_empty());
        assert!(show.timecodes.is_empty());
        assert!(show.validate().is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn version_two_shows_load_and_are_upgraded() {
        let path = temp_path("v2");
        let mut value = serde_json::to_value(demo_show()).unwrap();
        value["version"] = 2.into();
        {
            let object = value.as_object_mut().unwrap();
            for key in ["groups", "worlds", "filters", "effects", "timecodes"] {
                object.remove(key);
            }
        }
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let show = Show::load(&path).unwrap();
        assert_eq!(show.version, SHOW_VERSION);
        assert!(show.groups.is_empty());
        assert!(show.effects.is_empty());
        assert!(show.timecodes.is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn version_three_shows_load_and_are_upgraded() {
        let path = temp_path("v3");
        let mut value = serde_json::to_value(demo_show()).unwrap();
        value["version"] = 3.into();
        value.as_object_mut().unwrap().remove("timecodes");
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let show = Show::load(&path).unwrap();
        assert_eq!(show.version, SHOW_VERSION);
        assert!(show.timecodes.is_empty());
        assert!(show.validate().is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn version_four_shows_hand_their_programmer_and_masters_to_the_desk() {
        let path = temp_path("v4-upgrade");
        let mut value = serde_json::to_value(demo_show()).unwrap();
        value["version"] = 4.into();
        value["grand_master"] = 0.75.into();
        value["rate_master"] = 2.0.into();
        value["fixtures"][0]["levels"] = serde_json::json!({"Dimmer": 0.5});
        value["groups"] = serde_json::json!([{
            "number": 1, "name": "Front", "fixtures": [1], "master": 0.25
        }]);
        value["executors"] = serde_json::json!([{
            "number": 1, "sequence": 1, "name": "Main", "fader": 0.4
        }]);
        value["sequences"] = serde_json::json!([{"number": 1, "name": "Main", "cues": []}]);
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let (show, report) = Show::load_with_report(&path).unwrap();
        assert_eq!(show.version, SHOW_VERSION);
        assert_eq!(report.desk_seed.programmer.get(1, "Dimmer"), Some(0.5));
        assert_eq!(report.desk_seed.grand, Some(0.75));
        assert_eq!(report.desk_seed.rate, Some(2.0));
        assert_eq!(report.desk_seed.groups.get(&1), Some(&0.25));
        assert_eq!(report.desk_seed.executors.get(&1), Some(&0.4));
        assert!(
            report.warnings.iter().any(|warning| warning.contains("v4")),
            "{:?}",
            report.warnings
        );
        assert!(show.validate().is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn timecode_events_are_validated() {
        use crate::timecode::{Action, Event, Marker, TimecodeShow, TimecodeSource, Track};

        let event = |at: &str| Event {
            at: at.into(),
            action: Action::Cue {
                sequence: 9,
                cue: 1.0,
            },
        };
        let mut show = demo_show();
        show.timecodes.push(TimecodeShow {
            number: 0,
            name: String::new(),
            fps: 0,
            source: TimecodeSource::Mtc { port: " ".into() },
            tracks: vec![
                Track {
                    number: 0,
                    name: String::new(),
                    events: vec![
                        event("00:00:02:00"),
                        event("00:00:02:00"),
                        event("00:00:01:00"),
                        event("nope"),
                    ],
                },
                Track {
                    number: 0,
                    name: "Again".into(),
                    events: Vec::new(),
                },
            ],
            markers: vec![Marker {
                at: "00:00:00:00".into(),
                name: " ".into(),
            }],
        });
        let problems = show.validate();
        for expected in [
            "timecode number 0",
            "0 fps",
            "MTC source has no serial port",
            "track number 0 is not allowed",
            "track 0 is listed twice",
            "two events at 00:00:02:00",
            "not in ascending order",
            "is not a timecode",
            "sequence 9 which is not in the show",
            "marker at 00:00:00:00 has no name",
        ] {
            assert!(
                problems.iter().any(|problem| problem.contains(expected)),
                "missing `{expected}` in {problems:#?}"
            );
        }
    }

    #[test]
    fn timecode_events_must_name_a_stored_cue() {
        use crate::playback::{Cue, Sequence, Trigger};
        use crate::timecode::{Action, Event, TimecodeShow, Track};

        let mut show = demo_show();
        show.sequences.push(Sequence {
            number: 1,
            name: "Main".into(),
            cues: vec![Cue {
                number: 1.0,
                name: String::new(),
                fade: 0.0,
                delay: 0.0,
                mib: false,
                trigger: Trigger::Go,
                trigger_time: 0.0,
                timing: BTreeMap::new(),
                stagger: 0.0,
                blocked: false,
                shield: BTreeMap::new(),
                levels: Levels::new(),
            }],
        });
        show.timecodes.push(TimecodeShow {
            number: 1,
            name: "Song".into(),
            fps: 25,
            source: crate::timecode::TimecodeSource::Internal,
            tracks: vec![Track {
                number: 1,
                name: "Cues".into(),
                events: vec![Event {
                    at: "00:00:00:00".into(),
                    action: Action::Cue {
                        sequence: 1,
                        cue: 2.0,
                    },
                }],
            }],
            markers: Vec::new(),
        });
        let problems = show.validate();
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("cue 2 which sequence 1 does not have")),
            "{problems:#?}"
        );
    }

    #[test]
    fn timecode_effect_actions_must_name_a_stored_effect_and_patched_fixtures() {
        use crate::timecode::{Action, Event, TimecodeShow, Track};

        let mut show = demo_show();
        show.timecodes.push(TimecodeShow {
            number: 1,
            name: "Song".into(),
            fps: 25,
            source: crate::timecode::TimecodeSource::Internal,
            tracks: vec![Track {
                number: 1,
                name: "FX".into(),
                events: vec![Event {
                    at: "00:00:00:00".into(),
                    action: Action::Effect {
                        effect: 99,
                        fixtures: Some(vec![99]),
                        on: true,
                    },
                }],
            }],
            markers: Vec::new(),
        });
        let problems = show.validate();
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("effect 99 which is not in the show")),
            "{problems:#?}"
        );
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("fixture 99 which is not patched")),
            "{problems:#?}"
        );
    }

    #[test]
    fn version_eleven_timecode_events_become_track_one() {
        let mut path = std::env::temp_dir();
        path.push(format!("openlight-{}-v11.olshow", std::process::id()));
        fs::write(
            &path,
            r#"{
                "format": "openlight-show",
                "version": 11,
                "name": "Old",
                "sequences": [{"number": 1, "cues": [{"number": 1}]}],
                "timecodes": [{
                    "number": 1,
                    "name": "Song",
                    "fps": 25,
                    "events": [{"at": "00:00:02:00", "sequence": 1, "cue": 1}]
                }]
            }"#,
        )
        .unwrap();
        let (show, report) = Show::load_with_report(&path).unwrap();
        assert_eq!(show.version, SHOW_VERSION);
        assert!(report.warnings.is_empty(), "{report:#?}");
        assert_eq!(show.timecodes[0].tracks.len(), 1);
        assert_eq!(show.timecodes[0].tracks[0].number, 1);
        assert_eq!(show.timecodes[0].tracks[0].name, "Cues");
        assert_eq!(
            show.timecodes[0].tracks[0].events[0].action,
            crate::timecode::Action::Cue {
                sequence: 1,
                cue: 1.0
            }
        );
        assert!(show.validate().is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn timecode_sources_round_trip() {
        use crate::timecode::{TimecodeShow, TimecodeSource};

        let mut show = demo_show();
        show.timecodes.push(TimecodeShow {
            number: 1,
            name: "Song".into(),
            fps: 25,
            source: TimecodeSource::Mtc {
                port: "/dev/ttyACM0".into(),
            },
            tracks: Vec::new(),
            markers: Vec::new(),
        });
        let mut path = std::env::temp_dir();
        path.push(format!("openlight-{}-source.olshow", std::process::id()));
        show.save(&path).unwrap();
        let (loaded, report) = Show::load_with_report(&path).unwrap();
        assert!(report.warnings.is_empty(), "{report:#?}");
        assert_eq!(
            loaded.timecodes[0].source,
            TimecodeSource::Mtc {
                port: "/dev/ttyACM0".into()
            }
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn version_five_shows_upgrade_with_go_triggers() {
        use crate::playback::{ExecutorMode, Trigger};

        let mut path = std::env::temp_dir();
        path.push(format!("openlight-{}-v5.olshow", std::process::id()));
        fs::write(
            &path,
            r#"{
                "format": "openlight-show",
                "version": 5,
                "name": "Old",
                "sequences": [{"number": 1, "cues": [{"number": 1}]}],
                "executors": [{"number": 1, "sequence": 1}]
            }"#,
        )
        .unwrap();
        let (show, report) = Show::load_with_report(&path).unwrap();
        assert!(
            report
                .warnings
                .iter()
                .all(|warning| warning.contains("page 1")),
            "{report:#?}"
        );
        assert_eq!(show.version, SHOW_VERSION);
        assert_eq!(show.sequences[0].cues[0].trigger, Trigger::Go);
        assert_eq!(show.sequences[0].cues[0].trigger_time, 0.0);
        assert_eq!(show.executors[0].mode, ExecutorMode::Go);
        assert_eq!(show.executors[0].page, 1);

        // The upgraded file validates and writes as the current version.
        show.save(&path).unwrap();
        let (reloaded, _) = Show::load_with_report(&path).unwrap();
        assert_eq!(reloaded, show);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(crate::journal::path_for(&path, ".bak"));
    }

    #[test]
    fn version_six_shows_upgrade_with_an_empty_timing_map() {
        use crate::playback::Trigger;

        let mut path = std::env::temp_dir();
        path.push(format!("openlight-{}-v6.olshow", std::process::id()));
        fs::write(
            &path,
            r#"{
                "format": "openlight-show",
                "version": 6,
                "name": "Old",
                "sequences": [{"number": 1, "cues": [{"number": 1}]}]
            }"#,
        )
        .unwrap();
        let (show, report) = Show::load_with_report(&path).unwrap();
        assert!(report.warnings.is_empty(), "{report:#?}");
        assert_eq!(show.version, SHOW_VERSION);
        let cue = &show.sequences[0].cues[0];
        assert!(cue.timing.is_empty());
        assert_eq!(cue.stagger, 0.0);
        assert_eq!(cue.trigger, Trigger::Go);

        show.save(&path).unwrap();
        let (reloaded, _) = Show::load_with_report(&path).unwrap();
        assert_eq!(reloaded, show);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(crate::journal::path_for(&path, ".bak"));
    }

    #[test]
    fn version_seven_shows_return_an_empty_home_and_report_profile_defaults() {
        let mut show = demo_show();
        show.fixture_types[0].modes[0].channels[0].default_raw = 255;
        let mut value = serde_json::to_value(&show).unwrap();
        value["version"] = serde_json::json!(7);
        let path = temp_path("v7-home");
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let (loaded, report) = Show::load_with_report(&path).unwrap();
        assert!(loaded.fixtures[0].home.is_empty());
        assert_eq!(loaded.home_level(&loaded.fixtures[0], "Dimmer"), 1.0);
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning.contains("Home seeded from profiles")
                    && warning.contains("fixture 1: Dimmer 100%")),
            "{report:#?}"
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_slot_shared_by_two_channels_is_rejected_with_both_names() {
        let mut show = demo_show();
        show.fixture_types[0].modes[0].channels[0].fine_offset = Some(2);
        let problems = show.validate();
        assert!(
            problems.iter().any(|problem| problem.contains("slot 2")
                && problem.contains("Dimmer")
                && problem.contains("ColorAdd_R")),
            "{problems:#?}"
        );

        show.fixture_types[0].modes[0].channels[0].fine_offset = Some(1);
        let problems = show.validate();
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("both coarse and fine")),
            "{problems:#?}"
        );
    }

    #[test]
    fn version_nine_shows_gain_eight_bit_channels() {
        let show = demo_show();
        let mut value = serde_json::to_value(&show).unwrap();
        value["version"] = serde_json::json!(9);
        for fixture_type in value["fixture_types"].as_array_mut().unwrap() {
            for mode in fixture_type["modes"].as_array_mut().unwrap() {
                for channel in mode["channels"].as_array_mut().unwrap() {
                    channel.as_object_mut().unwrap().remove("fine_offset");
                }
            }
        }
        let path = temp_path("v9-fine");
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let (loaded, _) = Show::load_with_report(&path).unwrap();
        assert_eq!(loaded.version, SHOW_VERSION);
        assert!(
            loaded.fixture_types[0].modes[0]
                .channels
                .iter()
                .all(|channel| channel.fine_offset.is_none()),
            "a v9 profile has no fine byte"
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn version_eight_shows_upgrade_with_no_blocks_or_shields() {
        let path = temp_path("v8-blocked");
        fs::write(
            &path,
            r#"{
                "format": "openlight-show",
                "version": 8,
                "name": "Old",
                "sequences": [{"number": 1, "cues": [{"number": 1}]}]
            }"#,
        )
        .unwrap();
        let (show, _) = Show::load_with_report(&path).unwrap();
        assert_eq!(show.version, SHOW_VERSION);
        let cue = &show.sequences[0].cues[0];
        assert!(!cue.blocked);
        assert!(cue.shield.is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn block_and_shield_roundtrip() {
        use crate::playback::{Cue, Sequence, Trigger};

        let mut show = demo_show();
        let mut levels = Levels::new();
        levels.set(1, "Dimmer", 1.0);
        show.sequences.push(Sequence {
            number: 1,
            name: "Main".into(),
            cues: vec![Cue {
                number: 1.0,
                name: String::new(),
                fade: 0.0,
                delay: 0.0,
                mib: false,
                trigger: Trigger::Go,
                trigger_time: 0.0,
                timing: BTreeMap::new(),
                stagger: 0.0,
                blocked: true,
                shield: BTreeMap::from([("Dimmer".to_string(), 0.5)]),
                levels,
            }],
        });
        let path = temp_path("blocked-roundtrip");
        show.save(&path).unwrap();
        let loaded = Show::load(&path).unwrap();
        assert!(loaded.sequences[0].cues[0].blocked);
        assert_eq!(loaded.sequences[0].cues[0].shield.get("Dimmer"), Some(&0.5));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_shield_must_name_an_attribute_the_cue_has() {
        use crate::playback::{Cue, Sequence, Trigger};

        let mut show = demo_show();
        let mut levels = Levels::new();
        levels.set(1, "Dimmer", 0.5);
        show.sequences.push(Sequence {
            number: 1,
            name: "Main".into(),
            cues: vec![Cue {
                number: 1.0,
                name: String::new(),
                fade: 0.0,
                delay: 0.0,
                mib: false,
                trigger: Trigger::Go,
                trigger_time: 0.0,
                timing: BTreeMap::new(),
                stagger: 0.0,
                blocked: false,
                shield: BTreeMap::from([("Bogus".to_string(), 0.5), ("Dimmer".to_string(), 1.5)]),
                levels,
            }],
        });
        let problems = show.validate();
        for expected in [
            "shield `Bogus` is not an attribute",
            "shield `Dimmer` is 1.5",
        ] {
            assert!(
                problems.iter().any(|problem| problem.contains(expected)),
                "missing `{expected}` in {problems:#?}"
            );
        }
    }

    #[test]
    fn home_resolves_stored_then_profile_then_zero() {
        let mut show = demo_show();
        assert_eq!(show.home_level(&show.fixtures[0], "Dimmer"), 0.0);
        assert!(!show.has_home(&show.fixtures[0], "Pan"));

        assert_eq!(
            show.home_level(&show.fixtures[0], "ColorAdd_R"),
            1.0,
            "an additive colour emitter defaults to full instead of black"
        );
        show.fixture_types[0].modes[0].channels[1].default_raw = 128;
        let red = show.home_level(&show.fixtures[0], "ColorAdd_R");
        assert!((red - 128.0 / 255.0).abs() < 1e-9);
        assert!(show.has_home(&show.fixtures[0], "ColorAdd_R"));

        show.fixtures[0].home.insert("ColorAdd_R".into(), 0.25);
        assert_eq!(show.home_level(&show.fixtures[0], "ColorAdd_R"), 0.25);

        let path = temp_path("home-roundtrip");
        show.save(&path).unwrap();
        let loaded = Show::load(&path).unwrap();
        assert_eq!(loaded.fixtures[0].home.get("ColorAdd_R"), Some(&0.25));
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(crate::journal::path_for(&path, ".bak"));
    }

    #[test]
    fn invalid_home_levels_are_reported() {
        let mut show = demo_show();
        show.fixtures[0].home.insert("Dimmer".into(), 1.5);
        show.fixtures[0].home.insert(" ".into(), 0.5);
        let problems = show.validate();
        for expected in ["home `Dimmer` is 1.5", "home value without an attribute"] {
            assert!(
                problems.iter().any(|problem| problem.contains(expected)),
                "missing `{expected}` in {problems:#?}"
            );
        }
    }

    #[test]
    fn invalid_cue_timing_is_reported() {
        use crate::playback::{AttributeTiming, Cue, Curve, Sequence, Trigger};

        let mut show = demo_show();
        let mut levels = Levels::new();
        levels.set(1, "Dimmer", 0.5);
        let mut timing = BTreeMap::new();
        timing.insert(
            "Bogus".to_string(),
            AttributeTiming {
                fade: Some(-1.0),
                delay: Some(f64::NAN),
                curve: Curve::EaseOut,
            },
        );
        show.sequences.push(Sequence {
            number: 1,
            name: "Main".into(),
            cues: vec![Cue {
                number: 1.0,
                name: String::new(),
                fade: 0.0,
                delay: 0.0,
                mib: false,
                trigger: Trigger::Go,
                trigger_time: 0.0,
                timing,
                stagger: -0.5,
                blocked: false,
                shield: BTreeMap::new(),
                levels,
            }],
        });

        let problems = show.validate();
        for expected in [
            "timing fade -1",
            "timing delay NaN",
            "`Bogus` is not an attribute",
            "stagger -0.5",
        ] {
            assert!(
                problems.iter().any(|problem| problem.contains(expected)),
                "missing `{expected}` in {problems:#?}"
            );
        }
    }

    #[test]
    fn invalid_phase_three_objects_are_reported() {
        let mut show = demo_show();
        show.groups.push(Group {
            number: 0,
            name: String::new(),
            fixtures: vec![1, 1],
        });
        show.worlds.push(World {
            number: 0,
            name: String::new(),
            fixtures: Vec::new(),
        });
        show.filters.push(Filter {
            number: 0,
            name: String::new(),
            features: Vec::new(),
        });
        show.effects.push(crate::effect::Effect {
            number: 1,
            name: String::new(),
            waveform: crate::effect::Waveform::Sine,
            targets: vec![crate::effect::EffectTarget {
                attribute: String::new(),
                size: 2.0,
                phase: 400.0,
            }],
            tempo: None,
            rate_hz: 1000.0,
            spread: 400.0,
        });

        let problems = show.validate();
        for expected in [
            "group number 0",
            "fixture 1 is listed twice",
            "world number 0",
            "world 0: no fixtures",
            "filter number 0",
            "filter 0: no features",
            "effect 1: a target has no attribute",
            "rate 1000 Hz",
            "size 2 is outside",
            "phase 400",
            "spread 400",
        ] {
            assert!(
                problems.iter().any(|problem| problem.contains(expected)),
                "missing `{expected}` in {problems:#?}"
            );
        }
    }

    #[test]
    fn invalid_presets_sequences_and_executors_are_reported() {
        use crate::playback::{Cue, Executor, ExecutorMode, Sequence, Trigger};
        use crate::preset::Preset;

        let mut show = demo_show();
        show.presets.push(Preset {
            feature: String::new(),
            number: 0,
            name: String::new(),
            values: BTreeMap::new(),
        });
        show.sequences.push(Sequence {
            number: 1,
            name: "Main".into(),
            cues: vec![
                Cue {
                    number: 2.0,
                    name: String::new(),
                    fade: -1.0,
                    delay: 0.0,
                    mib: false,
                    trigger: Trigger::Go,
                    trigger_time: 0.0,
                    timing: BTreeMap::new(),
                    stagger: 0.0,
                    blocked: false,
                    shield: BTreeMap::new(),
                    levels: Levels::new(),
                },
                Cue {
                    number: 1.0,
                    name: String::new(),
                    fade: 0.0,
                    delay: 0.0,
                    mib: false,
                    trigger: Trigger::Go,
                    trigger_time: 0.0,
                    timing: BTreeMap::new(),
                    stagger: 0.0,
                    blocked: false,
                    shield: BTreeMap::new(),
                    levels: Levels::new(),
                },
                Cue {
                    number: 1.0,
                    name: String::new(),
                    fade: 0.0,
                    delay: 0.0,
                    mib: false,
                    trigger: Trigger::Go,
                    trigger_time: 0.0,
                    timing: BTreeMap::new(),
                    stagger: 0.0,
                    blocked: false,
                    shield: BTreeMap::new(),
                    levels: Levels::new(),
                },
            ],
        });
        show.executors.push(Executor {
            page: 1,
            number: 1,
            sequence: 9,
            name: String::new(),
            mode: ExecutorMode::Go,
        });

        let problems = show.validate();
        assert!(problems.iter().any(|p| p.contains("feature pool is empty")));
        assert!(problems.iter().any(|p| p.contains("number 0")));
        assert!(problems.iter().any(|p| p.contains("fade -1")));
        assert!(problems.iter().any(|p| p.contains("ascending order")));
        assert!(problems.iter().any(|p| p.contains("defined twice")));
        assert!(problems.iter().any(|p| p.contains("sequence 9")));
    }

    #[test]
    fn presets_pool_objects_validate_and_round_trip() {
        use crate::preset::MultiPreset;

        let mut show = demo_show();
        show.multi_presets.push(MultiPreset {
            number: 0,
            name: String::new(),
            pools: BTreeMap::new(),
        });
        let problems = show.validate().join("\n");
        assert!(problems.contains("preset number 0"), "{problems}");
        assert!(problems.contains("no feature pools"), "{problems}");

        let mut show = demo_show();
        show.multi_presets.push(MultiPreset {
            number: 2,
            name: "Bare".into(),
            pools: [("Color".to_string(), BTreeMap::new())].into(),
        });
        let problems = show.validate().join("\n");
        assert!(problems.contains("no values"), "{problems}");

        let mut show = demo_show();
        let mut values = BTreeMap::new();
        values.insert("ColorAdd_R".to_string(), 1.0);
        let mut pools = BTreeMap::new();
        pools.insert(
            "Color".to_string(),
            [("OpenLight Demo Wash".to_string(), values)].into(),
        );
        show.multi_presets.push(MultiPreset {
            number: 1,
            name: "Look".into(),
            pools,
        });
        assert!(show.validate().is_empty(), "{:?}", show.validate());
        let path = temp_path("multi-preset");
        show.save(&path).unwrap();
        let loaded = Show::load(&path).unwrap();
        assert_eq!(loaded, show);
        assert_eq!(loaded.multi_preset(1).unwrap().name, "Look");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn save_refuses_invalid_show() {
        let mut show = demo_show();
        show.fixtures[0].address = 600;
        let path = temp_path("invalid");
        assert!(show.save(&path).is_err());
        assert!(!path.exists(), "nothing is written for an invalid show");
    }

    #[test]
    fn version_sixteen_preset_pool_loads_under_the_new_key() {
        let mut show = demo_show();
        let mut values = BTreeMap::new();
        values.insert("ColorAdd_R".to_string(), 1.0);
        show.presets.push(Preset {
            feature: "Color".into(),
            number: 1,
            name: "Red".into(),
            values: [("OpenLight Demo Wash".to_string(), values)].into(),
        });
        let mut value = serde_json::to_value(&show).unwrap();
        let legacy = value
            .as_object_mut()
            .unwrap()
            .remove("presets")
            .expect("the current key is written");
        value
            .as_object_mut()
            .unwrap()
            .insert(LEGACY_PRESET_KEY.to_string(), legacy);
        value["version"] = serde_json::json!(16);
        let path = temp_path("v16-presets");
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let (loaded, report) = Show::load_with_report(&path).unwrap();
        assert!(report.warnings.is_empty(), "{report:#?}");
        assert_eq!(loaded.version, SHOW_VERSION);
        let stored = loaded.preset("color", 1).unwrap();
        assert_eq!(stored.name, "Red");
        assert_eq!(stored.values["OpenLight Demo Wash"]["ColorAdd_R"], 1.0);

        loaded.save(&path).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("\"presets\""), "{saved}");
        assert!(!saved.contains(LEGACY_PRESET_KEY), "{saved}");
        let reloaded = Show::load(&path).unwrap();
        assert_eq!(
            reloaded.preset("color", 1).unwrap().values["OpenLight Demo Wash"]["ColorAdd_R"],
            1.0
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn version_seventeen_loads_and_upgrades_only_untouched_builtin_profiles() {
        let legacy_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../app/fixtures/legacy/generic-rgb-par-v1.olft");
        let legacy = crate::builder::FixtureTypeFile::from_file(&legacy_path)
            .unwrap()
            .into_type();
        let mut show = Show::new();
        show.fixture_types.push(legacy.clone());
        let path = temp_path("v17-builtin");
        let mut value = serde_json::to_value(&show).unwrap();
        value["version"] = serde_json::json!(17);
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let loaded = Show::load(&path).unwrap();
        assert_eq!(loaded.version, SHOW_VERSION);
        let profile = &loaded.fixture_types[0];
        for name in ["ColorAdd_R", "ColorAdd_G", "ColorAdd_B"] {
            assert_eq!(profile.home[name], 1.0, "old RGB profiles become white");
        }
        loaded.save(&path).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("\"version\": 19"), "{saved}");
        let _ = fs::remove_file(&path);

        let mut edited = show;
        edited.fixture_types[0].home.insert("Dimmer".into(), 0.25);
        let path = temp_path("v17-edited");
        let mut value = serde_json::to_value(&edited).unwrap();
        value["version"] = serde_json::json!(17);
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();
        let loaded = Show::load(&path).unwrap();
        let profile = &loaded.fixture_types[0];
        assert_eq!(profile.home["Dimmer"], 0.25);
        assert!(
            !profile.home.contains_key("ColorAdd_R"),
            "an edited embedded profile is left alone"
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn invalid_embedded_optics_and_gobos_are_rejected() {
        let mut show = demo_show();
        show.fixture_types[0].optics.aperture_m = 0.0;
        let problems = show.validate();
        assert!(
            problems.iter().any(|problem| problem.contains("optics")),
            "{problems:?}"
        );
        show.fixture_types[0].optics = Default::default();
        show.fixture_types[0].modes[0].channels[0].functions.push(
            crate::fixture_type::ChannelFunction {
                name: "Bad".into(),
                gobo: Some("spiral".into()),
                ..Default::default()
            },
        );
        let problems = show.validate();
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("gobo") && problem.contains("spiral")),
            "{problems:?}"
        );
    }

    #[test]
    fn version_thirteen_universes_merge_off_by_default() {
        let path = temp_path("v13-dmx");
        fs::write(
            &path,
            r#"{"format":"openlight-show","version":13,"name":"Old",
                "universes":[{"number":1,"label":"Universe 1","size":512}],
                "pages":[{"number":1,"name":"Main"}]}"#,
        )
        .unwrap();
        let show = Show::load(&path).unwrap();
        assert_eq!(show.version, SHOW_VERSION);
        let universe = show.universe(1).unwrap();
        assert_eq!(universe.merge, MergeMode::Off);
        assert_eq!(universe.priority, InputPriority::Local);
        assert_eq!(universe.loss, LossPolicy::Hold);
        assert_eq!(universe.input_timeout_ms, 1_000);
        assert!(universe.input_trigger.is_none());
        show.save(&path).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("\"version\": 19"), "{saved}");
        assert!(saved.contains("\"merge\": \"Off\""), "{saved}");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_trigger_must_name_a_stored_sequence() {
        let mut show = Show::new();
        show.universes[0].input_trigger = Some(InputTrigger {
            address: 1,
            threshold: 128,
            sequence: 7,
        });
        let problems = show.validate();
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("sequence 7")),
            "{problems:?}"
        );
    }

    #[test]
    fn version_twelve_executors_upgrade_to_page_one() {
        let path = temp_path("v12-pages");
        fs::write(
            &path,
            r#"{
                "format": "openlight-show",
                "version": 12,
                "name": "Old",
                "sequences": [{"number": 1, "cues": [{"number": 1}]}],
                "executors": [{"number": 2, "sequence": 1}]
            }"#,
        )
        .unwrap();
        let (show, report) = Show::load_with_report(&path).unwrap();
        assert_eq!(show.version, SHOW_VERSION);
        assert_eq!(show.pages, vec![Page::new(1)]);
        assert_eq!(show.executors[0].page, 1);
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning.contains("page 1")),
            "{report:#?}"
        );

        show.save(&path).unwrap();
        let mut text = String::new();
        fs::File::open(&path)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert!(text.contains("\"version\": 19"), "{text}");
        assert!(text.contains("\"pages\""), "{text}");
        assert!(
            !text.contains("\"page\": 1"),
            "page one stays implicit on disk: {text}"
        );
        let loaded = Show::load(&path).unwrap();
        assert_eq!(loaded, show);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn executor_numbers_are_unique_per_page_and_pages_must_exist() {
        let mut show = demo_show();
        show.sequences.push(Sequence::new(1));
        show.pages.push(Page {
            number: 2,
            name: "Specials".into(),
        });
        let executor = |page: u16, number: u16| Executor {
            page,
            number,
            sequence: 1,
            name: String::new(),
            mode: crate::playback::ExecutorMode::Go,
        };
        show.executors.push(executor(1, 1));
        show.executors.push(executor(2, 1));
        let problems = show.validate();
        assert!(
            !problems.iter().any(|problem| problem.contains("twice")),
            "the same number on two pages is legal: {problems:?}"
        );

        show.executors.push(executor(1, 1));
        assert!(
            show.validate()
                .iter()
                .any(|problem| problem.contains("number used twice")),
            "a duplicate on one page is not"
        );
        show.executors.pop();

        show.executors.push(executor(9, 2));
        assert!(
            show.validate()
                .iter()
                .any(|problem| problem.contains("page 9 is not in the show")),
            "every executor names a stored page"
        );
    }
}
