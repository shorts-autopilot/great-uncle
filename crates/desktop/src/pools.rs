//! Data pools as numbered slots on a square grid.
//!
//! Every pool is a numbered list of slots. A slot that holds an object is a
//! lighter tile that shows the object's name; a slot without an object is a
//! dark, blank tile. Clicking an object tile recalls it: a preset goes to the
//! programmer, a group is selected, a world or filter switches on or off, an
//! effect starts or stops and a sequence becomes the active sequence. When the
//! command line has `Store` in it, a click on any tile saves the programmer or
//! the selection into that slot, and a dialog asks for the object's name
//! first.
//!
//! A preset window shows one type: the eight feature windows (`Dimmer` …
//! `Shapers`) and `Dynamic`, which follows the Encoder Bar tab. The `Presets`
//! window is one multi-type pool: one tile holds every feature pool stored at
//! that preset number. Every pool window is one bare grid of cells that match
//! the workspace background grid; the grid is endless and shows the cells that
//! fit the window size, reflowing rows on resize. The Pools window stacks the
//! pools as bands.
//!
//! This module is headless: it holds the pool descriptions, the grid geometry
//! and the commands a tile click or a store dialog produces, so all of it can
//! be tested without egui, the engine or a window.

use openlight_app::PoolRow;

use crate::encoder::EncoderTab;
use crate::input::quote_arg;
use crate::model::delete_command;
use crate::workspace::{WindowKind, COLUMNS, ROWS};

/// The eight feature preset pools in desk order, the same order as the Encoder
/// Bar tabs.
pub const PRESET_POOLS: [&str; 8] = [
    "Dimmer", "Position", "Gobo", "Color", "Beam", "Focus", "Control", "Shapers",
];

/// Gap between a band header block and its tile grid, in points.
pub const POOL_HEADER_GAP: f32 = 4.0;
/// Vertical space between two pool bands.
pub const POOL_BAND_GAP: f32 = 6.0;
/// Width of the band header block left of the tile grid.
pub const POOL_HEADER_WIDTH: f32 = 92.0;
/// The most tile numbers a pool grid holds: one for every number a `u16`
/// holds. The grid is endless for the operator: these are all the slots a pool
/// can address, and scrolling reaches every one of them.
pub const POOL_SLOTS: usize = u16::MAX as usize;
/// Seam between two tiles, in points. Tiles fill one background grid cell
/// each, so they sit almost seamlessly in the window.
pub const POOL_GRID_GAP: f32 = 2.0;

/// Whether the command line carries the `Store` keyword, so a click on a pool
/// tile stores into that slot instead of recalling it. The whole word counts
/// wherever it sits in the line, in any letter case.
pub fn store_pending(line: &str) -> bool {
    line.split_whitespace()
        .any(|word| word.eq_ignore_ascii_case("store"))
}

/// One numbered data pool.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Pool {
    /// One feature of the preset pool, e.g. `Color`.
    Presets {
        feature: String,
    },
    /// Every preset number as one multi-type pool: one tile holds every
    /// feature pool stored at that number.
    AllPresets,
    Sequences,
    Groups,
    Worlds,
    Filters,
    Effects,
}

impl Pool {
    /// The `PoolRow.kind` value of this pool.
    pub fn row_kind(&self) -> &'static str {
        match self {
            Pool::Presets { .. } | Pool::AllPresets => "Preset",
            Pool::Sequences => "Sequence",
            Pool::Groups => "Group",
            Pool::Worlds => "World",
            Pool::Filters => "Filter",
            Pool::Effects => "Effect",
        }
    }

    /// The pool's name in a band header: `Dimmer`, `Groups`, …
    pub fn title(&self) -> &str {
        match self {
            Pool::Presets { feature } => feature,
            Pool::AllPresets => "Presets",
            Pool::Sequences => "Sequences",
            Pool::Groups => "Groups",
            Pool::Worlds => "Worlds",
            Pool::Filters => "Filters",
            Pool::Effects => "Effects",
        }
    }

    /// Whether a listing row belongs to this pool.
    pub fn contains(&self, row: &PoolRow) -> bool {
        row.kind == self.row_kind()
            && match self {
                Pool::Presets { feature } => row.detail.eq_ignore_ascii_case(feature),
                _ => true,
            }
    }

    /// Whether an object in this pool can be deleted from its slot.
    /// Sequences have no delete command.
    pub fn deletable(&self) -> bool {
        !matches!(self, Pool::Sequences)
    }

    /// The command clicking an object tile runs: apply a preset to the
    /// programmer, select a group or sequence, switch a world or filter on or
    /// off, or start or stop an effect.
    pub fn recall_command(&self, row: &PoolRow) -> String {
        let number = row.number;
        match self {
            Pool::Presets { feature } => format!("At Preset {feature} {number}"),
            Pool::AllPresets => format!("At Preset {number}"),
            Pool::Sequences => format!("Sequence {number} Select"),
            Pool::Groups => format!("Group {number}"),
            Pool::Worlds => {
                if row.active {
                    "World All".to_string()
                } else {
                    format!("World {number}")
                }
            }
            Pool::Filters => {
                if row.active {
                    "Filter All".to_string()
                } else {
                    format!("Filter {number}")
                }
            }
            Pool::Effects => {
                if row.active {
                    format!("Effect {number} Off")
                } else {
                    format!("Effect {number} On")
                }
            }
        }
    }

    /// The small line above the pool name in a band header: `Preset Pool` for
    /// the multi-type Presets band, `Data Pool` for the rest.
    pub fn caption(&self) -> String {
        match self {
            Pool::Presets { .. } => "Preset".to_string(),
            Pool::AllPresets => "Preset Pool".to_string(),
            _ => "Data Pool".to_string(),
        }
    }

    /// The command that deletes the object in one slot.
    pub fn delete_command(&self, number: u16) -> String {
        match self {
            Pool::Presets { feature } => delete_command("Preset", number, feature),
            Pool::AllPresets => delete_command("Preset", number, ""),
            _ => delete_command(self.row_kind(), number, ""),
        }
    }

    /// The command `Store` runs for one slot: it captures the programmer (a
    /// preset, or cue 1 of a sequence), the selection (a group or world), the
    /// chosen features (a filter) or the engine defaults (an effect), and
    /// names the object. An empty name stores an unnamed object or keeps the
    /// stored name.
    pub fn store_command(
        &self,
        number: u16,
        name: &str,
        features: &[String],
    ) -> Result<String, String> {
        let name = name.trim();
        let named = if name.is_empty() {
            String::new()
        } else {
            format!(" {}", quote_arg(name))
        };
        match self {
            Pool::Presets { feature } => Ok(format!("Store Preset {feature} {number}{named}")),
            Pool::AllPresets => Ok(format!("Store Preset {number}{named}")),
            Pool::Groups => Ok(format!("Store Group {number}{named}")),
            Pool::Worlds => Ok(format!("Store World {number}{named}")),
            Pool::Effects => Ok(format!("Store Effect {number}{named}")),
            Pool::Sequences => Ok(format!("Store Cue 1{named} Sequence {number}")),
            Pool::Filters => {
                if features.is_empty() {
                    return Err("Pick at least one feature for the filter.".to_string());
                }
                let list = features.join(" ");
                Ok(format!("Store Filter {number}{named} {list}"))
            }
        }
    }
}

