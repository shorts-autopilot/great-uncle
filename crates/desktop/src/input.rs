//! The generic value input behind the right-click editable value fields.
//!
//! A pane does not grow its own editor for an editable value. It builds a
//! [`ValueInput`] with the field's current text, its kind and the preset pool
//! that applies, and the shared dialog in `gui/input.rs` edits that value.
//! The finished entry becomes one command string through
//! [`ValueInput::command`]. Everything here is headless and tested.

use openlight_app::{format_cue_number, CueTriggerKind, PlaybackRow, PoolRow, SheetSet};

use crate::model::fader_command;
use crate::patch::{parse_address, patch_command};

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

/// Seconds as a sheet cell shows them, e.g. `2.5s` or `0.0s`.
pub fn format_seconds_display(seconds: f64) -> String {
    format!("{seconds:.1}s")
}

/// Seconds as the input field shows them, with no trailing zeroes: `2`,
/// `2.5`, `0.001`. Keeps up to three decimals so opening and applying a value
/// does not round it away.
pub fn format_seconds_value(seconds: f64) -> String {
    let rounded = (seconds * 1000.0).round() / 1000.0;
    trim_trailing_zeroes(format!("{rounded:.3}"))
}

/// Drop the trailing zeroes and a bare decimal point from a fixed-decimal
/// number, e.g. `2.500` → `2.5` and `50.00` → `50`.
fn trim_trailing_zeroes(mut text: String) -> String {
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

/// Parse a percentage, 0..=100. A trailing `%` is accepted because operators
/// type `50%`; the result is the number of percent.
pub fn parse_percent(text: &str) -> Result<f64, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("enter a value from 0 to 100".to_string());
    }
    let numeric = trimmed.strip_suffix('%').unwrap_or(trimmed).trim_end();
    let value: f64 = numeric
        .parse()
        .map_err(|_| format!("`{trimmed}` is not a percentage"))?;
    if !value.is_finite() || !(0.0..=100.0).contains(&value) {
        return Err("value must be between 0 and 100".to_string());
    }
    Ok(value)
}

/// A number of percent as the input field shows it, with no trailing zeroes:
/// `50`, `15.49`, `0`.
pub fn format_percent_value(percent: f64) -> String {
    let rounded = (percent * 100.0).round() / 100.0;
    trim_trailing_zeroes(format!("{rounded:.2}"))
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

/// What one opening of the shared input dialog edits. Every editable value
/// field in the desktop builds one of these.
#[derive(Debug, Clone, PartialEq)]
pub enum InputTarget {
    /// One editable Sequence Sheet cell, named sequence and cue.
    CueField {
        sequence: u16,
        cue: f64,
        field: CueField,
    },
    /// One encoder attribute, set with `At <attribute> <percent>`.
    Attribute { key: String, pool: String },
    /// One playback fader or the grand master; 0 is the grand master.
    Playback { executor: u16 },
    /// One fixture's patch address.
    PatchAddress {
        fixture: u16,
        type_key: String,
        mode: String,
        name: String,
    },
}

/// How the dialog reads and checks the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    /// Free text, such as a cue name.
    Text,
    /// A patch address such as `1.001`.
    Address,
    /// A time in seconds.
    Seconds,
    /// A value from 0 to 100.
    Percent,
    /// A cue trigger: `Go` takes no time, `Follow` and `Time` take seconds.
    Trigger(CueTriggerKind),
    /// An on/off setting such as move in black.
    OnOff,
}

impl ValueKind {
    /// Whether the preview field accepts typed characters for this kind.
    pub fn allows_typing(self) -> bool {
        match self {
            ValueKind::Text | ValueKind::Address | ValueKind::Seconds | ValueKind::Percent => true,
            ValueKind::Trigger(kind) => kind != CueTriggerKind::Go,
            ValueKind::OnOff => false,
        }
    }

    pub fn is_trigger(self) -> bool {
        matches!(self, ValueKind::Trigger(_))
    }

    pub fn is_on_off(self) -> bool {
        self == ValueKind::OnOff
    }

    pub fn is_percent(self) -> bool {
        self == ValueKind::Percent
    }

