//! Structured listings shared by every front end.
//!
//! The terminal shell formats its windows from these rows through the command
//! line; the desktop GUI renders the same rows directly. Keeping the rows here
//! means a pane cannot invent a column or a second interpretation of the show:
//! if the GUI needs a value, the engine produces it and the CLI listing grows
//! it too.
//!
//! A listing is a *snapshot of values*, never a handle into the engine. Every
//! field is owned so the UI can drop the engine lock before drawing.

use crate::color::Rgb;
use crate::fixture_type::{Channel, SetSelector};
use crate::preset::pool_rank;
use crate::render::ValueSource;
use crate::show::{Invert, RigPosition};

/// One selectable set of a discrete channel, in DMX order.
///
/// `level` is the normalised midpoint of the set: an `At <attribute> <level>`
/// command with this level selects the set, so an encoder bar can use the same
/// command language as the command line.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetSet {
    pub name: String,
    pub level: f64,
}

/// One parameter value on the Fixture Sheet, in the attribute's own terms.
///
/// `text` is what the desk reads: a position in degrees (`-45°`), an intensity
/// in percent (`50%`), or the named set a discrete channel is in (`Blue`,
/// `Gobo 2`). The CLI and the GUI print the same string. `level` is the
/// normalised rendered level behind that text, and `sets` describes the
/// channel's named sets when it is discrete, so a widget can step through
/// them without a second reading of the show.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetValue {
    /// The value in the attribute's own unit, e.g. `-45°`, `50%` or `Blue`.
    pub text: String,
    /// The normalised rendered level behind `text`, 0..=1.
    pub level: f64,
    /// Named sets in DMX order for a discrete channel; empty otherwise.
    pub sets: Vec<SheetSet>,
    /// Index in `sets` of the set the base level is in, when it names a set.
    /// The encoder wheel follows this, so an effect never moves its set.
    pub current_set: Option<usize>,
    /// The value in the attribute's own unit before effects, intensity masters
    /// and blackout. A wheel that writes back to the programmer steps from
    /// here, so an effect or a master position does not change the value it
    /// edits.
    pub base_text: String,
    /// The normalised base level behind `base_text`, 0..=1.
    pub base_level: f64,
}

impl SheetValue {
    /// Read one rendered level through a channel, using the unit its attribute
    /// declares.
    ///
    /// A channel with several named sets reads as the set it is in, because
    /// that is what an operator would set. Otherwise the level is read through
    /// the channel's functions, so the middle of a -270..270 pan reads `0°`
    /// rather than `50%` and a descending range follows its DMX direction. A
    /// channel with no functions has no physical scale, so the normalised level
    /// stays a percentage.
    pub fn from_level(level: f64, channel: &Channel, unit: &str) -> Self {
        Self::from_levels(level, level, channel, unit)
    }

    /// Read a rendered level and the programmer-level base it came from.
    /// Effects, intensity masters and blackout change only `level`;
    /// `base_text` and `base_level` stay what a command edits.
    pub fn from_levels(rendered: f64, base: f64, channel: &Channel, unit: &str) -> Self {
        let level = clamp_level(rendered);
        let base_level = clamp_level(base);
        let sets: Vec<SheetSet> = if channel.is_discrete() {
            channel
                .sets()
                .filter_map(|(index, function)| {
                    channel
                        .level_for_set(SetSelector::Index(index))
                        .map(|level| SheetSet {
                            name: function.name.clone(),
                            level,
                        })
                })
                .collect()
        } else {
            Vec::new()
        };
        // The encoder edits the base level, so its current set follows that
        // level; an effect or playback look never moves the wheel's set.
        let current_set = if sets.is_empty() {
            None
        } else {
            channel.discrete_set_at(base_level).and_then(|set| {
                channel
                    .sets()
                    .find(|(_, function)| std::ptr::eq(*function, set))
                    .map(|(index, _)| index - 1)
            })
        };
        Self {
            text: read_level(level, channel, unit),
            level,
            sets,
            current_set,
            base_text: read_level(base_level, channel, unit),
            base_level,
        }
    }
}

