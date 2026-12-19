//! The generic value input behind every editable cell.
//!
//! A pane does not grow its own editor for an editable value. It opens the
//! shared input dialog with the value's current text, its kind and the preset
//! pool that applies, and the dialog turns the finished input into one command.
//! The helpers here are headless and tested; the egui drawing lives in
//! `gui/input.rs`.

use openlight_app::{format_cue_number, CueTriggerKind, PlaybackRow, PoolRow};

/// The largest fade or delay the engine accepts, in seconds (24 hours).
pub const MAX_SECONDS: f64 = 86_400.0;

/// The editable columns of the Sequence Sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CueField {
    Name,
    Trigger,
    Fade,
    Delay,
    Mib,
}

impl CueField {
    pub fn label(self) -> &'static str {
        match self {
            CueField::Name => "Name",
            CueField::Trigger => "Trig",
            CueField::Fade => "Fade",
            CueField::Delay => "Delay",
            CueField::Mib => "MIB",
        }
    }

    /// The preset feature pool whose presets apply to this field. Cue settings
    /// are not attribute values, so no preset pool applies to them; the shared
    /// input dialog still shows its preset column with an explicit empty state.
    /// Attribute editors will name their feature here.
    pub fn preset_pool(self) -> Option<&'static str> {
        None
    }
}

/// The text a Sequence Sheet cell shows for one cue field.
pub fn cue_field_text(row: &PlaybackRow, field: CueField) -> String {
    match field {
        CueField::Name => row.cue_name.clone(),
        CueField::Trigger => row.trigger.clone(),
        CueField::Fade => format_seconds_display(row.fade),
        CueField::Delay => format_seconds_display(row.delay),
        CueField::Mib => if row.mib { "yes" } else { "-" }.to_string(),
    }
}

/// The text the input dialog starts with. It is the value behind the cell:
/// raw text for a name, plain seconds for timings, and the trigger's stored
/// time for `Follow`/`Time` (the kind travels beside it).
pub fn cue_field_input(row: &PlaybackRow, field: CueField) -> String {
    match field {
        CueField::Name => row.cue_name.clone(),
        CueField::Trigger => format_seconds_value(row.trigger_time),
        CueField::Fade => format_seconds_value(row.fade),
        CueField::Delay => format_seconds_value(row.delay),
        CueField::Mib => String::new(),
    }
}

/// Seconds as a sheet cell shows them, e.g. `2.5s` or `0.0s`.
pub fn format_seconds_display(seconds: f64) -> String {
    format!("{seconds:.1}s")
}

/// Seconds as the input field shows them, with no trailing zeroes: `2`,
/// `2.5`, `0.001`. Keeps up to three decimals so opening and applying a value
/// does not round it away.
pub fn format_seconds_value(seconds: f64) -> String {
    let rounded = (seconds * 1000.0).round() / 1000.0;
    let mut text = format!("{rounded:.3}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

/// Parse a time value in seconds. A trailing `s` is accepted because operators
/// type `2.5s`; the result must be a finite number inside `0..=MAX_SECONDS`.
pub fn parse_seconds(text: &str) -> Result<f64, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("enter a time in seconds".to_string());
    }
    let numeric = trimmed
        .strip_suffix('s')
        .or_else(|| trimmed.strip_suffix('S'))
        .unwrap_or(trimmed)
        .trim_end();
    let value: f64 = numeric
        .parse()
        .map_err(|_| format!("`{trimmed}` is not a number of seconds"))?;
    if !value.is_finite() || !(0.0..=MAX_SECONDS).contains(&value) {
        return Err(format!("time must be between 0 and {MAX_SECONDS} seconds"));
    }
    Ok(value)
}

/// Quote one command argument. Only the quote character is escaped, matching
/// the command parser, so a Windows path or a backslash stays literal.
pub fn quote_arg(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\\\""))
}

