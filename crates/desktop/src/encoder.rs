//! Encoder Bar model: tabs, encoder slots and command mapping.
//!
//! The bar is only a view. It reads the Fixture Sheet table and the current
//! selection, puts each feature pool's parameters into four slots, and turns a
//! wheel step into the same `At <attribute> <percent>` command a typist would
//! send. There is no engine state here and no second value store.

use openlight_app::{SheetSet, SheetTable, SheetTableRow, SheetValue};

/// The four display boxes at the bottom of an Encoder Bar.
pub const ENCODER_COUNT: usize = 4;
/// One wheel step on a continuous attribute changes its normalised level by 1%.
pub const LEVEL_STEP: f64 = 0.01;

/// The feature-group tabs across the top of the Encoder Bar, in desk order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EncoderTab {
    #[default]
    Dimmer,
    Position,
    Gobo,
    Color,
    Beam,
    Focus,
    Control,
    Shapers,
}

impl EncoderTab {
    pub const ALL: [EncoderTab; 8] = [
        EncoderTab::Dimmer,
        EncoderTab::Position,
        EncoderTab::Gobo,
        EncoderTab::Color,
        EncoderTab::Beam,
        EncoderTab::Focus,
        EncoderTab::Control,
        EncoderTab::Shapers,
    ];

    /// The tab label, which is also the feature pool its parameters come from.
    pub fn title(self) -> &'static str {
        match self {
            EncoderTab::Dimmer => "Dimmer",
            EncoderTab::Position => "Position",
            EncoderTab::Gobo => "Gobo",
            EncoderTab::Color => "Color",
            EncoderTab::Beam => "Beam",
            EncoderTab::Focus => "Focus",
            EncoderTab::Control => "Control",
            EncoderTab::Shapers => "Shapers",
        }
    }

    /// The `pool` value the Fixture Sheet gives attributes of this feature.
    pub fn pool(self) -> &'static str {
        self.title()
    }
}

/// One encoder slot, ready to draw and to step.
#[derive(Debug, Clone, PartialEq)]
pub struct EncoderParameter {
    /// Technical attribute key the `At` command names, e.g. `ColorAdd_R`.
    pub key: String,
    /// Pretty attribute name the operator reads, e.g. `Red`.
    pub label: String,
    /// The value text from the Fixture Sheet, or `Mixed` when the selection
    /// holds more than one value.
    pub value: String,
    /// Normalised base level behind the first selected fixture's value, before
    /// effects, intensity masters and blackout.
    pub level: f64,
    /// Named sets in DMX order for a discrete attribute; empty otherwise.
    pub sets: Vec<SheetSet>,
    /// Index in `sets` of the base level's set, when it names a set.
    pub current_set: Option<usize>,
}

impl EncoderParameter {
    /// Where the wheel's pointer sits, 0..=1 across its sweep. A discrete
    /// attribute spreads its sets evenly across the sweep so every step shows.
    pub fn knob_fraction(&self) -> f32 {
        if !self.sets.is_empty() && self.sets.len() > 1 {
            if let Some(index) = self.current_set_index() {
                return index as f32 / (self.sets.len() - 1) as f32;
            }
        }
        self.level.clamp(0.0, 1.0) as f32
    }

    /// The set the wheel steps from. A level in a gap starts at the nearest
    /// set; a channel with no set data falls back to continuous stepping.
    fn current_set_index(&self) -> Option<usize> {
        if self.sets.is_empty() {
            return None;
        }
        if let Some(index) = self.current_set.filter(|index| *index < self.sets.len()) {
            return Some(index);
        }
        self.sets
            .iter()
            .enumerate()
            .min_by(|a, b| {
                (a.1.level - self.level)
                    .abs()
                    .total_cmp(&(b.1.level - self.level).abs())
            })
            .map(|(index, _)| index)
    }
}

type EncoderSlots = [Option<EncoderParameter>; ENCODER_COUNT];

