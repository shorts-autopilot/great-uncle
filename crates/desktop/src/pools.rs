//! Data pools as numbered slots on a square grid.
//!
//! Every pool is a numbered list of slots. A slot that holds an object is a
//! lighter tile that shows the object's name; a slot without an object is a
//! dark, blank tile. Clicking an object tile recalls it: a preset goes to the
//! programmer, a group is selected, a world or filter switches on or off and
//! an effect starts or stops. When the command line has `Store` in it, a click
//! on any tile saves the programmer or the selection into that slot, and a
//! dialog asks for the object's name first.
//!
//! A typed preset window shows one feature pool: the eight feature windows
//! (`Dimmer` … `Shapers`) and `Dynamic`, which follows the Encoder Bar tab. The
//! `Presets` window is the separate multi-type Presets pool: each tile is its
//! own preset object that holds several feature pools and calls all their
//! values into the programmer. Every pool window is one bare grid of cells
//! that match the workspace background grid; the grid is endless and shows the
//! cells that fit the window size, reflowing rows on resize.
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
    /// One feature of the typed preset pools, e.g. `Color`.
    Presets {
        feature: String,
    },
    /// The separate multi-type Presets pool: each tile is its own preset that
    /// holds several feature pools.
    MultiPresets,
    Groups,
    Worlds,
    Filters,
    Effects,
}