    /// Seconds, or the time of a `Follow`/`Time` trigger.
    pub fn is_seconds(self) -> bool {
        self == ValueKind::Seconds
            || matches!(self, ValueKind::Trigger(kind) if kind != CueTriggerKind::Go)
    }
}

/// Whether one on-screen key applies to a kind of value. The dialog uses it
/// to grey out keys that do not fit, and [`ValueInput::press_key`] uses it to
/// accept the key.
pub fn key_applies(kind: ValueKind, key: &str) -> bool {
    if !kind.allows_typing() {
        return false;
    }
    match key {
        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => true,
        "." => matches!(
            kind,
            ValueKind::Text | ValueKind::Address | ValueKind::Seconds | ValueKind::Percent
        ),
        "+" | "-" | "*" | "/" | "+/-" => kind == ValueKind::Text,
        "%" => matches!(kind, ValueKind::Percent | ValueKind::Text),
        _ => false,
    }
}

/// One click on an on-screen key, kept as data so the dialog logic stays
/// headless and testable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputEdit {
    /// Append one keypad label such as `7`, `.` or `+`.
    Key(&'static str),
    Backspace,
    ClearEntry,
    /// Step a number by whole units.
    Step(f64),
    Home,
    End,
    On,
    Off,
    Full,
    Zero,
    /// Put the stored value back.
    Restore,
    Trigger(CueTriggerKind),
    OnOff(bool),
    Preset(u16),
    Set(usize),
}

/// The value behind the shared input dialog: what it edits, the entry text,
/// the preset pool and channel sets that apply, and how to turn it into one
/// command. The dialog keeps no other value state.
#[derive(Debug, Clone)]
pub struct ValueInput {
    /// Window title, e.g. `[Absolute] Edit 'Dimmer' [0 .. 100]`.
    pub title: String,
    pub target: InputTarget,
    pub kind: ValueKind,
    /// The current entry. For a preset choice this shows `Preset <pool> <n>`.
    pub text: String,
    /// The stored value, put back by `Normal`.
    pub original: String,
    /// On/off value for an `OnOff` field.
    pub on: bool,
    pub original_on: bool,
    /// Current trigger kind for a `Trigger` field.
    pub trigger: CueTriggerKind,
    pub original_trigger: CueTriggerKind,
    /// The preset pool whose presets apply to this value, e.g. `Color`.
    pub pool: Option<String>,
    /// Named sets of a discrete attribute, for the Channel Sets panel.
    pub sets: Vec<SheetSet>,
    /// The preset chosen from the right-hand list, applied by Please.
    pub selected_preset: Option<u16>,
}

fn field_title(label: &str, range: Option<&str>) -> String {
    match range {
        Some(range) => format!("[Absolute] Edit '{label}' [{range}]"),
        None => format!("[Absolute] Edit '{label}'"),
    }
}

impl ValueInput {
    /// Open the input for one Sequence Sheet cell.
    pub fn for_cue_field(row: &PlaybackRow, field: CueField) -> Self {
        let cue = format_cue_number(row.cue);
        let label = format!("Cue {cue} {}", field.label());
        let (kind, text) = match field {
            CueField::Name => (ValueKind::Text, row.cue_name.clone()),
            CueField::Trigger => (
                ValueKind::Trigger(row.trigger_kind),
                format_seconds_value(row.trigger_time),
            ),
            CueField::Fade => (ValueKind::Seconds, format_seconds_value(row.fade)),
            CueField::Delay => (ValueKind::Seconds, format_seconds_value(row.delay)),
            CueField::Mib => (
                ValueKind::OnOff,
                if row.mib { "On" } else { "Off" }.to_string(),
            ),
        };
        let range = match field {
            CueField::Fade | CueField::Delay => Some(format!("0 .. {MAX_SECONDS}")),
            _ => None,
        };
        Self {
            title: field_title(&label, range.as_deref()),
            target: InputTarget::CueField {
                sequence: row.sequence,
                cue: row.cue,
                field,
            },
            kind,
            original: text.clone(),
            text,
            on: row.mib,
            original_on: row.mib,
            trigger: row.trigger_kind,
            original_trigger: row.trigger_kind,
            pool: None,
            sets: Vec::new(),
            selected_preset: None,
        }
    }