fn empty_slots() -> EncoderSlots {
    std::array::from_fn(|_| None)
}

/// Fill the four encoders for `tab` from the selected fixtures.
///
/// A parameter appears only when every selected fixture has it, so a step can
/// never fail on a fixture the mode does not support. Columns keep the
/// Fixture Sheet's desk order; anything past the fourth is not shown.
pub fn encoder_slots(table: &SheetTable, selection: &[u16], tab: EncoderTab) -> EncoderSlots {
    let mut slots = empty_slots();
    if selection.is_empty() {
        return slots;
    }
    let rows: Vec<&SheetTableRow> = selection
        .iter()
        .filter_map(|number| table.rows.iter().find(|row| row.number == *number))
        .collect();
    if rows.len() != selection.len() {
        return slots;
    }

    let mut slot = 0;
    for (column_index, column) in table.columns.iter().enumerate() {
        if slot == ENCODER_COUNT {
            break;
        }
        if !column.pool.eq_ignore_ascii_case(tab.pool()) {
            continue;
        }
        let mut values: Vec<&SheetValue> = Vec::with_capacity(rows.len());
        let mut complete = true;
        for row in &rows {
            match row.values.get(column_index).and_then(Option::as_ref) {
                Some(value) => values.push(value),
                None => {
                    complete = false;
                    break;
                }
            }
        }
        if !complete || values.is_empty() {
            continue;
        }
        let first = values[0];
        let mixed = values
            .iter()
            .any(|value| value.base_text != first.base_text);
        slots[slot] = Some(EncoderParameter {
            key: column.key.clone(),
            label: column.label.clone(),
            value: if mixed {
                "Mixed".to_string()
            } else {
                first.base_text.clone()
            },
            level: first.base_level,
            sets: first.sets.clone(),
            current_set: first.current_set,
        });
        slot += 1;
    }
    slots
}