fn clamp_level(level: f64) -> f64 {
    if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The operator-facing reading of one normalised level. Shared by the rendered
/// text and the unmastered base text, so both use the attribute's own sets,
/// physical range and unit.
fn read_level(level: f64, channel: &Channel, unit: &str) -> String {
    let percent = (level * 100.0).round().clamp(0.0, 100.0) as u8;
    if let Some(set) = channel.discrete_set_at(level) {
        return set.name.clone();
    }
    match channel.physical_at_level(level) {
        Some(physical) => measurement(physical, unit),
        None => format!("{percent}%"),
    }
}

/// A physical value with its unit symbol: `-45°`, `35°`, `50%`, `3200K`.
fn measurement(value: f64, unit: &str) -> String {
    let value = if value.abs() < 0.05 { 0.0 } else { value };
    let number = if (value - value.round()).abs() < 0.05 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    format!("{number}{}", unit_suffix(unit))
}

/// How a profile's unit reads after a value. A unit the desk does not know
/// keeps its own spelling, with a space so a word stays legible.
fn unit_suffix(unit: &str) -> String {
    let trimmed = unit.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let symbol = match trimmed.to_ascii_lowercase().as_str() {
        "degree" | "degrees" | "deg" | "°" => "°",
        "percent" | "percentage" | "%" => "%",
        "kelvin" | "k" => "K",
        "millimeter" | "millimetre" | "mm" => "mm",
        "meter" | "metre" | "m" => "m",
        "second" | "seconds" | "s" => "s",
        "hertz" | "hz" => "Hz",
        "decibel" | "db" => "dB",
        "pixel" | "pixels" | "px" => "px",
        "radian" | "radians" | "rad" => "rad",
        "revolution" | "revolutions" | "rev" => "rev",
        "candela" | "cd" => "cd",
        "lumen" | "lm" => "lm",
        "lux" | "lx" => "lx",
        "volt" | "v" => "V",
        "ampere" | "amp" | "a" => "A",
        "watt" | "w" => "W",
        "ohm" | "Ω" => "Ω",
        "newton" | "n" => "N",
        "kilogram" | "kg" => "kg",
        "gram" | "g" => "g",
        "none" | "no unit" => "",
        _ => return format!(" {trimmed}"),
    };
    symbol.to_string()
}

/// One attribute cell on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetCell {
    /// `P`, `Pb`, `H` or `-`.
    pub source: ValueSource,
    /// Technical attribute name, e.g. `ColorAdd_R`. Fixture-sheet columns are
    /// keyed by this, so modes that name the same attribute share a column.
    pub key: String,
    /// Preset pool the attribute belongs to, e.g. `Color`; columns sort by it.
    pub pool: String,
    /// Pretty attribute name, e.g. `Dimmer` or `Red`.
    pub attribute: String,
    /// The value in the attribute's own unit.
    pub value: SheetValue,
}

impl SheetCell {
    /// The one cell formatter `Sheet` prints with.
    pub fn label(&self) -> String {
        format!(
            "{} {} {}",
            self.source.label(),
            self.attribute,
            self.value.text
        )
    }
}

/// One fixture row on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetRow {
    pub number: u16,
    pub name: String,
    pub type_key: String,
    pub mode: String,
    pub universe: u16,
    pub address: u16,
    /// Patch inverts stored on the fixture.
    pub invert: Invert,
    pub cells: Vec<SheetCell>,
    /// Why the fixture's mode could not be read, if it could not.
    pub error: Option<String>,
}