/// The feature pools a new filter can allow: the pools the loaded fixture
/// types declare, in desk order. The engine refuses a filter that names any
/// other pool, so the dialog does not offer one.
pub fn filter_choices(known: &[String]) -> Vec<String> {
    preset_features(known, &[])
        .into_iter()
        .filter(|feature| {
            known
                .iter()
                .any(|pool| pool.trim().eq_ignore_ascii_case(feature))
        })
        .collect()
}

/// Every preset pool band to show: the eight desk pools in desk order, then
/// any other pool the show knows or a stored preset uses, alphabetically.
pub fn preset_features(known: &[String], pools: &[PoolRow]) -> Vec<String> {
    let mut features: Vec<String> = PRESET_POOLS.iter().map(|name| name.to_string()).collect();
    let mut extra: Vec<String> = Vec::new();
    for name in known.iter().chain(
        pools
            .iter()
            .filter(|row| row.kind == "Preset")
            .map(|row| &row.detail),
    ) {
        let name = name.trim();
        if name.is_empty()
            || features
                .iter()
                .any(|feature| feature.eq_ignore_ascii_case(name))
            || extra
                .iter()
                .any(|feature| feature.eq_ignore_ascii_case(name))
        {
            continue;
        }
        extra.push(name.to_string());
    }
    extra.sort_by_key(|name| name.to_lowercase());
    features.extend(extra);
    features
}

/// The preset feature pool a one-type preset window shows, or `None` for every
/// other window. The eight fixed windows name their pool; `Dynamic` asks the
/// Encoder Bar tab.
pub fn preset_window_feature(kind: WindowKind, encoder_tab: EncoderTab) -> Option<String> {
    match kind {
        WindowKind::Dimmer => Some("Dimmer".to_string()),
        WindowKind::Position => Some("Position".to_string()),
        WindowKind::Gobo => Some("Gobo".to_string()),
        WindowKind::Color => Some("Color".to_string()),
        WindowKind::Beam => Some("Beam".to_string()),
        WindowKind::Focus => Some("Focus".to_string()),
        WindowKind::Control => Some("Control".to_string()),
        WindowKind::Shapers => Some("Shapers".to_string()),
        WindowKind::Dynamic => Some(encoder_tab.title().to_string()),
        _ => None,
    }
}

/// Whether this window shows one pool as a single bare grid (no bands): the
/// eight feature preset windows, `Dynamic`, `Presets`, Groups, Worlds,
/// Filters and Effects.
pub fn is_pool_grid_window(kind: WindowKind) -> bool {
    preset_window_feature(kind, EncoderTab::Dimmer).is_some()
        || matches!(
            kind,
            WindowKind::Presets
                | WindowKind::Groups
                | WindowKind::Worlds
                | WindowKind::Filters
                | WindowKind::Effects
        )
}

/// The pool bands a window shows. A single-pool window (`Dimmer` … `Shapers`,
/// `Dynamic`, `Presets`, Groups, Worlds, Filters and Effects) shows exactly
/// one pool as one bare grid; the Pools window stacks the multi-type preset
/// pool first, then sequences, groups, worlds, filters and effects. Any other
/// window kind has no pool bands.
pub fn pool_bands(kind: WindowKind, encoder_tab: EncoderTab) -> Vec<Pool> {
    if let Some(feature) = preset_window_feature(kind, encoder_tab) {
        return vec![Pool::Presets { feature }];
    }
    match kind {
        WindowKind::Pools => vec![
            Pool::AllPresets,
            Pool::Sequences,
            Pool::Groups,
            Pool::Worlds,
            Pool::Filters,
            Pool::Effects,
        ],
        WindowKind::Presets => vec![Pool::AllPresets],
        WindowKind::Groups => vec![Pool::Groups],
        WindowKind::Worlds => vec![Pool::Worlds],
        WindowKind::Filters => vec![Pool::Filters],
        WindowKind::Effects => vec![Pool::Effects],
        _ => Vec::new(),
    }
}

/// One workspace background grid cell in points for a screen of this size.
pub fn pool_cell(screen_width: f32, screen_height: f32) -> (f32, f32) {
    (
        (screen_width / f32::from(COLUMNS)).max(1.0),
        (screen_height / f32::from(ROWS)).max(1.0),
    )
}