/// The command one wheel step produces, if the step changes the value.
///
/// A continuous attribute moves 1% per step and clamps at 0 and 100. A discrete
/// attribute moves one named set per step and stops at either end. The command
/// names the attribute and the normalised level, so the engine resolves it
/// exactly as it resolves a typed line.
pub fn step_command(parameter: &EncoderParameter, steps: i32) -> Option<String> {
    if steps == 0 {
        return None;
    }
    if !parameter.sets.is_empty() {
        let current = parameter.current_set_index()?;
        let last = parameter.sets.len().saturating_sub(1) as i64;
        let target = (current as i64 + i64::from(steps)).clamp(0, last) as usize;
        if target == current {
            return None;
        }
        return Some(attribute_command(
            &parameter.key,
            parameter.sets[target].level,
        ));
    }

    let current = if parameter.level.is_finite() {
        parameter.level.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let target = (current + f64::from(steps) * LEVEL_STEP).clamp(0.0, 1.0);
    if (target - current).abs() < 1e-9 {
        return None;
    }
    Some(attribute_command(&parameter.key, target))
}

/// `At <attribute> <percent>`: the existing command that sets one attribute on
/// the current selection.
pub fn attribute_command(key: &str, level: f64) -> String {
    format!("At {key} {}", command_percent(level))
}

/// A normalised 0..=1 level as the percentage an `At` command takes, rounded
/// to two decimals and without trailing zeroes.
fn command_percent(level: f64) -> String {
    let percent = (level.clamp(0.0, 1.0) * 10_000.0).round() / 100.0;
    if (percent - percent.round()).abs() < 1e-9 {
        format!("{percent:.0}")
    } else {
        let text = format!("{percent:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openlight_app::{App, AppOptions, JournalChoice, SheetColumn, SheetTableRow};
    use std::path::Path;

    use crate::model::Model;

    fn continuous(text: &str, level: f64) -> SheetValue {
        SheetValue {
            text: text.into(),
            level,
            sets: Vec::new(),
            current_set: None,
            base_text: text.into(),
            base_level: level,
        }
    }

    fn discrete(text: &str, current: usize, sets: &[(&str, f64)]) -> SheetValue {
        SheetValue {
            text: text.into(),
            level: sets[current].1,
            sets: sets
                .iter()
                .map(|(name, level)| SheetSet {
                    name: (*name).into(),
                    level: *level,
                })
                .collect(),
            current_set: Some(current),
            base_text: text.into(),
            base_level: sets[current].1,
        }
    }

    fn column(key: &str, label: &str, pool: &str) -> SheetColumn {
        SheetColumn {
            key: key.into(),
            label: label.into(),
            pool: pool.into(),
        }
    }

    fn gogo_sets() -> Vec<(&'static str, f64)> {
        vec![
            ("Open", 0.03),
            ("Gobo 1", 0.15),
            ("Gobo 2", 0.34),
            ("Gobo 3", 0.54),
            ("Gobo 4", 0.74),
            ("Gobo 5", 0.94),
        ]
    }

    /// One moving-wash row with every feature pool the bar has a tab for:
    /// Zoom and Focus in the Focus pool, and Strobe in the Beam pool.
    fn one_fixture_table() -> SheetTable {
        let sets = gogo_sets();
        let gobo = discrete("Open", 0, &sets);
        SheetTable {
            columns: vec![
                column("Dimmer", "Dimmer", "Dimmer"),
                column("Pan", "Pan", "Position"),
                column("Tilt", "Tilt", "Position"),
                column("ColorAdd_R", "Red", "Color"),
                column("ColorAdd_G", "Green", "Color"),
                column("ColorAdd_B", "Blue", "Color"),
                column("ColorAdd_W", "White", "Color"),
                column("Gobo", "Gobo", "Gobo"),
                column("Zoom", "Zoom", "Focus"),
                column("Focus", "Focus", "Focus"),
                column("Strobe", "Strobe", "Beam"),
            ],
            rows: vec![SheetTableRow {
                number: 1,
                name: "Wash".into(),
                universe: 1,
                address: 1,
                values: vec![
                    Some(continuous("50%", 0.5)),
                    Some(continuous("0°", 0.5)),
                    Some(continuous("0°", 0.5)),
                    Some(continuous("100%", 1.0)),
                    Some(continuous("40%", 0.4)),
                    Some(continuous("0%", 0.0)),
                    Some(continuous("25%", 0.25)),
                    Some(gobo),
                    Some(continuous("20°", 0.3)),
                    Some(continuous("50%", 0.5)),
                    Some(continuous("0%", 0.0)),
                ],
                error: None,
            }],
        }
    }

    #[test]
    fn the_tabs_are_the_eight_feature_groups_in_desk_order() {
        let titles: Vec<&str> = EncoderTab::ALL.iter().map(|tab| tab.title()).collect();
        assert_eq!(
            titles,
            ["Dimmer", "Position", "Gobo", "Color", "Beam", "Focus", "Control", "Shapers"]
        );
        for tab in EncoderTab::ALL {
            assert_eq!(tab.pool(), tab.title());
        }
        assert_eq!(EncoderTab::default(), EncoderTab::Dimmer);
    }

    #[test]
    fn each_tab_fills_its_parameter_slots_and_leaves_the_rest_empty() {
        let table = one_fixture_table();

        let dimmer = encoder_slots(&table, &[1], EncoderTab::Dimmer);
        assert_eq!(dimmer[0].as_ref().unwrap().label, "Dimmer");
        assert_eq!(dimmer[0].as_ref().unwrap().value, "50%");
        assert!(dimmer[1..].iter().all(Option::is_none), "others greyed");

        let position = encoder_slots(&table, &[1], EncoderTab::Position);
        let labels: Vec<&str> = position
            .iter()
            .flatten()
            .map(|slot| slot.label.as_str())
            .collect();
        assert_eq!(labels, ["Pan", "Tilt"]);
        assert!(position[2..].iter().all(Option::is_none));

        let color = encoder_slots(&table, &[1], EncoderTab::Color);
        let labels: Vec<&str> = color
            .iter()
            .flatten()
            .map(|slot| slot.label.as_str())
            .collect();
        assert_eq!(labels, ["Red", "Green", "Blue", "White"]);
        assert!(color.iter().all(Option::is_some));

        let gobo = encoder_slots(&table, &[1], EncoderTab::Gobo);
        assert_eq!(gobo[0].as_ref().unwrap().label, "Gobo");
        assert_eq!(gobo[0].as_ref().unwrap().value, "Open");
        assert!(gobo[1..].iter().all(Option::is_none));

        let beam = encoder_slots(&table, &[1], EncoderTab::Beam);
        let labels: Vec<&str> = beam
            .iter()
            .flatten()
            .map(|slot| slot.label.as_str())
            .collect();
        assert_eq!(labels, ["Strobe"], "Beam holds the shutter and strobe pool");
        assert!(beam[1..].iter().all(Option::is_none));

        let focus = encoder_slots(&table, &[1], EncoderTab::Focus);
        let labels: Vec<&str> = focus
            .iter()
            .flatten()
            .map(|slot| slot.label.as_str())
            .collect();
        assert_eq!(
            labels,
            ["Zoom", "Focus"],
            "Zoom and Focus share the Focus tab"
        );
        assert!(focus[2..].iter().all(Option::is_none));

        for tab in [EncoderTab::Control, EncoderTab::Shapers] {
            let slots = encoder_slots(&table, &[1], tab);
            assert!(
                slots.iter().all(Option::is_none),
                "{tab:?} has no parameters"
            );
        }
    }

    #[test]
    fn a_selection_shows_mixed_values_and_only_shared_parameters() {
        let mut table = one_fixture_table();
        let first = table.rows[0].clone();
        let mut second = first.clone();
        second.number = 2;
        second.values[0] = Some(continuous("25%", 0.25));
        second.values[1] = Some(continuous("10°", 0.52));
        second.values[2] = None;
        second.values[7] = None;
        table.rows.push(second);

        let slots = encoder_slots(&table, &[1, 2], EncoderTab::Dimmer);
        assert_eq!(slots[0].as_ref().unwrap().value, "Mixed");
        assert_eq!(slots[0].as_ref().unwrap().level, 0.5);

        let position = encoder_slots(&table, &[1, 2], EncoderTab::Position);
        assert_eq!(position[0].as_ref().unwrap().label, "Pan");
        assert_eq!(position[0].as_ref().unwrap().value, "Mixed");
        assert!(position[1].is_none(), "Tilt is missing on fixture 2");

        let gobo = encoder_slots(&table, &[1, 2], EncoderTab::Gobo);
        assert!(gobo.iter().all(Option::is_none));
    }

    #[test]
    fn an_empty_or_stale_selection_shows_no_parameters() {
        let table = one_fixture_table();
        for selection in [vec![], vec![99], vec![1, 99]] {
            let slots = encoder_slots(&table, &selection, EncoderTab::Dimmer);
            assert!(
                slots.iter().all(Option::is_none),
                "{selection:?} has no complete target"
            );
        }
    }

    #[test]
    fn a_continuous_wheel_step_sends_an_at_command_and_clamps() {
        let table = one_fixture_table();
        let dimmer = encoder_slots(&table, &[1], EncoderTab::Dimmer)[0]
            .clone()
            .unwrap();
        assert_eq!(step_command(&dimmer, 1).as_deref(), Some("At Dimmer 51"));
        assert_eq!(step_command(&dimmer, -1).as_deref(), Some("At Dimmer 49"));
        assert_eq!(step_command(&dimmer, 60).as_deref(), Some("At Dimmer 100"));
        assert_eq!(step_command(&dimmer, -60).as_deref(), Some("At Dimmer 0"));
        assert_eq!(step_command(&dimmer, 0), None);

        let at_top = EncoderParameter {
            level: 1.0,
            ..dimmer.clone()
        };
        assert_eq!(step_command(&at_top, 1), None);
        let at_bottom = EncoderParameter {
            level: 0.0,
            ..dimmer
        };
        assert_eq!(step_command(&at_bottom, -1), None);

        let pan = encoder_slots(&table, &[1], EncoderTab::Position)[0]
            .clone()
            .unwrap();
        assert_eq!(step_command(&pan, 1).as_deref(), Some("At Pan 51"));
        let fractional = EncoderParameter {
            level: 0.1234,
            ..pan
        };
        assert_eq!(
            step_command(&fractional, 1).as_deref(),
            Some("At Pan 13.34")
        );
    }

    #[test]
    fn a_discrete_wheel_steps_one_set_at_a_time_and_stops_at_the_ends() {
        let table = one_fixture_table();
        let gobo = encoder_slots(&table, &[1], EncoderTab::Gobo)[0]
            .clone()
            .unwrap();
        assert_eq!(step_command(&gobo, 1).as_deref(), Some("At Gobo 15"));
        assert_eq!(step_command(&gobo, 2).as_deref(), Some("At Gobo 34"));
        assert_eq!(step_command(&gobo, -1), None, "Open is the first set");
        assert_eq!(step_command(&gobo, 20).as_deref(), Some("At Gobo 94"));
        assert_eq!(step_command(&gobo, 0), None);

        let last = EncoderParameter {
            current_set: Some(5),
            level: 0.94,
            value: "Gobo 5".into(),
            ..gobo
        };
        assert_eq!(step_command(&last, 1), None, "the last set is the end");
        assert_eq!(step_command(&last, -2).as_deref(), Some("At Gobo 54"));
    }

    #[test]
    fn the_knob_pointer_follows_the_value_or_the_set_position() {
        let table = one_fixture_table();
        let dimmer = encoder_slots(&table, &[1], EncoderTab::Dimmer)[0]
            .clone()
            .unwrap();
        assert!((dimmer.knob_fraction() - 0.5).abs() < 1e-6);

        let gobo = encoder_slots(&table, &[1], EncoderTab::Gobo)[0]
            .clone()
            .unwrap();
        assert_eq!(gobo.knob_fraction(), 0.0);
        let middle = EncoderParameter {
            current_set: Some(2),
            ..gobo.clone()
        };
        assert!((middle.knob_fraction() - 0.4).abs() < 1e-6);
        let last = EncoderParameter {
            current_set: Some(5),
            ..gobo
        };
        assert_eq!(last.knob_fraction(), 1.0);
    }

    fn app_with_library() -> App {
        let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/fixtures");
        App::load(AppOptions {
            library: Some(library),
            start_runtime: false,
            journal: JournalChoice::Off,
            ..AppOptions::default()
        })
        .unwrap()
    }

    #[test]
    fn an_encoder_step_changes_the_fixture_through_the_command_layer() {
        let app = app_with_library();
        app.execute(r#"Patch Fixture 1 At 1.001 Type "Generic Moving Wash" Mode "12ch""#)
            .unwrap();
        app.execute("Fixture 1").unwrap();
        app.execute("Master Grand At 50").unwrap();
        app.execute("Fixture 1 At Full").unwrap();
        let mut model = Model::new();

        let snapshot = app.snapshot();
        assert_eq!(snapshot.desk.selection, [1]);
        let focus = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Focus,
        );
        let focus_labels: Vec<&str> = focus
            .iter()
            .flatten()
            .map(|slot| slot.label.as_str())
            .collect();
        assert_eq!(focus_labels, ["Zoom", "Focus"]);
        let beam = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Beam,
        );
        let beam_labels: Vec<&str> = beam
            .iter()
            .flatten()
            .map(|slot| slot.label.as_str())
            .collect();
        assert_eq!(beam_labels, ["Strobe"]);
        let position = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Position,
        );
        let pan = position[0].as_ref().unwrap();
        assert_eq!(pan.label, "Pan");
        assert_eq!(pan.value, "0°");
        let command = step_command(pan, 1).unwrap();
        assert_eq!(command, "At Pan 51");
        model.run(&app, &command).unwrap();
        assert_eq!(model.last_echo(), Some(command.as_str()));

        let snapshot = app.snapshot();
        let position = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Position,
        );
        let pan = position[0].as_ref().unwrap();
        assert_eq!(pan.value, "5.4°", "51% of the -270..270 range");
        assert!((pan.level - 0.51).abs() < 1e-9);

        // The grand master dims the sheet, but the Dimmer encoder edits the
        // programmer value: 100% at a 50% master shows 100% on the bar and
        // steps to 99%, not from the mastered 50% reading.
        let dimmer = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Dimmer,
        )[0]
        .clone()
        .unwrap();
        assert_eq!(dimmer.value, "100%");
        assert!((dimmer.level - 1.0).abs() < 1e-9);
        let command = step_command(&dimmer, -1).unwrap();
        assert_eq!(command, "At Dimmer 99");
        model.run(&app, &command).unwrap();
        let snapshot = app.snapshot();
        let dimmer = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Dimmer,
        )[0]
        .clone()
        .unwrap();
        assert_eq!(dimmer.value, "99%");
        assert!((dimmer.level - 0.99).abs() < 1e-9);

        // Blackout scales the Fixture Sheet to 0%, but the Dimmer encoder still
        // reads and steps the programmer value.
        app.execute("Blackout").unwrap();
        let snapshot = app.snapshot();
        let row = snapshot
            .listings
            .sheet
            .iter()
            .find(|row| row.number == 1)
            .expect("fixture 1 is in the sheet");
        let cell = row
            .cells
            .iter()
            .find(|cell| cell.key == "Dimmer")
            .expect("the wash has a Dimmer cell");
        assert_eq!(cell.value.text, "0%", "the Fixture Sheet stays mastered");
        assert_eq!(cell.value.level, 0.0);
        assert_eq!(cell.value.base_text, "99%");
        let dimmer = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Dimmer,
        )[0]
        .clone()
        .unwrap();
        assert_eq!(dimmer.value, "99%");
        let command = step_command(&dimmer, -1).unwrap();
        assert_eq!(command, "At Dimmer 98");
        model.run(&app, &command).unwrap();
        let snapshot = app.snapshot();
        let dimmer = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Dimmer,
        )[0]
        .clone()
        .unwrap();
        assert_eq!(dimmer.value, "98%");
        assert!((dimmer.level - 0.98).abs() < 1e-9);
        app.execute("Blackout Off").unwrap();

        app.execute(r#"Patch Fixture 2 At 1.013 Type "Generic Moving Spot" Mode "12ch""#)
            .unwrap();
        app.execute("Fixture 2").unwrap();
        let snapshot = app.snapshot();
        let focus = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Focus,
        );
        let focus_labels: Vec<&str> = focus
            .iter()
            .flatten()
            .map(|slot| slot.label.as_str())
            .collect();
        assert_eq!(focus_labels, ["Zoom", "Focus"]);
        let beam = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Beam,
        );
        let beam_labels: Vec<&str> = beam
            .iter()
            .flatten()
            .map(|slot| slot.label.as_str())
            .collect();
        assert_eq!(beam_labels, ["Prism"], "the spot's Beam page holds Prism");
        let gobo = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Gobo,
        );
        let gobo = gobo[0].as_ref().unwrap();
        assert_eq!(gobo.label, "Gobo");
        assert_eq!(gobo.value, "Open");
        let command = step_command(gobo, 1).unwrap();
        assert_eq!(command, "At Gobo 15.49");
        model.run(&app, &command).unwrap();

        let snapshot = app.snapshot();
        let gobo = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Gobo,
        );
        let gobo = gobo[0].as_ref().unwrap();
        assert_eq!(gobo.value, "Breakup");
        assert_eq!(gobo.current_set, Some(1));
    }
}