/// One fixture as the 3D Viewer draws it.
///
/// The position is the saved stage placement; the look is read from the same
/// rendered levels the Fixture Sheet shows, so the viewer cannot disagree with
/// the desk about pan, tilt, dimmer, colour or beam angle. Angles are centred
/// on their channel's physical midpoint, which makes `0` the neutral direction
/// for both symmetric ranges such as -270..270 and imported 0..540 profiles.
#[derive(Debug, Clone, PartialEq)]
pub struct RigFixture {
    pub number: u16,
    pub position: RigPosition,
    /// Degrees from the neutral pan position, positive stage left.
    pub pan_degrees: f64,
    /// Degrees from the neutral tilt position, positive upwards.
    pub tilt_degrees: f64,
    /// 0..=1 rendered dimmer. A mode without a dimmer is fully on.
    pub dimmer: f64,
    /// Rendered sRGB colour; neutral grey when the mode has no colour system.
    pub color: Rgb,
    /// The same colour converted once to linear light for additive rendering.
    pub color_linear: [f64; 3],
    /// Full beam angle in degrees: zoom or beam angle, else 20.
    pub beam_degrees: f64,
    /// Normalised 0..=1 focus when the mode has a Focus channel. `None`
    /// means the beam stays sharp at its surface hit.
    pub focus: Option<f64>,
    /// Active gobo pattern ID, or `None` for an open gate.
    pub gobo: Option<String>,
    /// Lens optics from the fixture type.
    pub optics: crate::fixture_type::Optics,
    /// Why the fixture's mode could not be read, if it could not.
    pub error: Option<String>,
}

impl SheetRow {
    /// `1.001`, the patch address as the console prints it.
    pub fn patch(&self) -> String {
        patch_text(self.universe, self.address)
    }

    /// The per-attribute column: cells, or the mode error.
    pub fn output(&self) -> String {
        match &self.error {
            Some(error) => error.clone(),
            None => self
                .cells
                .iter()
                .map(SheetCell::label)
                .collect::<Vec<_>>()
                .join("  "),
        }
    }
}

/// `1.001`, a patch address as the console prints it.
fn patch_text(universe: u16, address: u16) -> String {
    format!("{universe}.{address:03}")
}

/// One parameter column on the Fixture Sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetColumn {
    /// Technical attribute name, e.g. `ColorAdd_R`.
    pub key: String,
    /// Display name from the first mode that declares the attribute.
    pub label: String,
    /// Preset pool from that first mode, e.g. `Color`; sets the column order.
    pub pool: String,
}

impl SheetColumn {
    fn matches(&self, cell: &SheetCell) -> bool {
        self.key.eq_ignore_ascii_case(&cell.key)
    }
}

/// One fixture on the Fixture Sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetTableRow {
    pub number: u16,
    pub name: String,
    pub universe: u16,
    pub address: u16,
    /// One value per column. `None` means this fixture's mode does not have
    /// that attribute.
    pub values: Vec<Option<SheetValue>>,
    /// Why the fixture's mode could not be read, if it could not: the row has
    /// no parameters then, and says so rather than looking empty.
    pub error: Option<String>,
}

impl SheetTableRow {
    /// `1.001`, the patch address as the console prints it.
    pub fn patch(&self) -> String {
        patch_text(self.universe, self.address)
    }
}

/// Every patched fixture as one row and every attribute the show uses as one
/// column. Folded once per snapshot from the same `SheetRow`s the Patch window
/// uses, so a front end paints without grouping or a second interpretation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SheetTable {
    pub columns: Vec<SheetColumn>,
    pub rows: Vec<SheetTableRow>,
}

impl SheetTable {
    /// Build the grid from sheet rows: the union of their attributes, ordered
    /// by preset pool (intensity, position, colour, gobo, beam, focus,
    /// control, shapers, then the rest) and, inside a pool, by the order the
    /// rig first declares them.
    pub fn from_rows(rows: &[SheetRow]) -> Self {
        let mut columns: Vec<SheetColumn> = Vec::new();
        for row in rows {
            for cell in &row.cells {
                if !columns.iter().any(|column| column.matches(cell)) {
                    columns.push(SheetColumn {
                        key: cell.key.clone(),
                        label: cell.attribute.clone(),
                        pool: cell.pool.clone(),
                    });
                }
            }
        }
        // The sort is stable, so attributes of one pool keep the order the rig
        // declares them in.
        columns.sort_by_key(|column| pool_rank(&column.pool));
        let rows = rows
            .iter()
            .map(|row| SheetTableRow {
                number: row.number,
                name: row.name.clone(),
                universe: row.universe,
                address: row.address,
                error: row.error.clone(),
                values: columns
                    .iter()
                    .map(|column| {
                        row.cells
                            .iter()
                            .find(|cell| column.matches(cell))
                            .map(|cell| cell.value.clone())
                    })
                    .collect(),
            })
            .collect();
        Self { columns, rows }
    }
}