/// One tile of a pool grid relative to the grid's top-left corner:
/// `(x, y, width, height)`. The pitch is one background grid cell and the tile
/// is inset by half the seam.
pub fn grid_tile(column: usize, row: usize, cell: (f32, f32)) -> (f32, f32, f32, f32) {
    let inset = POOL_GRID_GAP / 2.0;
    (
        column as f32 * cell.0 + inset,
        row as f32 * cell.1 + inset,
        (cell.0 - POOL_GRID_GAP).max(1.0),
        (cell.1 - POOL_GRID_GAP).max(1.0),
    )
}

/// How many whole pool cells fit in a viewport of `width` × `height` at the
/// workspace background grid pitch. At least one column and one row fit.
pub fn fitted_cells(width: f32, height: f32, cell: (f32, f32)) -> (usize, usize) {
    let columns = ((width.max(0.0) + 0.01) / cell.0.max(1.0)).floor().max(1.0) as usize;
    let rows = ((height.max(0.0) + 0.01) / cell.1.max(1.0))
        .floor()
        .max(1.0) as usize;
    (columns, rows)
}

/// The layout of one pool window's grid.
///
/// The window shows the cells that fit its current size. With two rows or
/// more the tiles reflow into `columns` columns and as many rows as the slots
/// need, scrolling down only: numbers run 1, 2, 3 … across each row and
/// continue on the next. A window one cell tall is a single endless row that
/// scrolls across only, so its order never breaks. A resize recalculates the
/// columns and rows and the tiles re-fit the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoolGrid {
    /// Whole cells across the window.
    pub columns: usize,
    /// Whole cells down the window.
    pub rows: usize,
    /// One row tall: a single endless row that scrolls horizontally.
    pub single_row: bool,
    /// Scrollable content size in points.
    pub content: (f32, f32),
    /// Visible grid area in points: `columns` cells across and `rows` down.
    pub area: (f32, f32),
}

impl PoolGrid {
    /// Fit the grid to a window viewport of `width` × `height` points.
    pub fn fit(width: f32, height: f32, cell: (f32, f32)) -> Self {
        let (columns, rows) = fitted_cells(width, height, cell);
        let single_row = rows == 1;
        let area = (columns as f32 * cell.0, rows as f32 * cell.1);
        let content = if single_row {
            (POOL_SLOTS as f32 * cell.0, area.1)
        } else {
            let total_rows = POOL_SLOTS.div_ceil(columns);
            (area.0, total_rows as f32 * cell.1)
        };
        Self {
            columns,
            rows,
            single_row,
            content,
            area,
        }
    }

    /// The tile number at `column` in `row`, or `None` past the last slot.
    pub fn number(&self, column: usize, row: usize) -> Option<u16> {
        if self.single_row {
            if row != 0 || column >= POOL_SLOTS {
                return None;
            }
            return u16::try_from(column + 1).ok();
        }
        if column >= self.columns {
            return None;
        }
        let index = row.checked_mul(self.columns)?.checked_add(column + 1)?;
        if index > POOL_SLOTS {
            return None;
        }
        u16::try_from(index).ok()
    }

    /// The rows that intersect the content viewport `min_y..max_y`.
    pub fn visible_rows(&self, min_y: f32, max_y: f32, cell_height: f32) -> (usize, usize) {
        if self.single_row {
            return (0, 1);
        }
        let cell_height = cell_height.max(1.0);
        let total_rows = POOL_SLOTS.div_ceil(self.columns);
        let first = ((min_y.max(0.0) / cell_height).floor() as usize).min(total_rows);
        let last = ((((max_y - 0.01).max(0.0)) / cell_height).ceil() as usize).min(total_rows);
        (first, last.max(first))
    }

    /// The columns that intersect the content viewport `min_x..max_x`. Only
    /// the single-row grid scrolls across; a multi-row grid shows all its
    /// columns at once.
    pub fn visible_columns(&self, min_x: f32, max_x: f32, cell_width: f32) -> (usize, usize) {
        if !self.single_row {
            return (0, self.columns);
        }
        let cell_width = cell_width.max(1.0);
        let first = ((min_x.max(0.0) / cell_width).floor() as usize).min(POOL_SLOTS);
        let last = ((((max_x - 0.01).max(0.0)) / cell_width).ceil() as usize).min(POOL_SLOTS);
        (first, last.max(first))
    }
}

/// The tile rows a Pools-window band shows: every row that holds a stored
/// object, plus one row of empty tiles beyond it, and at least two rows for an
/// empty pool so there is always a dark tile to store into.
pub fn band_rows(highest: u16, columns: usize) -> usize {
    let columns = columns.max(1);
    let used = usize::from(highest).div_ceil(columns);
    (used + 1).max(2)
}

/// The object shown in one tile of a pool. A typed pool has at most one row
/// whose number is the slot. `AllPresets` combines every feature pool stored
/// at that number into one tile row: the label joins the stored names and the
/// detail lists the feature pools.
pub fn tile_row(pool: &Pool, pools: &[PoolRow], number: u16) -> Option<PoolRow> {
    let matching: Vec<&PoolRow> = pools
        .iter()
        .filter(|row| row.number == number && pool.contains(row))
        .collect();
    let first = *matching.first()?;
    if !matches!(pool, Pool::AllPresets) {
        return Some(first.clone());
    }
    Some(combined_preset_row(&matching, number))
}

