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
//! window stacks every preset pool, and the other pool windows stack their own
//! bands. One-type preset windows use a fixed grid matching the workspace
//! background grid cells, so a resize keeps every tile in place and reveals
//! more of the grid.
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
/// Columns in the fixed grid of a one-type preset window: one tile per column
/// of the 12 × 8 workspace background grid.
pub const POOL_COLUMNS: usize = COLUMNS as usize;
/// Seam between two tiles of a one-type preset window, in points. Tiles fill
/// one background grid cell each, so they sit almost seamlessly in the window.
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
            Pool::Presets { .. } => "Preset",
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

    /// The small line above the pool name in a band header: `Preset 4` when
    /// this pool is the fourth of `preset_pools` (the pools in band order),
    /// `Data Pool` for the rest.
    pub fn caption(&self, preset_pools: &[String]) -> String {
        match self {
            Pool::Presets { .. } => match preset_pools
                .iter()
                .position(|pool| pool.eq_ignore_ascii_case(self.title()))
            {
                Some(index) => format!("Preset {}", index + 1),
                None => "Preset".to_string(),
            },
            _ => "Data Pool".to_string(),
        }
    }

    /// The command that deletes the object in one slot.
    pub fn delete_command(&self, number: u16) -> String {
        match self {
            Pool::Presets { feature } => delete_command("Preset", number, feature),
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

/// Whether this window shows one bare preset pool grid (one type, no band
/// header): the eight feature windows and `Dynamic`.
pub fn is_preset_pool_window(kind: WindowKind) -> bool {
    matches!(
        kind,
        WindowKind::Dimmer
            | WindowKind::Position
            | WindowKind::Gobo
            | WindowKind::Color
            | WindowKind::Beam
            | WindowKind::Focus
            | WindowKind::Control
            | WindowKind::Shapers
            | WindowKind::Dynamic
    )
}

/// The pool bands a window shows. A one-type preset window shows only its own
/// preset pool; `Presets` stacks every preset pool; the Pools window stacks
/// every pool, presets first, then sequences, groups, worlds, filters and
/// effects; Groups, Worlds, Filters and Effects show their own pool. Any other
/// window kind has no pool bands.
pub fn pool_bands(
    kind: WindowKind,
    known: &[String],
    pools: &[PoolRow],
    encoder_tab: EncoderTab,
) -> Vec<Pool> {
    if let Some(feature) = preset_window_feature(kind, encoder_tab) {
        return vec![Pool::Presets { feature }];
    }
    let presets = || {
        preset_features(known, pools)
            .into_iter()
            .map(|feature| Pool::Presets { feature })
    };
    let data = || {
        [
            Pool::Sequences,
            Pool::Groups,
            Pool::Worlds,
            Pool::Filters,
            Pool::Effects,
        ]
    };
    match kind {
        WindowKind::Pools => presets().chain(data()).collect(),
        WindowKind::Presets => presets().collect(),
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

/// One tile of the fixed preset grid relative to the grid's top-left corner:
/// `(x, y, width, height)`. The pitch is one background grid cell and the tile
/// is inset by half the seam, so resizing the window never moves a tile.
pub fn grid_tile(column: usize, row: usize, cell: (f32, f32)) -> (f32, f32, f32, f32) {
    let inset = POOL_GRID_GAP / 2.0;
    (
        column as f32 * cell.0 + inset,
        row as f32 * cell.1 + inset,
        (cell.0 - POOL_GRID_GAP).max(1.0),
        (cell.1 - POOL_GRID_GAP).max(1.0),
    )
}

/// The tile rows a band shows: every row that holds a stored object, plus one
/// row of empty tiles beyond it, and at least two rows for an empty pool so
/// there is always a dark tile to store into.
pub fn band_rows(highest: u16, columns: usize) -> usize {
    let columns = columns.max(1);
    let used = usize::from(highest).div_ceil(columns);
    (used + 1).max(2)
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
    fn the_presets_window_shows_the_eight_desk_pools_then_any_other() {
        let known = vec!["Beam".to_string(), "Custom".to_string()];
        let pools = vec![row("Preset", 1, "A", "Macro")];
        let features = preset_features(&known, &pools);
        assert_eq!(&features[..8], PRESET_POOLS);
        assert_eq!(&features[8..], ["Custom", "Macro"]);

        let bands = pool_bands(WindowKind::Presets, &known, &pools, EncoderTab::Dimmer);
        assert_eq!(bands.len(), 10);
        assert_eq!(bands[3], color());
        assert!(bands
            .iter()
            .all(|band| matches!(band, Pool::Presets { .. })));
    }

    #[test]
    fn the_pools_window_stacks_presets_first_then_the_data_pools() {
        let bands = pool_bands(WindowKind::Pools, &[], &[], EncoderTab::Dimmer);
        assert_eq!(bands.len(), 13);
        assert_eq!(bands[3], color());
        assert_eq!(
            &bands[8..],
            [
                Pool::Sequences,
                Pool::Groups,
                Pool::Worlds,
                Pool::Filters,
                Pool::Effects
            ]
        );
        assert_eq!(
            pool_bands(WindowKind::Groups, &[], &[], EncoderTab::Dimmer),
            [Pool::Groups]
        );
        assert_eq!(
            pool_bands(WindowKind::Effects, &[], &[], EncoderTab::Dimmer),
            [Pool::Effects]
        );
        assert!(pool_bands(WindowKind::Status, &[], &[], EncoderTab::Dimmer).is_empty());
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
            assert!(is_preset_pool_window(kind));
            assert_eq!(
                pool_bands(kind, &[], &[], EncoderTab::Color),
                [Pool::Presets {
                    feature: feature.into()
                }],
                "{kind:?} shows only its own feature pool"
            );
        }
        assert!(is_preset_pool_window(WindowKind::Dynamic));
        assert_eq!(
            pool_bands(WindowKind::Dynamic, &[], &[], EncoderTab::Gobo),
            [Pool::Presets {
                feature: "Gobo".into()
            }],
            "Dynamic follows the Encoder Bar tab"
        );
        assert!(!is_preset_pool_window(WindowKind::Presets));
        assert!(!is_preset_pool_window(WindowKind::Pools));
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
        assert!(!Pool::Groups.contains(&preset));
        assert!(!Pool::Presets {
            feature: "Dimmer".into()
        }
        .contains(&preset));
        let group = row("Group", 1, "All", "1 Thru 4");
        assert!(Pool::Groups.contains(&group));
        assert!(!color().contains(&group));
    }

    #[test]
    fn one_type_window_tiles_fill_the_background_grid_cells() {
        let cell = pool_cell(1200.0, 800.0);
        assert_eq!(cell, (100.0, 100.0));
        assert_eq!(POOL_COLUMNS, 12, "one column per background grid column");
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
        assert_eq!(band_rows(0, POOL_COLUMNS), 2);
        assert_eq!(
            band_rows(12, POOL_COLUMNS),
            2,
            "12 objects fill the fixed grid row"
        );
        assert_eq!(band_rows(13, POOL_COLUMNS), 3);
        assert_eq!(band_rows(25, POOL_COLUMNS), 4);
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
    }

    #[test]
    fn recall_commands_cover_every_pool() {
        let warm = row("Preset", 3, "Warm", "Color");
        assert_eq!(color().recall_command(&warm), "At Preset Color 3");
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
        assert_eq!(Pool::Groups.delete_command(1), "Delete Group 1");
        assert_eq!(Pool::Worlds.delete_command(2), "Delete World 2");
        assert_eq!(Pool::Filters.delete_command(2), "Delete Filter 2");
        assert_eq!(Pool::Effects.delete_command(1), "Delete Effect 1");
        assert!(!Pool::Sequences.deletable());
        assert!(color().deletable());
    }

    #[test]
    fn captions_number_the_preset_pools_in_desk_order() {
        let presets: Vec<String> = PRESET_POOLS.iter().map(|name| name.to_string()).collect();
        assert_eq!(color().caption(&presets), "Preset 4");
        assert_eq!(
            Pool::Presets {
                feature: "Dimmer".into()
            }
            .caption(&presets),
            "Preset 1"
        );
        assert_eq!(Pool::Groups.caption(&presets), "Data Pool");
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
    }
}