/// A running cue, as a row sees it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RowRun {
    /// 0..=1 through the fade.
    pub progress: f64,
    pub paused: bool,
    pub done: bool,
}

/// How a cue starts, structured for a sheet that edits it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CueTriggerKind {
    Go,
    Follow,
    Time,
}

impl CueTriggerKind {
    pub fn label(self) -> &'static str {
        match self {
            CueTriggerKind::Go => "Go",
            CueTriggerKind::Follow => "Follow",
            CueTriggerKind::Time => "Time",
        }
    }
}

/// One cue on the playback pane.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackRow {
    pub sequence: u16,
    pub sequence_name: String,
    pub cue: f64,
    pub cue_name: String,
    /// The trigger as one formatted phrase, e.g. `Follow 1.5s`.
    pub trigger: String,
    /// The trigger's kind, so a sheet can edit it without parsing the phrase.
    pub trigger_kind: CueTriggerKind,
    /// Seconds for `Follow` and `Time`; kept on `Go` cues too.
    pub trigger_time: f64,
    pub fade: f64,
    pub delay: f64,
    pub mib: bool,
    pub blocked: bool,
    /// Stored delta values in the cue.
    pub values: usize,
    /// Set when this cue is the one a sequence or executor playback is on.
    pub running: Option<RowRun>,
    /// True for the current cue of the active (main) sequence. This is the row
    /// the Sequence Sheet highlights.
    pub active: bool,
}

/// One pool entry: a sequence, typed preset, multi-type preset, group, world,
/// filter or effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolRow {
    /// `Sequence`, `Preset` (a typed feature pool), `MultiPreset` (the separate
    /// Presets pool), `Group`, `World`, `Filter` or `Effect`.
    pub kind: String,
    pub number: u16,
    pub name: String,
    /// Fixtures, features or rate, depending on the kind.
    pub detail: String,
    /// Active on the desk (world, filter) or running (effect).
    pub active: bool,
}

/// What a timecode row describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimecodeRowKind {
    /// A timecode show's summary line.
    Show,
    Event,
    Marker,
}

impl TimecodeRowKind {
    pub fn label(self) -> &'static str {
        match self {
            TimecodeRowKind::Show => "Show",
            TimecodeRowKind::Event => "Event",
            TimecodeRowKind::Marker => "Marker",
        }
    }
}

/// One timecode show, event or marker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimecodeRow {
    pub kind: TimecodeRowKind,
    pub timecode: u16,
    /// The show name on a summary row, the track name on an event row.
    pub name: String,
    /// 0 on summary and marker rows.
    pub track: u8,
    pub at: String,
    pub action: String,
}

/// One fixture type in the patch library, with its modes and channel layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureTypeRow {
    /// `Manufacturer Name`, the key a `Patch` command takes.
    pub key: String,
    pub manufacturer: String,
    pub name: String,
    pub description: String,
    pub modes: Vec<FixtureModeRow>,
}

/// One mode of a fixture type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureModeRow {
    pub name: String,
    pub footprint: u16,
    pub channels: Vec<FixtureChannelRow>,
}

/// One DMX slot of a mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureChannelRow {
    pub offset: u16,
    pub fine_offset: Option<u16>,
    pub attribute: String,
}