    /// Open the input for one encoder box: a percentage of the attribute, with
    /// the presets of its feature pool and the attribute's channel sets.
    pub fn for_attribute(
        key: &str,
        label: &str,
        pool: &str,
        level: f64,
        sets: Vec<SheetSet>,
    ) -> Self {
        let text = format_percent_value(level.clamp(0.0, 1.0) * 100.0);
        Self {
            title: field_title(label, Some("0 .. 100")),
            target: InputTarget::Attribute {
                key: key.to_string(),
                pool: pool.to_string(),
            },
            kind: ValueKind::Percent,
            original: text.clone(),
            text,
            on: false,
            original_on: false,
            trigger: CueTriggerKind::Go,
            original_trigger: CueTriggerKind::Go,
            pool: Some(pool.to_string()),
            sets,
            selected_preset: None,
        }
    }

    /// Open the input for one playback fader or the grand master (`0`).
    pub fn for_playback(executor: u16, percent: f64) -> Self {
        let label = if executor == 0 {
            "Grand Master".to_string()
        } else {
            format!("Executor {executor}")
        };
        let text = format_percent_value(percent.clamp(0.0, 100.0));
        Self {
            title: field_title(&label, Some("0 .. 100")),
            target: InputTarget::Playback { executor },
            kind: ValueKind::Percent,
            original: text.clone(),
            text,
            on: false,
            original_on: false,
            trigger: CueTriggerKind::Go,
            original_trigger: CueTriggerKind::Go,
            pool: None,
            sets: Vec::new(),
            selected_preset: None,
        }
    }

    /// Open the input for one fixture's patch address.
    pub fn for_patch_address(
        fixture: u16,
        address: &str,
        type_key: &str,
        mode: &str,
        name: &str,
    ) -> Self {
        let text = address.to_string();
        Self {
            title: field_title(&format!("Fixture {fixture} Patch"), None),
            target: InputTarget::PatchAddress {
                fixture,
                type_key: type_key.to_string(),
                mode: mode.to_string(),
                name: name.to_string(),
            },
            kind: ValueKind::Address,
            original: text.clone(),
            text,
            on: false,
            original_on: false,
            trigger: CueTriggerKind::Go,
            original_trigger: CueTriggerKind::Go,
            pool: None,
            sets: Vec::new(),
            selected_preset: None,
        }
    }

    /// Whether one on-screen keypad key applies right now.
    pub fn key_applies(&self, key: &str) -> bool {
        key_applies(self.kind, key)
            && !(key == "." && self.kind != ValueKind::Text && self.text.contains('.'))
    }

    /// Append one keypad label. Typing replaces a chosen preset.
    pub fn press_key(&mut self, key: &str) -> bool {
        if !self.key_applies(key) {
            return false;
        }
        if self.selected_preset.take().is_some() {
            self.text.clear();
        }
        // `+/-` toggles the sign of a name entry; the other keys insert their
        // own label.
        self.text.push_str(if key == "+/-" { "-" } else { key });
        true
    }

    pub fn can_clear_entry(&self) -> bool {
        !self.text.is_empty() || self.selected_preset.is_some()
    }

    pub fn clear_entry(&mut self) {
        self.text.clear();
        self.selected_preset = None;
    }

    /// Remove the last character of the entry.
    pub fn backspace(&mut self) {
        if self.selected_preset.take().is_some() {
            self.text.clear();
            return;
        }
        self.text.pop();
    }

    /// A typed edit in the preview field cancels a chosen preset.
    pub fn text_changed(&mut self) {
        self.selected_preset = None;
    }

    pub fn can_step(&self) -> bool {
        self.kind.is_percent() || self.kind.is_seconds()
    }

    pub fn can_home(&self) -> bool {
        self.can_step()
    }

    pub fn can_end(&self) -> bool {
        self.kind.is_percent()
    }

    pub fn can_full(&self) -> bool {
        self.kind.is_percent() || self.kind.is_on_off()
    }

    pub fn can_zero(&self) -> bool {
        self.can_step() || self.kind.is_on_off()
    }