impl Pool {
    /// The `PoolRow.kind` value of this pool.
    pub fn row_kind(&self) -> &'static str {
        match self {
            Pool::Presets { .. } => "Preset",
            Pool::MultiPresets => "MultiPreset",
            Pool::Groups => "Group",
            Pool::Worlds => "World",
            Pool::Filters => "Filter",
            Pool::Effects => "Effect",
        }
    }

    /// The pool's name: `Color`, `Presets`, `Groups`, …
    pub fn title(&self) -> &str {
        match self {
            Pool::Presets { feature } => feature,
            Pool::MultiPresets => "Presets",
            Pool::Groups => "Groups",
            Pool::Worlds => "Worlds",
            Pool::Filters => "Filters",
            Pool::Effects => "Effects",
        }
    }

    /// The object word in commands and labels: both preset pools name their
    /// objects `Preset`.
    pub fn object_kind(&self) -> &'static str {
        match self {
            Pool::Presets { .. } | Pool::MultiPresets => "Preset",
            _ => self.row_kind(),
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

    /// The command clicking an object tile runs: apply a preset to the
    /// programmer, select a group, switch a world or filter on or off, or
    /// start or stop an effect.
    pub fn recall_command(&self, row: &PoolRow) -> String {
        let number = row.number;
        match self {
            Pool::Presets { feature } => format!("At Preset {feature} {number}"),
            Pool::MultiPresets => format!("At Preset {number}"),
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

    /// The command that deletes the object in one slot.
    pub fn delete_command(&self, number: u16) -> String {
        match self {
            Pool::Presets { feature } => delete_command("Preset", number, feature),
            Pool::MultiPresets => format!("Delete Preset {number}"),
            _ => delete_command(self.row_kind(), number, ""),
        }
    }

    /// The command `Store` runs for one slot: it captures the programmer (a
    /// typed or multi-type preset), the selection (a group or world), the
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
            Pool::MultiPresets => Ok(format!("Store Preset {number}{named}")),
            Pool::Groups => Ok(format!("Store Group {number}{named}")),
            Pool::Worlds => Ok(format!("Store World {number}{named}")),
            Pool::Effects => Ok(format!("Store Effect {number}{named}")),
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

/// Every typed preset pool to offer: the eight desk pools in desk order, then
/// any other pool the show knows or a stored typed preset uses, alphabetically.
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

/// Whether this window shows one pool as a single bare grid: the eight feature
/// preset windows, `Dynamic`, `Presets`, Groups, Worlds, Filters and Effects.
pub fn is_pool_grid_window(kind: WindowKind) -> bool {
    pool_for_window(kind, EncoderTab::Dimmer).is_some()
}

/// The one pool a window shows as a bare grid. `Dynamic` asks the Encoder Bar
/// tab; any other window kind has no pool grid.
pub fn pool_for_window(kind: WindowKind, encoder_tab: EncoderTab) -> Option<Pool> {
    if let Some(feature) = preset_window_feature(kind, encoder_tab) {
        return Some(Pool::Presets { feature });
    }
    match kind {
        WindowKind::Presets => Some(Pool::MultiPresets),
        WindowKind::Groups => Some(Pool::Groups),
        WindowKind::Worlds => Some(Pool::Worlds),
        WindowKind::Filters => Some(Pool::Filters),
        WindowKind::Effects => Some(Pool::Effects),
        _ => None,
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

/// The object shown in one tile of a pool: the listing row whose number is
/// the slot. Each pool has its own rows, so a multi-type preset tile is one
/// Presets-pool object and a typed pool tile is one feature entry.
pub fn tile_row(pool: &Pool, pools: &[PoolRow], number: u16) -> Option<PoolRow> {
    pools
        .iter()
        .find(|row| row.number == number && pool.contains(row))
        .cloned()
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
            Pool::MultiPresets => format!("Preset {}", row.number),
            _ => format!("{} {}", pool.row_kind(), row.number),
        },
    }
}

/// A pool object named the way the desk names it: `Preset Color 3 "Warm"`,
/// `Preset 2 "Look"`, `Group 1 "Front"`.
pub fn object_label(pool: &Pool, row: Option<&PoolRow>, number: u16) -> String {
    let kind = pool.object_kind();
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
        Pool::MultiPresets => "Click to apply every value stored in this preset to the programmer",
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
                lines.push("Click to update this object".to_string());
            } else {
                lines.push(recall_hint(pool, active).to_string());
            }
        }
        None => {
            let base = match pool {
                Pool::Presets { feature } => format!("Preset {feature} {number}"),
                Pool::MultiPresets => format!("Preset {number}"),
                _ => format!("{} {number}", pool.row_kind()),
            };
            lines.push(format!("{base} · empty"));
            if storing {
                lines.push("Click to store here".to_string());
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
    if matches!(pool, Pool::MultiPresets) {
        let what =
            "Stores every value in the programmer for the selection as one preset in the Presets pool.";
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
        Pool::Groups => "Stores the currently selected fixtures as a group.".to_string(),
        Pool::Worlds => "Stores the currently selected fixtures as a world.".to_string(),
        Pool::Filters => "Allows the selected feature pools.".to_string(),
        Pool::Effects => {
            "Stores an effect with the engine defaults: Dimmer, Sine, 1 Hz.".to_string()
        }
        Pool::MultiPresets => unreachable!("handled above"),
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
    fn the_presets_window_is_the_separate_multi_type_pool_grid() {
        assert_eq!(
            pool_for_window(WindowKind::Presets, EncoderTab::Dimmer),
            Some(Pool::MultiPresets),
            "the Presets window is the separate multi-type Presets pool"
        );
        assert!(is_pool_grid_window(WindowKind::Presets));
        assert_eq!(
            pool_for_window(WindowKind::Groups, EncoderTab::Dimmer),
            Some(Pool::Groups)
        );
        assert_eq!(
            pool_for_window(WindowKind::Effects, EncoderTab::Dimmer),
            Some(Pool::Effects)
        );
        assert_eq!(
            pool_for_window(WindowKind::Status, EncoderTab::Dimmer),
            None
        );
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
                pool_for_window(kind, EncoderTab::Color),
                Some(Pool::Presets {
                    feature: feature.into()
                }),
                "{kind:?} shows only its own feature pool"
            );
        }
        assert!(is_pool_grid_window(WindowKind::Dynamic));
        assert_eq!(
            pool_for_window(WindowKind::Dynamic, EncoderTab::Gobo),
            Some(Pool::Presets {
                feature: "Gobo".into()
            }),
            "Dynamic follows the Encoder Bar tab"
        );
        for (kind, pool) in [
            (WindowKind::Presets, Pool::MultiPresets),
            (WindowKind::Groups, Pool::Groups),
            (WindowKind::Worlds, Pool::Worlds),
            (WindowKind::Filters, Pool::Filters),
            (WindowKind::Effects, Pool::Effects),
        ] {
            assert!(is_pool_grid_window(kind), "{kind:?} is one bare pool grid");
            assert_eq!(pool_for_window(kind, EncoderTab::Dimmer), Some(pool));
        }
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
        let multi = row("MultiPreset", 2, "Look", "Dimmer, Color");
        assert!(color().contains(&preset));
        assert!(
            !Pool::MultiPresets.contains(&preset),
            "a typed preset is not an object in the Presets pool"
        );
        assert!(Pool::MultiPresets.contains(&multi));
        assert!(!color().contains(&multi));
        assert!(!Pool::Groups.contains(&preset));
        assert!(!Pool::Presets {
            feature: "Dimmer".into()
        }
        .contains(&preset));
        let group = row("Group", 1, "All", "1 Thru 4");
        assert!(Pool::Groups.contains(&group));
        assert!(!color().contains(&group));
        assert!(!Pool::MultiPresets.contains(&group));
    }

    #[test]
    fn a_multi_type_preset_is_its_own_pool_object() {
        let pools = [
            row("Preset", 1, "Warm", "Color"),
            row("MultiPreset", 1, "Look", "Dimmer, Color"),
        ];
        let look = tile_row(&Pool::MultiPresets, &pools, 1).expect("the Presets pool has preset 1");
        assert_eq!(look.name, "Look");
        assert_eq!(look.detail, "Dimmer, Color");
        assert_eq!(tile_label(&Pool::MultiPresets, &look), "Look");
        assert_eq!(Pool::MultiPresets.recall_command(&look), "At Preset 1");
        assert_eq!(
            object_label(&Pool::MultiPresets, Some(&look), 1),
            "Preset 1 \"Look\""
        );
        assert_eq!(Pool::MultiPresets.title(), "Presets");
        assert_eq!(Pool::MultiPresets.row_kind(), "MultiPreset");
        assert_eq!(Pool::MultiPresets.object_kind(), "Preset");
        assert_eq!(
            tile_row(&Pool::MultiPresets, &pools, 2),
            None,
            "a typed preset never appears in the Presets pool"
        );
        let typed = tile_row(&color(), &pools, 1).expect("the typed Color pool sees only Color");
        assert_eq!(typed.name, "Warm");
        assert_eq!(tile_label(&color(), &typed), "Warm");
        assert_eq!(
            tile_row(&color(), &pools, 2),
            None,
            "a multi-type preset never appears in a typed pool"
        );
        let unnamed = row("MultiPreset", 4, "-", "Dimmer");
        assert_eq!(
            tile_label(&Pool::MultiPresets, &unnamed),
            "Preset 4",
            "a nameless multi-type preset shows its Preset label"
        );
        let hint = tile_tooltip(&Pool::MultiPresets, Some(&look), 1, false, false);
        assert!(hint.contains("Preset 1 \"Look\""), "{hint}");
        assert!(hint.contains("Dimmer, Color"), "{hint}");
        assert!(hint.contains("every value stored in this preset"), "{hint}");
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
            tile_label(&Pool::MultiPresets, &row("MultiPreset", 5, "-", "Dimmer")),
            "Preset 5"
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
            Pool::MultiPresets.store_command(1, "Look", &[]).unwrap(),
            "Store Preset 1 \"Look\""
        );
        assert_eq!(
            Pool::MultiPresets.store_command(4, "", &[]).unwrap(),
            "Store Preset 4",
            "an empty name keeps the stored multi-type preset name"
        );
    }

    #[test]
    fn recall_commands_cover_every_pool() {
        let warm = row("Preset", 3, "Warm", "Color");
        assert_eq!(color().recall_command(&warm), "At Preset Color 3");
        let look = row("MultiPreset", 3, "Look", "Dimmer, Color");
        assert_eq!(
            Pool::MultiPresets.recall_command(&look),
            "At Preset 3",
            "the Presets pool recalls its own preset"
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
    fn delete_commands_cover_every_pool() {
        assert_eq!(color().delete_command(3), "Delete Preset Color 3");
        assert_eq!(Pool::MultiPresets.delete_command(3), "Delete Preset 3");
        assert_eq!(Pool::Groups.delete_command(1), "Delete Group 1");
        assert_eq!(Pool::Worlds.delete_command(2), "Delete World 2");
        assert_eq!(Pool::Filters.delete_command(2), "Delete Filter 2");
        assert_eq!(Pool::Effects.delete_command(1), "Delete Effect 1");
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

        let look = row("MultiPreset", 1, "Look", "Dimmer, Color");
        let hint = tile_tooltip(&Pool::MultiPresets, Some(&look), 1, false, false);
        assert!(hint.contains("Preset 1 \"Look\""), "{hint}");
        assert!(hint.contains("Dimmer, Color"), "{hint}");
        assert!(hint.contains("every value stored in this preset"), "{hint}");
        assert!(store_note(&Pool::MultiPresets, false).contains("every value in the programmer"));
        assert!(store_note(&Pool::MultiPresets, true).contains("preset is replaced"));
        let empty = tile_tooltip(&Pool::MultiPresets, None, 7, false, false);
        assert!(empty.contains("Preset 7 · empty"), "{empty}");
    }
}
