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

use crate::palette::pool_rank;
use crate::render::ValueSource;
use crate::show::Invert;

/// One attribute cell on the sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetCell {
    /// `P`, `Pb`, `H` or `-`.
    pub source: ValueSource,
    /// Technical attribute name, e.g. `ColorAdd_R`. Fixture-sheet columns are
    /// keyed by this, so modes that name the same attribute share a column.
    pub key: String,
    /// Palette pool the attribute belongs to, e.g. `Color`; columns sort by it.
    pub pool: String,
    /// Pretty attribute name, e.g. `Dimmer` or `Red`.
    pub attribute: String,
    /// 0..=100, the rendered level.
    pub level: u8,
}

impl SheetCell {
    /// The one cell formatter `Sheet` prints with.
    pub fn label(&self) -> String {
        format!("{} {} {}%", self.source.label(), self.attribute, self.level)
    }
}

/// One fixture row on the sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// Palette pool from that first mode, e.g. `Color`; sets the column order.
    pub pool: String,
}

impl SheetColumn {
    fn matches(&self, cell: &SheetCell) -> bool {
        self.key.eq_ignore_ascii_case(&cell.key)
    }
}

/// One fixture on the Fixture Sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetTableRow {
    pub number: u16,
    pub name: String,
    pub universe: u16,
    pub address: u16,
    /// One level per column, 0..=100. `None` means this fixture's mode does
    /// not have that attribute.
    pub levels: Vec<Option<u8>>,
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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetTable {
    pub columns: Vec<SheetColumn>,
    pub rows: Vec<SheetTableRow>,
}

impl SheetTable {
    /// Build the grid from sheet rows: the union of their attributes, ordered
    /// by palette pool (intensity, position, colour, gobo, beam, then the rest)
    /// and, inside a pool, by the order the rig first declares them.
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
                levels: columns
                    .iter()
                    .map(|column| {
                        row.cells
                            .iter()
                            .find(|cell| column.matches(cell))
                            .map(|cell| cell.level)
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

/// One cue on the playback pane.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackRow {
    pub sequence: u16,
    pub sequence_name: String,
    pub cue: f64,
    pub cue_name: String,
    pub trigger: String,
    pub fade: f64,
    pub delay: f64,
    pub mib: bool,
    pub blocked: bool,
    /// Stored delta values in the cue.
    pub values: usize,
    /// Set when this cue is the one a sequence or executor playback is on.
    pub running: Option<RowRun>,
}

/// One pool entry: a palette, group, world, filter or effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolRow {
    /// `Palette`, `Group`, `World`, `Filter` or `Effect`.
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
    pub types: Vec<FixtureTypeRow>,
    pub playback: Vec<PlaybackRow>,
    pub pools: Vec<PoolRow>,
    pub timecode: Vec<TimecodeRow>,
    /// The same lines `Status` prints, in the same order.
    pub status: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(pool: &str, key: &str, label: &str, level: u8) -> SheetCell {
        SheetCell {
            source: ValueSource::Programmer,
            key: key.into(),
            pool: pool.into(),
            attribute: label.into(),
            level,
        }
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
        assert_eq!(
            table.rows[0].levels,
            [Some(100), Some(50), Some(0), None, Some(25)]
        );
        assert_eq!(
            table.rows[1].levels,
            [Some(80), None, Some(60), Some(0), None]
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
        assert_eq!(table.rows[1].levels, [Some(20)]);
    }
}