    /// Step a percentage or seconds value by whole units, clamped to range.
    pub fn step(&mut self, delta: f64) -> bool {
        if self.kind.is_percent() {
            let base = parse_percent(&self.text)
                .or_else(|_| parse_percent(&self.original))
                .unwrap_or(0.0);
            let next = (base + delta).clamp(0.0, 100.0);
            self.selected_preset = None;
            self.text = format_percent_value(next);
            true
        } else if self.kind.is_seconds() {
            let base = parse_seconds(&self.text)
                .or_else(|_| parse_seconds(&self.original))
                .unwrap_or(0.0);
            let next = (base + delta).clamp(0.0, MAX_SECONDS);
            self.selected_preset = None;
            self.text = format_seconds_value(next);
            true
        } else {
            false
        }
    }

    /// `Home`: the bottom of the range.
    pub fn home(&mut self) -> bool {
        if !self.can_home() {
            return false;
        }
        self.selected_preset = None;
        self.text = "0".to_string();
        true
    }

    /// `End`: the top of a percentage range.
    pub fn end(&mut self) -> bool {
        if !self.can_end() {
            return false;
        }
        self.selected_preset = None;
        self.text = "100".to_string();
        true
    }

    /// Set full: 100% or On.
    pub fn full(&mut self) -> bool {
        if !self.can_full() {
            return false;
        }
        match self.kind {
            ValueKind::OnOff => self.set_onoff(true),
            _ => {
                self.selected_preset = None;
                self.text = "100".to_string();
            }
        }
        true
    }

    /// Set zero: 0, 0 seconds or Off.
    pub fn zero(&mut self) -> bool {
        if !self.can_zero() {
            return false;
        }
        match self.kind {
            ValueKind::OnOff => self.set_onoff(false),
            _ => {
                self.selected_preset = None;
                self.text = "0".to_string();
            }
        }
        true
    }

    pub fn set_onoff(&mut self, on: bool) {
        self.on = on;
        self.text = if on { "On" } else { "Off" }.to_string();
    }

    /// Change the trigger kind while keeping the stored time text.
    pub fn set_trigger(&mut self, kind: CueTriggerKind) {
        self.trigger = kind;
        self.kind = ValueKind::Trigger(kind);
    }

    /// Put the stored value and trigger kind back (`Normal`).
    pub fn restore(&mut self) {
        self.text = self.original.clone();
        self.on = self.original_on;
        if self.kind.is_trigger() {
            self.trigger = self.original_trigger;
            self.kind = ValueKind::Trigger(self.original_trigger);
        }
        self.selected_preset = None;
    }

    /// Choose a preset from the right-hand list. Please then applies it.
    pub fn select_preset(&mut self, number: u16) {
        if let InputTarget::Attribute { pool, .. } = &self.target {
            self.selected_preset = Some(number);
            self.text = format!("Preset {pool} {number}");
        }
    }

    /// Choose one named channel set: its level becomes the entered percent.
    pub fn select_set(&mut self, set: &SheetSet) {
        if self.kind.is_percent() {
            self.selected_preset = None;
            self.text = format_percent_value(set.level.clamp(0.0, 1.0) * 100.0);
        }
    }

    /// Apply one on-screen edit.
    pub fn apply(&mut self, edit: InputEdit) {
        match edit {
            InputEdit::Key(key) => {
                self.press_key(key);
            }
            InputEdit::Backspace => self.backspace(),
            InputEdit::ClearEntry => self.clear_entry(),
            InputEdit::Step(delta) => {
                self.step(delta);
            }
            InputEdit::Home => {
                self.home();
            }
            InputEdit::End => {
                self.end();
            }
            InputEdit::On | InputEdit::Full => {
                self.full();
            }
            InputEdit::Off | InputEdit::Zero => {
                self.zero();
            }
            InputEdit::Restore => self.restore(),
            InputEdit::Trigger(kind) => self.set_trigger(kind),
            InputEdit::OnOff(on) => self.set_onoff(on),
            InputEdit::Preset(number) => self.select_preset(number),
            InputEdit::Set(index) => {
                if let Some(set) = self.sets.get(index).cloned() {
                    self.select_set(&set);
                }
            }
        }
    }