/// Every listing a front end draws, produced at one instant under one lock.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listings {
    pub sheet: Vec<SheetRow>,
    /// The same fixtures folded into the Fixture Sheet's one table.
    pub sheet_table: SheetTable,
    /// The patched rig in stage space, for the 3D Viewer.
    pub rig: Vec<RigFixture>,
    pub types: Vec<FixtureTypeRow>,
    /// The sequence bare `Go`, `Go-` and `Go Cue` play, and the one the
    /// Sequence Sheet shows. Always set when the show has any sequence.
    pub active_sequence: Option<u16>,
    pub playback: Vec<PlaybackRow>,
    pub pools: Vec<PoolRow>,
    /// Feature pools of the typed preset pools that the loaded fixture types
    /// can fill, in alphabetical order. A front end adds the pool of any
    /// stored typed preset and shows one typed preset window for each.
    pub preset_pools: Vec<String>,
    pub timecode: Vec<TimecodeRow>,
    /// The same lines `Status` prints, in the same order.
    pub status: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_type::ChannelFunction;

    fn cell(pool: &str, key: &str, label: &str, level: u8) -> SheetCell {
        SheetCell {
            source: ValueSource::Programmer,
            key: key.into(),
            pool: pool.into(),
            attribute: label.into(),
            value: SheetValue {
                text: format!("{level}%"),
                level: f64::from(level) / 100.0,
                sets: Vec::new(),
                current_set: None,
                base_text: format!("{level}%"),
                base_level: f64::from(level) / 100.0,
            },
        }
    }

    fn function(name: &str, dmx_from: u8, dmx_to: u8, from: f64, to: f64) -> ChannelFunction {
        ChannelFunction {
            name: name.into(),
            dmx_from,
            dmx_to,
            physical_from: from,
            physical_to: to,
            gobo: None,
        }
    }

    fn channel(attribute: &str, functions: Vec<ChannelFunction>) -> Channel {
        Channel {
            offset: 1,
            fine_offset: None,
            attribute: attribute.into(),
            default_raw: 0,
            functions,
        }
    }

    #[test]
    fn a_sheet_value_reads_the_attribute_not_the_normalised_level() {
        let pan = channel("Pan", vec![function("Pan", 0, 255, -270.0, 270.0)]);
        assert_eq!(SheetValue::from_level(0.0, &pan, "Degree").text, "-270°");
        assert_eq!(SheetValue::from_level(0.5, &pan, "Degree").text, "0°");
        assert_eq!(SheetValue::from_level(1.0, &pan, "Degree").text, "270°");
        assert_eq!(
            SheetValue::from_level(2.0, &pan, "Degree").text,
            "270°",
            "a level outside the range clamps"
        );
        assert_eq!(SheetValue::from_level(0.25, &pan, "Degree").text, "-135°");
        let mut fine_pan = pan.clone();
        fine_pan.fine_offset = Some(2);
        assert_eq!(
            SheetValue::from_level(0.5, &fine_pan, "Degree").text,
            "0°",
            "16-bit pan keeps its middle"
        );

        let descending = channel("Zoom", vec![function("Zoom", 0, 255, 45.0, 10.0)]);
        assert_eq!(
            SheetValue::from_level(0.0, &descending, "Degree").text,
            "45°",
            "a descending range follows its DMX direction"
        );
        assert_eq!(
            SheetValue::from_level(1.0, &descending, "Degree").text,
            "10°"
        );

        let dimmer = channel("Dimmer", vec![function("Dimmer", 0, 255, 0.0, 100.0)]);
        assert_eq!(SheetValue::from_level(0.5, &dimmer, "Percent").text, "50%");
        assert_eq!(
            SheetValue::from_level(0.5, &channel("Bare", Vec::new()), "Degree").text,
            "50%",
            "a channel without functions has no physical scale"
        );
    }

    #[test]
    fn a_discrete_channel_reads_as_its_named_set() {
        let wheel = channel(
            "ColorWheel1",
            vec![
                function("Open", 0, 15, 0.0, 15.0),
                function("Blue", 16, 31, 16.0, 31.0),
                function("Red", 32, 47, 32.0, 47.0),
            ],
        );
        assert_eq!(SheetValue::from_level(0.0, &wheel, "Percent").text, "Open");
        let red = wheel.level_for_set(SetSelector::Name("Red")).unwrap();
        let value = SheetValue::from_level(red, &wheel, "Percent");
        assert_eq!(value.text, "Red");
        assert_eq!(value.level, red);
        assert_eq!(
            value
                .sets
                .iter()
                .map(|set| set.name.as_str())
                .collect::<Vec<_>>(),
            ["Open", "Blue", "Red"]
        );
        assert_eq!(value.current_set, Some(2));
        assert_eq!(
            value.sets[2].level,
            wheel.level_for_set(SetSelector::Name("Red")).unwrap(),
            "each set carries the level that selects it"
        );
        let blue = wheel.level_for_set(SetSelector::Name("Blue")).unwrap();
        assert_eq!(
            SheetValue::from_level(blue, &wheel, "Percent").current_set,
            Some(1)
        );

        let zoom = channel("Zoom", vec![function("Zoom", 0, 255, 10.0, 60.0)]);
        let zoom = SheetValue::from_level(0.0, &zoom, "Degree");
        assert_eq!(
            zoom.text, "10°",
            "one continuous band is a measurement, not a set name"
        );
        assert!(zoom.sets.is_empty());
        assert_eq!(zoom.current_set, None);
        assert_eq!(zoom.level, 0.0);
    }

    fn row(number: u16, name: &str, cells: Vec<SheetCell>) -> SheetRow {
        SheetRow {
            number,
            name: name.into(),
            type_key: "Generic".into(),
            mode: "1ch".into(),
            universe: 1,
            address: number,
            invert: Invert::default(),
            cells,
            error: None,
        }
    }

    #[test]
    fn the_sheet_table_unions_attributes_in_desk_order() {
        let rows = vec![
            row(
                1,
                "Wash",
                vec![
                    cell("Position", "Pan", "Pan", 50),
                    cell("Dimmer", "Dimmer", "Dimmer", 100),
                    cell("Color", "ColorAdd_R", "Red", 0),
                    cell("Gobo", "Gobo", "Gobo", 25),
                ],
            ),
            row(
                2,
                "Par",
                vec![
                    cell("Dimmer", "Dimmer", "Dimmer", 80),
                    cell("Color", "ColorAdd_R", "Red", 60),
                    cell("Color", "ColorAdd_G", "Green", 0),
                ],
            ),
        ];
        let table = SheetTable::from_rows(&rows);
        let labels: Vec<&str> = table
            .columns
            .iter()
            .map(|column| column.label.as_str())
            .collect();
        assert_eq!(labels, ["Dimmer", "Pan", "Red", "Green", "Gobo"]);
        fn texts(values: &[Option<SheetValue>]) -> Vec<Option<&str>> {
            values
                .iter()
                .map(|value| value.as_ref().map(|value| value.text.as_str()))
                .collect()
        }
        assert_eq!(
            texts(&table.rows[0].values),
            [Some("100%"), Some("50%"), Some("0%"), None, Some("25%")]
        );
        assert_eq!(
            texts(&table.rows[1].values),
            [Some("80%"), None, Some("60%"), Some("0%"), None]
        );
        assert_eq!(table.rows[1].patch(), "1.002");
    }

    #[test]
    fn one_attribute_is_one_column_whatever_its_pretty_name() {
        let rows = vec![
            row(1, "Wash", vec![cell("Color", "ColorAdd_R", "Red", 10)]),
            row(2, "Spot", vec![cell("Color", "ColorAdd_R", "Colour 1", 20)]),
        ];
        let table = SheetTable::from_rows(&rows);
        assert_eq!(table.columns.len(), 1);
        assert_eq!(table.columns[0].label, "Red");
        assert_eq!(table.rows[1].values[0].as_ref().unwrap().text, "20%");
    }
}