/// One tile row for a multi-type preset number: its feature pools in desk
/// order, their stored names (or `-` when none has a name) and the features.
fn combined_preset_row(rows: &[&PoolRow], number: u16) -> PoolRow {
    let mut ordered: Vec<&PoolRow> = rows.to_vec();
    ordered.sort_by(|left, right| {
        let rank = |feature: &str| {
            PRESET_POOLS
                .iter()
                .position(|pool| pool.eq_ignore_ascii_case(feature))
                .unwrap_or(PRESET_POOLS.len())
        };
        rank(&left.detail)
            .cmp(&rank(&right.detail))
            .then_with(|| left.detail.to_lowercase().cmp(&right.detail.to_lowercase()))
            .then(left.number.cmp(&right.number))
    });
    let mut names: Vec<String> = Vec::new();
    let mut features: Vec<String> = Vec::new();
    for row in ordered {
        let feature = row.detail.trim();
        if !feature.is_empty() && !features.iter().any(|f| f.eq_ignore_ascii_case(feature)) {
            features.push(feature.to_string());
        }
        if let Some(name) = stored_name(row) {
            if !names.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                names.push(name.to_string());
            }
        }
    }
    PoolRow {
        kind: "Preset".into(),
        number,
        name: if names.is_empty() {
            "-".to_string()
        } else {
            names.join(" / ")
        },
        detail: features.join(", "),
        active: false,
    }
}

/// The row the Store and Delete dialogs see. For `AllPresets` a name is kept
/// only when every feature entry at that number has the same non-empty name;
/// otherwise the row is nameless, so a combined tile label (`Warm / Sunset`)
/// is never treated as the stored name.
pub fn dialog_row(pool: &Pool, row: &PoolRow, pools: &[PoolRow]) -> PoolRow {
    let mut row = row.clone();
    if matches!(pool, Pool::AllPresets) && shared_preset_name(pools, row.number).is_none() {
        row.name = "-".to_string();
    }
    row
}

/// The one non-empty name shared by every feature entry at a preset number,
/// or `None` when the entries are unnamed or their names differ.
pub fn shared_preset_name(pools: &[PoolRow], number: u16) -> Option<String> {
    let rows: Vec<&PoolRow> = pools
        .iter()
        .filter(|row| row.kind == "Preset" && row.number == number)
        .collect();
    let first = stored_name(rows.first()?)?;
    if rows
        .iter()
        .skip(1)
        .all(|row| stored_name(row).is_some_and(|other| other.eq_ignore_ascii_case(first)))
    {
        Some(first.to_string())
    } else {
        None
    }
}

/// The stored name of a pool object, or `None` when it has none. The pool
/// listing writes `-` for a nameless object.
pub fn stored_name(row: &PoolRow) -> Option<&str> {
    let name = row.name.trim();
    if name.is_empty() || name == "-" {
        None
    } else {
        Some(name)
    }
}

/// The text an occupied tile shows: the stored name, or the object's default
/// label when it has none.
pub fn tile_label(pool: &Pool, row: &PoolRow) -> String {
    match stored_name(row) {
        Some(name) => name.to_string(),
        None => match pool {
            Pool::Presets { feature } => format!("{feature} {}", row.number),
            _ => format!("{} {}", pool.row_kind(), row.number),
        },
    }
}

/// A pool object named the way the desk names it: `Preset Color 3 "Warm"`,
/// `Group 1 "Front"`, `Sequence 2`.
pub fn object_label(pool: &Pool, row: Option<&PoolRow>, number: u16) -> String {
    let kind = pool.row_kind();
    let base = match pool {
        Pool::Presets { feature } => format!("{kind} {feature} {number}"),
        _ => format!("{kind} {number}"),
    };
    match row.and_then(stored_name) {
        Some(name) => format!("{base} \"{name}\""),
        None => base,
    }
}

/// What clicking an object tile runs: the same command the desk uses to
/// recall, select, switch on or off, or start that object.
fn recall_hint(pool: &Pool, active: bool) -> &'static str {
    match pool {
        Pool::Presets { .. } => "Click to apply this preset to the programmer",
        Pool::AllPresets => "Click to apply every value stored in this preset to the programmer",
        Pool::Sequences => "Click to make this the active sequence",
        Pool::Groups => "Click to select this group",
        Pool::Worlds => {
            if active {
                "Click to turn the world off"
            } else {
                "Click to activate this world"
            }
        }
        Pool::Filters => {
            if active {
                "Click to turn the filter off"
            } else {
                "Click to activate this filter"
            }
        }
        Pool::Effects => {
            if active {
                "Click to stop the effect"
            } else {
                "Click to start the effect"
            }
        }
    }
}

/// Hover text for one tile: the object, its stored detail and what a click
/// does. `row` is `None` for an empty slot.
pub fn tile_tooltip(
    pool: &Pool,
    row: Option<&PoolRow>,
    number: u16,
    active: bool,
    storing: bool,
) -> String {
    let mut lines = Vec::new();
    match row {
        Some(row) => {
            lines.push(object_label(pool, Some(row), number));
            if !matches!(pool, Pool::Presets { .. }) {
                let detail = row.detail.trim();
                if !detail.is_empty() && detail != "-" {
                    lines.push(detail.to_string());
                }
            }
            if storing {
                if matches!(pool, Pool::Sequences) {
                    lines.push("Click to store cue 1 in this sequence".to_string());
                } else {
                    lines.push("Click to update this object".to_string());
                }
            } else {
                lines.push(recall_hint(pool, active).to_string());
            }
        }
        None => {
            let base = match pool {
                Pool::Presets { feature } => format!("Preset {feature} {number}"),
                _ => format!("{} {number}", pool.row_kind()),
            };
            lines.push(format!("{base} · empty"));
            if storing {
                if matches!(pool, Pool::Sequences) {
                    lines.push("Click to store cue 1 here".to_string());
                } else {
                    lines.push("Click to store here".to_string());
                }
            } else {
                lines.push(
                    "Empty slot · type Store in the command line, then click to fill it"
                        .to_string(),
                );
            }
        }
    }
    lines.join("\n")
}