/// The command that sets one cue field from the dialog's input. Every command
/// names the sequence explicitly, so the edit lands in the sheet the operator
/// right-clicked even if the active sequence changes.
pub fn cue_value_command(
    sequence: u16,
    cue: f64,
    field: CueField,
    text: &str,
    trigger_kind: CueTriggerKind,
    mib: bool,
) -> Result<String, String> {
    let number = format_cue_number(cue);
    match field {
        CueField::Name => Ok(format!(
            "Cue {number} Name {} Sequence {sequence}",
            quote_arg(text)
        )),
        CueField::Trigger => match trigger_kind {
            CueTriggerKind::Go => Ok(format!("Cue {number} Trigger Go Sequence {sequence}")),
            CueTriggerKind::Follow | CueTriggerKind::Time => {
                let seconds = parse_seconds(text)?;
                Ok(format!(
                    "Cue {number} Trigger {} {} Sequence {sequence}",
                    trigger_kind.label(),
                    format_seconds_value(seconds)
                ))
            }
        },
        CueField::Fade | CueField::Delay => {
            let seconds = parse_seconds(text)?;
            Ok(format!(
                "Cue {number} {} {} Sequence {sequence}",
                field.label(),
                format_seconds_value(seconds)
            ))
        }
        CueField::Mib => Ok(format!(
            "Cue {number} Mib {} Sequence {sequence}",
            if mib { "On" } else { "Off" }
        )),
    }
}