    /// The one command Please or Enter runs for this entry.
    pub fn command(&self) -> Result<String, String> {
        if let InputTarget::Attribute { pool, .. } = &self.target {
            if let Some(number) = self.selected_preset {
                return Ok(format!("At Preset {pool} {number}"));
            }
        }
        match &self.target {
            InputTarget::CueField {
                sequence,
                cue,
                field,
            } => cue_value_command(*sequence, *cue, *field, &self.text, self.trigger, self.on),
            InputTarget::Attribute { key, .. } => {
                let percent = parse_percent(&self.text)?;
                Ok(format!("At {key} {}", format_percent_value(percent)))
            }
            InputTarget::Playback { executor } => {
                let percent = parse_percent(&self.text)?;
                Ok(fader_command(*executor, percent / 100.0))
            }
            InputTarget::PatchAddress {
                fixture,
                type_key,
                mode,
                name,
            } => {
                let (universe, address) = parse_address(&self.text)
                    .ok_or_else(|| "address must look like 1.001".to_string())?;
                Ok(patch_command(
                    *fixture, universe, address, type_key, mode, name,
                ))
            }
        }
    }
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

    fn color_set(name: &str, level: f64) -> SheetSet {
        SheetSet {
            name: name.into(),
            level,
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
    fn a_percent_value_round_trips_through_the_input_text() {
        assert_eq!(parse_percent("50").unwrap(), 50.0);
        assert_eq!(parse_percent("50%").unwrap(), 50.0);
        assert_eq!(parse_percent(" 15.49 ").unwrap(), 15.49);
        assert_eq!(parse_percent("0").unwrap(), 0.0);
        assert_eq!(parse_percent("100").unwrap(), 100.0);
        assert_eq!(format_percent_value(50.0), "50");
        assert_eq!(format_percent_value(15.49), "15.49");
        assert_eq!(format_percent_value(0.0), "0");
        assert_eq!(format_percent_value(100.0), "100");
        assert!(parse_percent("").unwrap_err().contains("0 to 100"));
        assert!(parse_percent("fast")
            .unwrap_err()
            .contains("not a percentage"));
        assert!(parse_percent("-1")
            .unwrap_err()
            .contains("between 0 and 100"));
        assert!(parse_percent("101")
            .unwrap_err()
            .contains("between 0 and 100"));
        assert!(parse_percent("NaN")
            .unwrap_err()
            .contains("between 0 and 100"));
    }

    #[test]
    fn cue_cells_read_the_stored_values() {
        let row = row();
        assert_eq!(cue_field_text(&row, CueField::Name), "Look one");
        assert_eq!(cue_field_text(&row, CueField::Trigger), "Follow 1.5s");
        assert_eq!(cue_field_text(&row, CueField::Fade), "2.0s");
        assert_eq!(cue_field_text(&row, CueField::Delay), "0.5s");
        assert_eq!(cue_field_text(&row, CueField::Mib), "yes");
        assert_eq!(ValueInput::for_cue_field(&row, CueField::Fade).text, "2");
        assert_eq!(ValueInput::for_cue_field(&row, CueField::Delay).text, "0.5");
        assert_eq!(
            ValueInput::for_cue_field(&row, CueField::Trigger).text,
            "1.5"
        );
        assert_eq!(
            ValueInput::for_cue_field(&row, CueField::Name).text,
            "Look one"
        );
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

    #[test]
    fn cue_inputs_start_from_the_stored_value_and_title() {
        let row = row();
        let fade = ValueInput::for_cue_field(&row, CueField::Fade);
        assert_eq!(fade.title, "[Absolute] Edit 'Cue 1.5 Fade' [0 .. 86400]");
        assert_eq!(fade.kind, ValueKind::Seconds);
        assert_eq!(fade.text, "2");
        assert_eq!(fade.pool, None);
        assert_eq!(fade.command().unwrap(), "Cue 1.5 Fade 2 Sequence 2");
        assert_eq!(
            fade.target,
            InputTarget::CueField {
                sequence: 2,
                cue: 1.5,
                field: CueField::Fade
            }
        );

        let name = ValueInput::for_cue_field(&row, CueField::Name);
        assert_eq!(name.title, "[Absolute] Edit 'Cue 1.5 Name'");
        assert_eq!(name.kind, ValueKind::Text);

        let mut trigger = ValueInput::for_cue_field(&row, CueField::Trigger);
        assert_eq!(trigger.kind, ValueKind::Trigger(CueTriggerKind::Follow));
        assert_eq!(trigger.text, "1.5");
        trigger.set_trigger(CueTriggerKind::Go);
        assert_eq!(trigger.command().unwrap(), "Cue 1.5 Trigger Go Sequence 2");

        let mib = ValueInput::for_cue_field(&row, CueField::Mib);
        assert_eq!(mib.kind, ValueKind::OnOff);
        assert_eq!(mib.text, "On");
        assert_eq!(mib.command().unwrap(), "Cue 1.5 Mib On Sequence 2");
    }

    #[test]
    fn attribute_inputs_build_at_commands_and_keep_their_pool_and_sets() {
        let mut input = ValueInput::for_attribute(
            "Gobo",
            "Gobo",
            "Gobo",
            0.1549,
            vec![color_set("Open", 0.03), color_set("Gobo 1", 0.1549)],
        );
        assert_eq!(input.title, "[Absolute] Edit 'Gobo' [0 .. 100]");
        assert_eq!(input.kind, ValueKind::Percent);
        assert_eq!(input.pool.as_deref(), Some("Gobo"));
        assert_eq!(input.text, "15.49");
        assert_eq!(input.command().unwrap(), "At Gobo 15.49");
        assert_eq!(input.sets.len(), 2);

        input.text = "50%".into();
        assert_eq!(input.command().unwrap(), "At Gobo 50");
        input.text = "fast".into();
        assert!(input.command().is_err());

        input.apply(InputEdit::Set(1));
        assert_eq!(input.text, "15.49");
        input.apply(InputEdit::Set(0));
        assert_eq!(input.text, "3");

        input.apply(InputEdit::Preset(4));
        assert_eq!(input.selected_preset, Some(4));
        assert_eq!(input.text, "Preset Gobo 4");
        assert_eq!(input.command().unwrap(), "At Preset Gobo 4");
        input.apply(InputEdit::Key("7"));
        assert_eq!(input.selected_preset, None);
        assert_eq!(input.text, "7");
        assert_eq!(input.command().unwrap(), "At Gobo 7");
    }

    #[test]
    fn playback_and_patch_targets_build_their_commands() {
        let mut grand = ValueInput::for_playback(0, 50.0);
        assert_eq!(grand.title, "[Absolute] Edit 'Grand Master' [0 .. 100]");
        assert_eq!(grand.text, "50");
        assert_eq!(grand.pool, None);
        assert_eq!(grand.command().unwrap(), "Master Grand At 50");
        grand.text = "50.5".into();
        assert_eq!(grand.command().unwrap(), "Master Grand At 51");

        let executor = ValueInput::for_playback(3, 63.0);
        assert_eq!(executor.title, "[Absolute] Edit 'Executor 3' [0 .. 100]");
        assert_eq!(executor.command().unwrap(), "Executor 3 At 63");

        let mut address =
            ValueInput::for_patch_address(4, "1.001", "OpenLight Demo Wash", "4ch", "Wash 4");
        assert_eq!(address.title, "[Absolute] Edit 'Fixture 4 Patch'");
        assert_eq!(address.kind, ValueKind::Address);
        assert_eq!(
            address.command().unwrap(),
            "Patch Fixture 4 At 1.001 Type \"OpenLight Demo Wash\" Mode \"4ch\" Name \"Wash 4\""
        );
        address.text = "2.101".into();
        assert_eq!(
            address.command().unwrap(),
            "Patch Fixture 4 At 2.101 Type \"OpenLight Demo Wash\" Mode \"4ch\" Name \"Wash 4\""
        );
        address.text = "nope".into();
        assert!(address.command().is_err());
    }

    #[test]
    fn keypad_keys_edit_the_entry_and_respect_the_kind() {
        let mut percent = ValueInput::for_playback(1, 50.0);
        percent.clear_entry();
        assert_eq!(percent.text, "");
        assert!(percent.press_key("2"));
        assert!(percent.press_key("5"));
        assert!(percent.press_key("."));
        assert!(percent.press_key("%"));
        assert_eq!(percent.text, "25.%");
        assert_eq!(percent.command().unwrap(), "Executor 1 At 25");
        assert!(!percent.press_key("."), "a second dot is refused");
        assert!(!percent.press_key("+"), "symbols do not apply to numbers");
        assert!(!percent.press_key("Thru"));
        percent.backspace();
        assert_eq!(percent.text, "25.");
        percent.backspace();
        assert_eq!(percent.text, "25");

        percent.apply(InputEdit::Step(-30.0));
        assert_eq!(percent.text, "0", "steps clamp at zero");
        percent.apply(InputEdit::Step(5.0));
        assert_eq!(percent.text, "5");
        percent.apply(InputEdit::Home);
        assert_eq!(percent.text, "0");
        percent.apply(InputEdit::End);
        assert_eq!(percent.text, "100");

        let mut seconds = ValueInput::for_playback(1, 0.0);
        seconds.kind = ValueKind::Seconds;
        seconds.text = "1.5".into();
        seconds.apply(InputEdit::Step(1.0));
        assert_eq!(seconds.text, "2.5");
        assert!(!seconds.press_key("%"));
        assert!(
            !seconds.key_applies("End"),
            "only percentages have a top key"
        );

        let mut name = ValueInput::for_cue_field(&row(), CueField::Name);
        name.clear_entry();
        for key in ["L", "o", "o", "k"] {
            assert!(!name.press_key(key), "keys use the pad labels");
        }
        for key in ["7", "+", "-", "*", "/", "%"] {
            assert!(name.press_key(key), "{key} is a name character");
        }
        assert_eq!(name.text, "7+-*/%");

        let mut address = ValueInput::for_patch_address(1, "", "T", "M", "N");
        assert!(address.press_key("1"));
        assert!(address.press_key("."));
        assert!(address.press_key("0"));
        assert!(!address.press_key("."), "one dot in an address");
        assert!(!address.press_key("-"));
        assert_eq!(address.text, "1.0");
    }

    #[test]
    fn action_keys_set_full_zero_on_off_and_restore() {
        let mut percent = ValueInput::for_playback(1, 50.0);
        percent.apply(InputEdit::On);
        assert_eq!(percent.text, "100");
        percent.apply(InputEdit::Off);
        assert_eq!(percent.text, "0");
        percent.apply(InputEdit::Zero);
        assert_eq!(percent.text, "0");
        percent.apply(InputEdit::Full);
        assert_eq!(percent.text, "100");
        percent.apply(InputEdit::Restore);
        assert_eq!(percent.text, "50");
        assert_eq!(percent.command().unwrap(), "Executor 1 At 50");

        let mut mib = ValueInput::for_cue_field(&row(), CueField::Mib);
        assert!(mib.can_full());
        mib.apply(InputEdit::Off);
        assert!(!mib.on);
        assert_eq!(mib.text, "Off");
        assert_eq!(mib.command().unwrap(), "Cue 1.5 Mib Off Sequence 2");
        mib.apply(InputEdit::On);
        assert!(mib.on);
        assert_eq!(mib.text, "On");
        mib.apply(InputEdit::OnOff(false));
        assert_eq!(mib.text, "Off");
        mib.apply(InputEdit::Restore);
        assert!(mib.on, "restore puts the stored move-in-black back");
        assert_eq!(mib.text, "On");

        let mut seconds = ValueInput::for_cue_field(&row(), CueField::Fade);
        seconds.apply(InputEdit::Zero);
        assert_eq!(seconds.text, "0");
        assert!(!seconds.can_full());
        assert!(!seconds.full());
        assert_eq!(seconds.text, "0");

        let mut trigger = ValueInput::for_cue_field(&row(), CueField::Trigger);
        assert_eq!(trigger.trigger, CueTriggerKind::Follow);
        trigger.apply(InputEdit::Trigger(CueTriggerKind::Time));
        assert_eq!(trigger.kind, ValueKind::Trigger(CueTriggerKind::Time));
        assert_eq!(
            trigger.command().unwrap(),
            "Cue 1.5 Trigger Time 1.5 Sequence 2"
        );
        trigger.apply(InputEdit::Restore);
        assert_eq!(trigger.trigger, CueTriggerKind::Follow);
        assert_eq!(trigger.text, "1.5");
    }
}