/// The note in the Store dialog: what the command will capture.
pub fn store_note(pool: &Pool, existing: bool) -> String {
    if matches!(pool, Pool::Sequences) {
        return if existing {
            "Stores the programmer into cue 1 of this sequence; the name is the cue's name."
                .to_string()
        } else {
            "Stores a new sequence with cue 1 from the programmer; the name is the cue's name."
                .to_string()
        };
    }
    if matches!(pool, Pool::AllPresets) {
        let what =
            "Stores every value in the programmer for the selection across its feature pools.";
        return if existing {
            format!("{what} The stored preset is replaced.")
        } else {
            what.to_string()
        };
    }
    let what = match pool {
        Pool::Presets { feature } => {
            format!("Stores the {feature} values in the programmer for the selection.")
        }
        Pool::AllPresets => unreachable!("handled above"),
        Pool::Groups => "Stores the currently selected fixtures as a group.".to_string(),
        Pool::Worlds => "Stores the currently selected fixtures as a world.".to_string(),
        Pool::Filters => "Allows the selected feature pools.".to_string(),
        Pool::Effects => {
            "Stores an effect with the engine defaults: Dimmer, Sine, 1 Hz.".to_string()
        }
        Pool::Sequences => unreachable!("handled above"),
    };
    if existing {
        if matches!(pool, Pool::Effects) {
            format!("{what} The stored effect is replaced with these defaults.")
        } else {
            format!("{what} The stored object is replaced.")
        }
    } else {
        what
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: &str, number: u16, name: &str, detail: &str) -> PoolRow {
        PoolRow {
            kind: kind.into(),
            number,
            name: name.into(),
            detail: detail.into(),
            active: false,
        }
    }

    fn color() -> Pool {
        Pool::Presets {
            feature: "Color".into(),
        }
    }

    #[test]
    fn the_desk_pools_come_first_then_any_other_alphabetically() {
        let known = vec!["Beam".to_string(), "Custom".to_string()];
        let pools = vec![row("Preset", 1, "A", "Macro")];
        let features = preset_features(&known, &pools);
        assert_eq!(&features[..8], PRESET_POOLS);
        assert_eq!(&features[8..], ["Custom", "Macro"]);
    }

    #[test]
    fn the_presets_window_is_one_multi_type_pool_grid_without_bands() {
        assert_eq!(
            pool_bands(WindowKind::Presets, EncoderTab::Dimmer),
            [Pool::AllPresets],
            "the Presets window is one bare grid, not a stack of feature bands"
        );
        assert!(is_pool_grid_window(WindowKind::Presets));
    }

    #[test]
    fn the_pools_window_stacks_presets_first_then_the_data_pools() {
        let bands = pool_bands(WindowKind::Pools, EncoderTab::Dimmer);
        assert_eq!(
            bands,
            [
                Pool::AllPresets,
                Pool::Sequences,
                Pool::Groups,
                Pool::Worlds,
                Pool::Filters,
                Pool::Effects
            ]
        );
        assert_eq!(
            pool_bands(WindowKind::Groups, EncoderTab::Dimmer),
            [Pool::Groups]
        );
        assert_eq!(
            pool_bands(WindowKind::Effects, EncoderTab::Dimmer),
            [Pool::Effects]
        );
        assert!(pool_bands(WindowKind::Status, EncoderTab::Dimmer).is_empty());
        assert!(!is_pool_grid_window(WindowKind::Pools));
    }

    #[test]
    fn each_one_type_window_shows_only_its_own_preset_pool() {
        for (kind, feature) in [
            (WindowKind::Dimmer, "Dimmer"),
            (WindowKind::Position, "Position"),
            (WindowKind::Gobo, "Gobo"),
            (WindowKind::Color, "Color"),
            (WindowKind::Beam, "Beam"),
            (WindowKind::Focus, "Focus"),
            (WindowKind::Control, "Control"),
            (WindowKind::Shapers, "Shapers"),
        ] {
            assert!(is_pool_grid_window(kind));
            assert_eq!(
                pool_bands(kind, EncoderTab::Color),
                [Pool::Presets {
                    feature: feature.into()
                }],
                "{kind:?} shows only its own feature pool"
            );
        }
        assert!(is_pool_grid_window(WindowKind::Dynamic));
        assert_eq!(
            pool_bands(WindowKind::Dynamic, EncoderTab::Gobo),
            [Pool::Presets {
                feature: "Gobo".into()
            }],
            "Dynamic follows the Encoder Bar tab"
        );
        for kind in [
            WindowKind::Presets,
            WindowKind::Groups,
            WindowKind::Worlds,
            WindowKind::Filters,
            WindowKind::Effects,
        ] {
            assert!(is_pool_grid_window(kind), "{kind:?} is one bare pool grid");
        }
        assert!(!is_pool_grid_window(WindowKind::Pools));
        assert!(!is_pool_grid_window(WindowKind::SequenceSheet));
    }

    #[test]
    fn a_filter_offers_only_the_pools_the_fixture_types_declare() {
        let known = vec!["Color".to_string(), "Dimmer".to_string()];
        assert_eq!(filter_choices(&known), ["Dimmer", "Color"]);
        assert!(filter_choices(&[]).is_empty());
        let known = vec!["Beam".to_string(), "Zzz".to_string()];
        assert_eq!(filter_choices(&known), ["Beam", "Zzz"]);
    }

    #[test]
    fn a_row_belongs_to_its_own_pool_only() {
        let preset = row("Preset", 2, "Warm", "color");
        assert!(color().contains(&preset));
        assert!(Pool::AllPresets.contains(&preset));
        assert!(!Pool::Groups.contains(&preset));
        assert!(!Pool::Presets {
            feature: "Dimmer".into()
        }
        .contains(&preset));
        let group = row("Group", 1, "All", "1 Thru 4");
        assert!(Pool::Groups.contains(&group));
        assert!(!color().contains(&group));
        assert!(!Pool::AllPresets.contains(&group));
    }

    #[test]
    fn a_multi_type_preset_tile_combines_every_feature_at_its_number() {
        let pools = [
            row("Preset", 1, "Look", "Color"),
            row("Preset", 1, "Look", "Dimmer"),
            row("Preset", 2, "Solo", "Position"),
        ];
        let one = tile_row(&Pool::AllPresets, &pools, 1).expect("Preset 1 holds two pools");
        assert_eq!(one.name, "Look");
        assert_eq!(one.detail, "Dimmer, Color", "features in desk order");
        assert_eq!(tile_label(&Pool::AllPresets, &one), "Look");
        assert_eq!(Pool::AllPresets.recall_command(&one), "At Preset 1");
        assert_eq!(
            object_label(&Pool::AllPresets, Some(&one), 1),
            "Preset 1 \"Look\""
        );
        assert_eq!(
            tile_row(&Pool::AllPresets, &pools, 3).map(|row| tile_label(&Pool::AllPresets, &row)),
            None,
            "an empty slot holds no preset"
        );
        let typed = tile_row(&color(), &pools, 1).expect("the typed Color pool sees only Color");
        assert_eq!(typed.name, "Look");
        assert_eq!(tile_label(&color(), &typed), "Look");
        assert_eq!(tile_row(&color(), &pools, 2), None);
        let unnamed = tile_row(
            &Pool::AllPresets,
            &[
                row("Preset", 4, "-", "Color"),
                row("Preset", 4, "-", "Dimmer"),
            ],
            4,
        )
        .expect("Preset 4 exists");
        assert_eq!(tile_label(&Pool::AllPresets, &unnamed), "Preset 4");
    }

    #[test]
    fn pool_tiles_fill_the_background_grid_cells() {
        let cell = pool_cell(1200.0, 800.0);
        assert_eq!(cell, (100.0, 100.0));
        let (x, y, width, height) = grid_tile(0, 0, cell);
        assert!((x - POOL_GRID_GAP / 2.0).abs() < 0.01);
        assert!((y - POOL_GRID_GAP / 2.0).abs() < 0.01);
        assert!((width - (100.0 - POOL_GRID_GAP)).abs() < 0.01);
        assert!((height - (100.0 - POOL_GRID_GAP)).abs() < 0.01);
        let (x2, y2, _, _) = grid_tile(1, 1, cell);
        assert!(
            (x2 - x - 100.0).abs() < 0.01,
            "tiles sit one background cell apart across"
        );
        assert!(
            (y2 - y - 100.0).abs() < 0.01,
            "tiles sit one background cell apart down"
        );
        let (_, _, wide, _) = grid_tile(0, 0, (160.0, 120.0));
        assert!((wide - (160.0 - POOL_GRID_GAP)).abs() < 0.01);
        assert_eq!(grid_tile(3, 2, cell), grid_tile(3, 2, cell));
    }

    #[test]
    fn a_pool_grid_fits_the_cells_that_fit_the_window_and_reflows_on_resize() {
        let cell = (100.0, 100.0);
        assert_eq!(fitted_cells(399.0, 599.0, cell), (3, 5));
        assert_eq!(fitted_cells(20.0, 20.0, cell), (1, 1));

        // 3 wide by 5 tall: 1-3 on the top row, then 4-6, 7-9, 10-12, 13-15.
        let grid = PoolGrid::fit(320.0, 500.0, cell);
        assert_eq!((grid.columns, grid.rows), (3, 5));
        assert!(!grid.single_row);
        assert_eq!(grid.area, (300.0, 500.0));
        assert_eq!(grid.number(0, 0), Some(1));
        assert_eq!(grid.number(2, 0), Some(3));
        assert_eq!(grid.number(0, 1), Some(4));
        assert_eq!(grid.number(2, 4), Some(15));
        assert_eq!(grid.number(0, 5), Some(16), "the grid continues below");
        assert_eq!(grid.number(3, 0), None);
        let total_rows = POOL_SLOTS.div_ceil(3);
        assert_eq!(grid.number(2, total_rows - 1), Some(u16::MAX));
        assert_eq!(grid.number(0, total_rows), None, "no slot past u16::MAX");
        assert!((grid.content.1 - total_rows as f32 * cell.1).abs() < 0.5);
        assert_eq!(
            grid.visible_rows(0.0, 500.0, cell.1),
            (0, 5),
            "at rest exactly the fitted rows show"
        );

        // A resize to 5 wide reflows the same numbers into wider rows.
        let wide = PoolGrid::fit(520.0, 500.0, cell);
        assert_eq!((wide.columns, wide.rows), (5, 5));
        assert_eq!(wide.number(4, 0), Some(5));
        assert_eq!(wide.number(0, 1), Some(6));
        assert_eq!(wide.area, (500.0, 500.0));

        // One cell tall: a single endless row that scrolls across only.
        let row_grid = PoolGrid::fit(320.0, 100.0, cell);
        assert_eq!((row_grid.columns, row_grid.rows), (3, 1));
        assert!(row_grid.single_row);
        assert_eq!(row_grid.number(0, 0), Some(1));
        assert_eq!(row_grid.number(2, 0), Some(3));
        assert_eq!(row_grid.number(3, 0), Some(4));
        assert_eq!(row_grid.number(POOL_SLOTS - 1, 0), Some(u16::MAX));
        assert_eq!(row_grid.number(POOL_SLOTS, 0), None);
        assert!((row_grid.content.0 - POOL_SLOTS as f32 * cell.0).abs() < 1.0);
        assert_eq!(row_grid.visible_columns(0.0, 300.0, cell.0), (0, 3));
    }

    #[test]
    fn a_band_always_leaves_a_dark_row_to_store_into() {
        assert_eq!(band_rows(0, 5), 2, "an empty pool shows two rows");
        assert_eq!(
            band_rows(5, 5),
            2,
            "5 objects fill one row: one row stays dark"
        );
        assert_eq!(band_rows(6, 5), 3);
        assert_eq!(band_rows(10, 5), 3);
        assert_eq!(band_rows(11, 5), 4);
        assert_eq!(band_rows(0, 1), 2);
        assert_eq!(band_rows(3, 1), 4);
        assert_eq!(band_rows(0, 12), 2);
        assert_eq!(band_rows(12, 12), 2, "12 objects fill one row of the band");
        assert_eq!(band_rows(13, 12), 3);
        assert_eq!(band_rows(25, 12), 4);
    }

    #[test]
    fn a_tile_shows_the_name_or_the_default_object_label() {
        assert_eq!(
            stored_name(&row("Preset", 3, "Warm", "Color")),
            Some("Warm")
        );
        assert_eq!(stored_name(&row("Preset", 3, "-", "Color")), None);
        assert_eq!(stored_name(&row("Group", 2, "  ", "")), None);
        assert_eq!(
            tile_label(&color(), &row("Preset", 3, "Warm", "Color")),
            "Warm"
        );
        assert_eq!(
            tile_label(&color(), &row("Preset", 3, "-", "Color")),
            "Color 3"
        );
        assert_eq!(
            tile_label(&Pool::Groups, &row("Group", 2, "", "")),
            "Group 2"
        );
        assert_eq!(
            tile_label(&Pool::Sequences, &row("Sequence", 1, "-", "2 cues")),
            "Sequence 1"
        );
    }

    #[test]
    fn store_commands_name_the_object_and_capture_each_pool() {
        assert_eq!(
            color().store_command(3, "Warm", &[]).unwrap(),
            "Store Preset Color 3 \"Warm\""
        );
        assert_eq!(
            color().store_command(3, "  ", &[]).unwrap(),
            "Store Preset Color 3",
            "an empty name stores an unnamed object"
        );
        assert_eq!(
            color().store_command(1, "Say \"go\"", &[]).unwrap(),
            "Store Preset Color 1 \"Say \\\"go\\\"\""
        );
        assert_eq!(
            Pool::Groups.store_command(1, "Front", &[]).unwrap(),
            "Store Group 1 \"Front\""
        );
        assert_eq!(
            Pool::Worlds.store_command(2, "Stage", &[]).unwrap(),
            "Store World 2 \"Stage\""
        );
        assert_eq!(
            Pool::Effects.store_command(1, "Pulse", &[]).unwrap(),
            "Store Effect 1 \"Pulse\""
        );
        assert_eq!(
            Pool::Filters
                .store_command(2, "Dim only", &["Dimmer".into(), "Color".into()])
                .unwrap(),
            "Store Filter 2 \"Dim only\" Dimmer Color"
        );
        let error = Pool::Filters.store_command(1, "x", &[]).unwrap_err();
        assert!(error.contains("feature"), "{error}");
        assert_eq!(
            Pool::Sequences.store_command(2, "Opening", &[]).unwrap(),
            "Store Cue 1 \"Opening\" Sequence 2"
        );
        assert_eq!(
            Pool::Sequences.store_command(1, "", &[]).unwrap(),
            "Store Cue 1 Sequence 1"
        );
        assert_eq!(
            Pool::AllPresets.store_command(1, "Look", &[]).unwrap(),
            "Store Preset 1 \"Look\""
        );
        assert_eq!(
            Pool::AllPresets.store_command(4, "", &[]).unwrap(),
            "Store Preset 4",
            "an empty name keeps the stored multi-type preset name"
        );
    }

    #[test]
    fn recall_commands_cover_every_pool() {
        let warm = row("Preset", 3, "Warm", "Color");
        assert_eq!(color().recall_command(&warm), "At Preset Color 3");
        assert_eq!(
            Pool::AllPresets.recall_command(&warm),
            "At Preset 3",
            "the Presets pool applies every feature stored at the number"
        );
        let sequence = row("Sequence", 4, "-", "2 cues");
        assert_eq!(
            Pool::Sequences.recall_command(&sequence),
            "Sequence 4 Select"
        );
        let group = row("Group", 3, "Front", "1 Thru 4");
        assert_eq!(Pool::Groups.recall_command(&group), "Group 3");

        let mut world = row("World", 1, "Stage", "1 Thru 4");
        assert_eq!(Pool::Worlds.recall_command(&world), "World 1");
        world.active = true;
        assert_eq!(Pool::Worlds.recall_command(&world), "World All");

        let mut filter = row("Filter", 2, "Dim", "Dimmer");
        assert_eq!(Pool::Filters.recall_command(&filter), "Filter 2");
        filter.active = true;
        assert_eq!(Pool::Filters.recall_command(&filter), "Filter All");

        let mut effect = row("Effect", 3, "Pulse", "Sine 1 Hz on Dimmer");
        assert_eq!(Pool::Effects.recall_command(&effect), "Effect 3 On");
        effect.active = true;
        assert_eq!(Pool::Effects.recall_command(&effect), "Effect 3 Off");
    }

    #[test]
    fn the_preset_pool_order_matches_the_encoder_bar_tabs() {
        let tabs: Vec<&str> = crate::encoder::EncoderTab::ALL
            .iter()
            .map(|tab| tab.title())
            .collect();
        assert_eq!(tabs, PRESET_POOLS);
    }

    #[test]
    fn delete_commands_cover_every_pool_but_sequences() {
        assert_eq!(color().delete_command(3), "Delete Preset Color 3");
        assert_eq!(Pool::AllPresets.delete_command(3), "Delete Preset 3");
        assert_eq!(Pool::Groups.delete_command(1), "Delete Group 1");
        assert_eq!(Pool::Worlds.delete_command(2), "Delete World 2");
        assert_eq!(Pool::Filters.delete_command(2), "Delete Filter 2");
        assert_eq!(Pool::Effects.delete_command(1), "Delete Effect 1");
        assert!(!Pool::Sequences.deletable());
        assert!(color().deletable());
    }

    #[test]
    fn captions_name_the_multi_type_preset_and_data_bands() {
        assert_eq!(color().caption(), "Preset");
        assert_eq!(Pool::AllPresets.caption(), "Preset Pool");
        assert_eq!(Pool::Groups.caption(), "Data Pool");
    }

    #[test]
    fn the_store_keyword_on_the_command_line_arms_a_tile_click() {
        assert!(store_pending("Store"));
        assert!(store_pending("store"));
        assert!(store_pending("Store Preset Color 1"));
        assert!(store_pending("Fixture 1 At 50 Store"));
        assert!(!store_pending(""));
        assert!(!store_pending("Fixture 1 At 50"));
        assert!(
            !store_pending("Storage 1"),
            "only the whole Store word counts"
        );
        assert!(!store_pending("Restore"));
    }

    #[test]
    fn tooltips_and_notes_say_what_a_click_or_store_will_do() {
        let warm = row("Preset", 3, "Warm", "Color");
        let idle = tile_tooltip(&color(), Some(&warm), 3, false, false);
        assert!(idle.contains("Preset Color 3 \"Warm\""), "{idle}");
        assert!(!idle.contains("\nColor"), "the pool name is not repeated");
        assert!(idle.contains("apply this preset to the programmer"));
        let storing = tile_tooltip(&color(), Some(&warm), 3, false, true);
        assert!(storing.contains("Click to update this object"), "{storing}");

        let empty = tile_tooltip(&color(), None, 7, false, false);
        assert!(empty.contains("Preset Color 7 · empty"), "{empty}");
        assert!(empty.contains("type Store in the command line"), "{empty}");
        let storing = tile_tooltip(&color(), None, 7, false, true);
        assert!(storing.contains("Click to store here"), "{storing}");
        let sequence = tile_tooltip(&Pool::Sequences, None, 2, false, true);
        assert!(sequence.contains("Click to store cue 1 here"), "{sequence}");
        let cue = tile_tooltip(
            &Pool::Sequences,
            Some(&row("Sequence", 1, "-", "2 cues")),
            1,
            false,
            true,
        );
        assert!(
            cue.contains("Click to store cue 1 in this sequence"),
            "{cue}"
        );

        let group = row("Group", 1, "Front", "1 Thru 4");
        let hint = tile_tooltip(&Pool::Groups, Some(&group), 1, false, false);
        assert!(hint.contains("Group 1 \"Front\""), "{hint}");
        assert!(hint.contains("1 Thru 4"), "{hint}");
        assert!(hint.contains("select this group"), "{hint}");

        let active = row("Effect", 2, "Pulse", "Sine 2 Hz on Dimmer");
        let hint = tile_tooltip(&Pool::Effects, Some(&active), 2, true, false);
        assert!(hint.contains("stop the effect"), "{hint}");

        assert_eq!(
            store_note(&color(), false),
            "Stores the Color values in the programmer for the selection."
        );
        assert!(store_note(&color(), true).ends_with("The stored object is replaced."));
        assert!(store_note(&Pool::Effects, false).contains("engine defaults"));
        assert!(store_note(&Pool::Effects, true).contains("replaced with these defaults"));
        let fresh = store_note(&Pool::Sequences, false);
        assert!(
            fresh.contains("Stores a new sequence with cue 1"),
            "{fresh}"
        );
        assert!(fresh.contains("cue's name"), "{fresh}");
        let update = store_note(&Pool::Sequences, true);
        assert!(update.contains("the programmer into cue 1"), "{update}");

        let look_rows = [
            row("Preset", 1, "Look", "Color"),
            row("Preset", 1, "Look", "Dimmer"),
        ];
        let look = tile_row(&Pool::AllPresets, &look_rows, 1).unwrap();
        let hint = tile_tooltip(&Pool::AllPresets, Some(&look), 1, false, false);
        assert!(hint.contains("Preset 1 \"Look\""), "{hint}");
        assert!(hint.contains("Dimmer, Color"), "{hint}");
        assert!(hint.contains("every value stored in this preset"), "{hint}");
        assert!(store_note(&Pool::AllPresets, false).contains("every value in the programmer"));
        assert!(store_note(&Pool::AllPresets, true).contains("preset is replaced"));
        let empty = tile_tooltip(&Pool::AllPresets, None, 7, false, false);
        assert!(empty.contains("Preset 7 · empty"), "{empty}");

        let shared = [
            row("Preset", 1, "Look", "Dimmer"),
            row("Preset", 1, "Look", "Color"),
        ];
        assert_eq!(shared_preset_name(&shared, 1).as_deref(), Some("Look"));
        let mixed = [
            row("Preset", 1, "Warm", "Dimmer"),
            row("Preset", 1, "Sunset", "Color"),
        ];
        assert_eq!(shared_preset_name(&mixed, 1), None);
        let combined = tile_row(&Pool::AllPresets, &mixed, 1).unwrap();
        assert_eq!(combined.name, "Warm / Sunset");
        let dialog = dialog_row(&Pool::AllPresets, &combined, &mixed);
        assert_eq!(stored_name(&dialog), None, "a combined label is not a name");
        let one_named = [
            row("Preset", 1, "Warm", "Dimmer"),
            row("Preset", 1, "-", "Color"),
        ];
        assert_eq!(shared_preset_name(&one_named, 1), None);
        let combined_shared = tile_row(&Pool::AllPresets, &shared, 1).unwrap();
        assert_eq!(
            stored_name(&dialog_row(&Pool::AllPresets, &combined_shared, &shared)),
            Some("Look")
        );
        let warm = [row("Preset", 2, "Warm", "Color")];
        let combined_warm = tile_row(&Pool::AllPresets, &warm, 2).unwrap();
        assert_eq!(
            stored_name(&dialog_row(&Pool::AllPresets, &combined_warm, &warm)),
            Some("Warm")
        );
    }
}