/// Presets in the pool that applies to the value being edited. With no
/// applicable pool this is empty, which the dialog says plainly.
pub fn applicable_presets<'a>(pools: &'a [PoolRow], feature: Option<&str>) -> Vec<&'a PoolRow> {
    let Some(feature) = feature else {
        return Vec::new();
    };
    pools
        .iter()
        .filter(|row| row.kind == "Preset" && row.detail.eq_ignore_ascii_case(feature))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> PlaybackRow {
        PlaybackRow {
            sequence: 2,
            sequence_name: "Main".into(),
            cue: 1.5,
            cue_name: "Look one".into(),
            trigger: "Follow 1.5s".into(),
            trigger_kind: CueTriggerKind::Follow,
            trigger_time: 1.5,
            fade: 2.0,
            delay: 0.5,
            mib: true,
            blocked: false,
            values: 3,
            running: None,
            active: true,
        }
    }

    #[test]
    fn a_seconds_value_round_trips_through_the_input_text() {
        assert_eq!(format_seconds_value(0.0), "0");
        assert_eq!(format_seconds_value(2.0), "2");
        assert_eq!(format_seconds_value(2.5), "2.5");
        assert_eq!(format_seconds_value(2.25), "2.25");
        assert_eq!(parse_seconds("2").unwrap(), 2.0);
        assert_eq!(parse_seconds("2.5s").unwrap(), 2.5);
        assert_eq!(parse_seconds(" 0 ").unwrap(), 0.0);
        for value in [0.0, 0.5, 1.0, 2.25, 12.001, 86_400.0] {
            let text = format_seconds_value(value);
            assert!((parse_seconds(&text).unwrap() - value).abs() < 1e-9);
        }
    }

    #[test]
    fn bad_seconds_are_rejected_with_a_clear_reason() {
        assert!(parse_seconds("").unwrap_err().contains("seconds"));
        assert!(parse_seconds("fast").unwrap_err().contains("not a number"));
        assert!(parse_seconds("-1").unwrap_err().contains("between 0"));
        assert!(parse_seconds("86401").unwrap_err().contains("between 0"));
        assert!(parse_seconds("NaN").unwrap_err().contains("between 0"));
    }

    #[test]
    fn cue_cells_read_the_stored_values() {
        let row = row();
        assert_eq!(cue_field_text(&row, CueField::Name), "Look one");
        assert_eq!(cue_field_text(&row, CueField::Trigger), "Follow 1.5s");
        assert_eq!(cue_field_text(&row, CueField::Fade), "2.0s");
        assert_eq!(cue_field_text(&row, CueField::Delay), "0.5s");
        assert_eq!(cue_field_text(&row, CueField::Mib), "yes");
        assert_eq!(cue_field_input(&row, CueField::Fade), "2");
        assert_eq!(cue_field_input(&row, CueField::Delay), "0.5");
        assert_eq!(cue_field_input(&row, CueField::Trigger), "1.5");
        assert_eq!(cue_field_input(&row, CueField::Name), "Look one");
    }

    #[test]
    fn cue_field_commands_edit_one_field_in_the_named_sequence() {
        assert_eq!(
            cue_value_command(
                2,
                1.5,
                CueField::Name,
                "Look \"A\"",
                CueTriggerKind::Go,
                false
            )
            .unwrap(),
            "Cue 1.5 Name \"Look \\\"A\\\"\" Sequence 2"
        );
        assert_eq!(
            cue_value_command(2, 1.5, CueField::Name, "", CueTriggerKind::Go, false).unwrap(),
            "Cue 1.5 Name \"\" Sequence 2"
        );
        assert_eq!(
            cue_value_command(2, 1.5, CueField::Fade, "3.5", CueTriggerKind::Go, false).unwrap(),
            "Cue 1.5 Fade 3.5 Sequence 2"
        );
        assert_eq!(
            cue_value_command(2, 1.5, CueField::Delay, "0.25s", CueTriggerKind::Go, false).unwrap(),
            "Cue 1.5 Delay 0.25 Sequence 2"
        );
        assert_eq!(
            cue_value_command(2, 1.5, CueField::Mib, "", CueTriggerKind::Go, true).unwrap(),
            "Cue 1.5 Mib On Sequence 2"
        );
        assert_eq!(
            cue_value_command(2, 1.5, CueField::Mib, "", CueTriggerKind::Go, false).unwrap(),
            "Cue 1.5 Mib Off Sequence 2"
        );
        assert_eq!(
            cue_value_command(2, 1.5, CueField::Trigger, "", CueTriggerKind::Go, false).unwrap(),
            "Cue 1.5 Trigger Go Sequence 2"
        );
        assert_eq!(
            cue_value_command(
                2,
                1.5,
                CueField::Trigger,
                "1.5",
                CueTriggerKind::Follow,
                false
            )
            .unwrap(),
            "Cue 1.5 Trigger Follow 1.5 Sequence 2"
        );
        assert_eq!(
            cue_value_command(2, 1.5, CueField::Trigger, "2", CueTriggerKind::Time, false).unwrap(),
            "Cue 1.5 Trigger Time 2 Sequence 2"
        );
        assert!(
            cue_value_command(2, 1.5, CueField::Fade, "-2", CueTriggerKind::Go, false).is_err()
        );
        assert!(cue_value_command(
            2,
            1.5,
            CueField::Trigger,
            "x",
            CueTriggerKind::Follow,
            false
        )
        .is_err());
    }

    #[test]
    fn presets_are_filtered_to_the_pool_that_applies() {
        let pools = vec![
            PoolRow {
                kind: "Preset".into(),
                number: 1,
                name: "Warm".into(),
                detail: "Color".into(),
                active: false,
            },
            PoolRow {
                kind: "Preset".into(),
                number: 2,
                name: "Low".into(),
                detail: "Dimmer".into(),
                active: false,
            },
            PoolRow {
                kind: "Group".into(),
                number: 1,
                name: "All".into(),
                detail: "1 + 2".into(),
                active: false,
            },
        ];
        assert!(applicable_presets(&pools, None).is_empty());
        let color = applicable_presets(&pools, Some("color"));
        assert_eq!(color.len(), 1);
        assert_eq!(color[0].number, 1);
        assert_eq!(applicable_presets(&pools, Some("Dimmer"))[0].number, 2);
        assert!(applicable_presets(&pools, Some("Gobo")).is_empty());
    }
}
