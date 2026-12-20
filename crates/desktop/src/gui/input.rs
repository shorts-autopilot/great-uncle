//! The shared value input dialog behind the right-click editable value fields.
//!
//! Right-clicking an editable value opens it: a Sequence Sheet cell, an
//! Encoder Bar box, a playback fader or the grand master, or a Patch address.
//! The layout follows the desk input interface: an `[Absolute] Edit ...`
//! header, a value preview, the numeric and edit keypad, the Specials column
//! with Presets and Channel Sets, the action keys, and Please / Clear / =.
//! Presets on the right come from the pool that applies to the value.
//! `Please` or Enter turns the entry into one command through `Model::run`;
//! Escape or the close button closes it without changing anything.

use eframe::egui::{
    self, Align2, Color32, FontId, Key, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit,
    TextStyle, Ui, Vec2,
};
use openlight_app::{CueTriggerKind, PoolRow, SheetRow};
use openlight_desktop::encoder::EncoderParameter;
use openlight_desktop::input::{
    applicable_presets, format_percent_value, CueField, InputEdit, ValueInput, ValueKind,
};

use super::{Desktop, DANGER, MUTED};

const KEY: [f32; 2] = [48.0, 34.0];
const WIDE: [f32; 2] = [58.0, 34.0];
const SPECIAL: [f32; 2] = [80.0, 34.0];
const ACTION: [f32; 2] = [78.0, 34.0];
const KEY_GAP: f32 = 4.0;
const SIDE_WIDTH: f32 = 176.0;
const PREVIEW_WIDTH: f32 = 300.0;
const DIALOG_WIDTH: f32 = 860.0;
const DIALOG_HEIGHT: f32 = 360.0;

const KEY_BG: Color32 = Color32::from_rgb(52, 56, 64);
const PLEASE_FILL: Color32 = Color32::from_rgb(44, 108, 66);
const CLEAR_FILL: Color32 = Color32::from_rgb(112, 48, 48);
const SPECIALS_HEAD: Color32 = Color32::from_rgb(10, 12, 16);
const SPECIALS_TEXT: Color32 = Color32::from_rgb(238, 186, 72);
const SPECIAL_ACTIVE: Color32 = Color32::from_rgb(38, 68, 74);
const TEAL: Color32 = Color32::from_rgb(46, 158, 152);
const PREVIEW_BG: Color32 = Color32::from_rgb(18, 28, 46);
const PREVIEW_BORDER: Color32 = Color32::from_rgb(44, 66, 108);
const PREVIEW_FG: Color32 = Color32::from_rgb(122, 166, 250);
const PICKED_FILL: Color32 = Color32::from_rgb(44, 74, 88);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpecialPanel {
    Presets,
    ChannelSets,
}

#[derive(Debug, Clone)]
pub(super) struct InputDialog {
    pub(super) value: ValueInput,
    error: Option<String>,
    focus: bool,
    panel: SpecialPanel,
}

impl InputDialog {
    fn new(value: ValueInput) -> Self {
        Self {
            value,
            error: None,
            focus: true,
            panel: SpecialPanel::Presets,
        }
    }

    #[cfg(test)]
    pub(super) fn target(&self) -> openlight_desktop::input::InputTarget {
        self.value.target.clone()
    }

    #[cfg(test)]
    pub(super) fn text(&self) -> &str {
        &self.value.text
    }

    fn take_focus(&mut self, response: &egui::Response) {
        if self.focus {
            response.request_focus();
            self.focus = false;
        }
    }

    /// Draw the right-hand list: presets from the pool that applies, or the
    /// named channel sets of a discrete attribute.
    fn side_ui(&self, ui: &mut Ui, pools: &[PoolRow], edits: &mut Vec<InputEdit>) {
        ui.set_width(SIDE_WIDTH);
        let panel = egui::Frame::new()
            .fill(Color32::from_rgb(17, 20, 26))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(42, 48, 58)))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(SIDE_WIDTH - 12.0);
                ui.set_min_height(174.0);
                match self.panel {
                    SpecialPanel::Presets => self.presets_ui(ui, pools, edits),
                    SpecialPanel::ChannelSets => self.sets_ui(ui, edits),
                }
            });
        panel.response.on_hover_text(match self.panel {
            SpecialPanel::Presets => "Presets from the pool that applies to this value",
            SpecialPanel::ChannelSets => "Named sets of this attribute",
        });
    }

    fn presets_ui(&self, ui: &mut Ui, pools: &[PoolRow], edits: &mut Vec<InputEdit>) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Presets")
                    .strong()
                    .color(Color32::from_gray(215)),
            );
            if let Some(pool) = &self.value.pool {
                ui.label(RichText::new(pool).small().color(MUTED));
            }
        });
        ui.add_space(2.0);
        let Some(pool) = self.value.pool.clone() else {
            ui.label(
                RichText::new("No presets apply to this value.")
                    .small()
                    .color(MUTED),
            );
            return;
        };
        let presets = applicable_presets(pools, Some(&pool));
        if presets.is_empty() {
            ui.label(
                RichText::new(format!("No {pool} presets stored."))
                    .small()
                    .color(MUTED),
            );
            return;
        }
        ScrollArea::vertical()
            .id_salt("value-input-presets")
            .max_height(150.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for preset in presets {
                    let selected = self.value.selected_preset == Some(preset.number);
                    let name = if preset.name.trim().is_empty() || preset.name == "-" {
                        String::new()
                    } else {
                        format!("  {}", preset.name)
                    };
                    let label = RichText::new(format!("{}{name}", preset.number))
                        .monospace()
                        .color(Color32::from_gray(220));
                    let button = egui::Button::new(label)
                        .fill(if selected {
                            PICKED_FILL
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if selected {
                            Stroke::new(1.0_f32, TEAL)
                        } else {
                            Stroke::NONE
                        })
                        .min_size(Vec2::new(ui.available_width(), 22.0));
                    if ui
                        .add(button)
                        .on_hover_text(format!(
                            "{} {} {}",
                            preset.detail, preset.number, preset.name
                        ))
                        .clicked()
                    {
                        edits.push(InputEdit::Preset(preset.number));
                    }
                }
            });
        if let Some(number) = self.value.selected_preset {
            ui.label(
                RichText::new(format!("Please applies Preset {pool} {number}."))
                    .small()
                    .color(MUTED),
            );
        }
    }

    fn sets_ui(&self, ui: &mut Ui, edits: &mut Vec<InputEdit>) {
        ui.label(
            RichText::new("Channel Sets")
                .strong()
                .color(Color32::from_gray(215)),
        );
        ui.add_space(2.0);
        if self.value.sets.is_empty() {
            ui.label(
                RichText::new("No channel sets for this value.")
                    .small()
                    .color(MUTED),
            );
            return;
        }
        ScrollArea::vertical()
            .id_salt("value-input-sets")
            .max_height(150.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (index, set) in self.value.sets.iter().enumerate() {
                    let percent = format_percent_value(set.level.clamp(0.0, 1.0) * 100.0);
                    let label = RichText::new(format!("{}  {percent}%", set.name))
                        .monospace()
                        .color(Color32::from_gray(220));
                    let button = egui::Button::new(label)
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE)
                        .min_size(Vec2::new(ui.available_width(), 22.0));
                    if ui
                        .add(button)
                        .on_hover_text(format!("Set {} to {percent}%", set.name))
                        .clicked()
                    {
                        edits.push(InputEdit::Set(index));
                    }
                }
            });
    }
}

impl Desktop {
    /// Open the shared input dialog for one editable Sequence Sheet cell.
    pub(super) fn open_cue_input(&mut self, row: &openlight_app::PlaybackRow, field: CueField) {
        self.input = Some(InputDialog::new(ValueInput::for_cue_field(row, field)));
    }

    /// Open the shared input dialog for one Encoder Bar box. The tab's feature
    /// pool supplies the presets and the attribute's own sets fill Channel Sets.
    pub(super) fn open_attribute_input(&mut self, param: &EncoderParameter, pool: &str) {
        self.input = Some(InputDialog::new(ValueInput::for_attribute(
            &param.key,
            &param.label,
            pool,
            param.level,
            param.sets.clone(),
        )));
    }

    /// Open the shared input dialog for one playback fader or the grand
    /// master (`0`), starting from the fader's position in the snapshot.
    pub(super) fn open_playback_input(&mut self, executor: u16) {
        let percent = if executor == 0 {
            self.snapshot.desk.grand * 100.0
        } else {
            self.snapshot
                .desk
                .executors
                .iter()
                .find(|view| view.number == executor)
                .map(|view| view.fader * 100.0)
                .unwrap_or(0.0)
        };
        self.input = Some(InputDialog::new(ValueInput::for_playback(
            executor, percent,
        )));
    }

    /// Open the shared input dialog for one fixture's patch address.
    pub(super) fn open_patch_address_input(&mut self, row: &SheetRow) {
        self.input = Some(InputDialog::new(ValueInput::for_patch_address(
            row.number,
            &row.patch(),
            &row.type_key,
            &row.mode,
            &row.name,
        )));
    }

    /// Draw the input dialog, if one is open, above the workspace.
    pub(super) fn input_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.input.as_mut() else {
            return;
        };
        let pools = &self.snapshot.listings.pools;
        let screen = ctx.screen_rect();
        let pos = egui::pos2(
            (screen.center().x - DIALOG_WIDTH / 2.0).clamp(
                screen.left() + 8.0,
                (screen.right() - DIALOG_WIDTH - 8.0).max(screen.left() + 8.0),
            ),
            (screen.center().y - DIALOG_HEIGHT / 2.0).max(screen.top() + 8.0),
        );
        // A dim backdrop under the dialog blocks clicks on the workspace, so
        // another value cannot replace the entry while the dialog is open.
        egui::Area::new(egui::Id::new("value-input-backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_black_alpha(96));
            });
        let mut open = true;
        let mut apply = false;
        let mut enter_pressed = false;
        let window = egui::Window::new(dialog.value.title.clone())
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos)
            .default_width(DIALOG_WIDTH)
            .show(ctx, |ui| {
                let editable = dialog.value.kind.allows_typing();
                let mut edits: Vec<InputEdit> = Vec::new();
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(PREVIEW_BG)
                        .stroke(Stroke::new(1.0_f32, PREVIEW_BORDER))
                        .inner_margin(Margin::same(3))
                        .show(ui, |ui| {
                            let response = ui.add_enabled(
                                editable,
                                TextEdit::singleline(&mut dialog.value.text)
                                    .desired_width(PREVIEW_WIDTH)
                                    .font(TextStyle::Monospace)
                                    .text_color(PREVIEW_FG)
                                    .hint_text("value"),
                            );
                            if response.changed() {
                                dialog.value.text_changed();
                            }
                            dialog.take_focus(&response);
                        });
                    if dialog.value.kind.is_trigger() {
                        ui.separator();
                        for choice in [
                            CueTriggerKind::Go,
                            CueTriggerKind::Follow,
                            CueTriggerKind::Time,
                        ] {
                            if ui
                                .selectable_label(dialog.value.trigger == choice, choice.label())
                                .clicked()
                            {
                                edits.push(InputEdit::Trigger(choice));
                            }
                        }
                    }
                    if dialog.value.kind.is_on_off() {
                        ui.separator();
                        if ui.selectable_label(dialog.value.on, "On").clicked() {
                            edits.push(InputEdit::OnOff(true));
                        }
                        if ui.selectable_label(!dialog.value.on, "Off").clicked() {
                            edits.push(InputEdit::OnOff(false));
                        }
                    }
                });
                ui.add_space(4.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 0.0);

                    // Numeric keypad and the bottom Please / Clear / = row.
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(KEY_GAP, KEY_GAP);
                        for row in [
                            ["7", "8", "9", "+"],
                            ["4", "5", "6", "Thru"],
                            ["1", "2", "3", "-"],
                            ["0", ".", "*", "/"],
                        ] {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(KEY_GAP, 0.0);
                                for key in row {
                                    let enabled = dialog.value.key_applies(key);
                                    if key_button(ui, key, KEY, enabled, None, key_hint(key)) {
                                        edits.push(InputEdit::Key(key));
                                    }
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(KEY_GAP, 0.0);
                            let please_width = KEY[0] * 2.0 + KEY_GAP;
                            if key_button(
                                ui,
                                "Please",
                                [please_width, KEY[1]],
                                true,
                                Some(PLEASE_FILL),
                                "Apply and close",
                            ) {
                                apply = true;
                            }
                            if key_button(
                                ui,
                                "Clear",
                                KEY,
                                dialog.value.can_clear_entry(),
                                Some(CLEAR_FILL),
                                "Clear the entry",
                            ) {
                                edits.push(InputEdit::ClearEntry);
                            }
                            let _ =
                                key_button(ui, "=", KEY, false, None, "Not used for this value");
                        });
                    });

                    // Entry editing keys.
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(KEY_GAP, KEY_GAP);
                        for row in [["Back", "Del"], ["Home", "End"], ["<", ">"], ["+/-", "%"]] {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(KEY_GAP, 0.0);
                                for key in row {
                                    let (enabled, edit, hint) = edit_key(&dialog.value, key);
                                    if key_button(ui, key, WIDE, enabled, None, hint) {
                                        if let Some(edit) = edit {
                                            edits.push(edit);
                                        }
                                    }
                                }
                            });
                        }
                    });

                    // Specials: the right-hand panel switches between the
                    // presets from the value's pool and the channel sets.
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(0.0, KEY_GAP);
                        specials_header(ui);
                        if special_button(ui, "Presets", dialog.panel == SpecialPanel::Presets) {
                            dialog.panel = SpecialPanel::Presets;
                        }
                        if special_button(
                            ui,
                            "Channel Sets",
                            dialog.panel == SpecialPanel::ChannelSets,
                        ) {
                            dialog.panel = SpecialPanel::ChannelSets;
                        }
                    });

                    // Desk action keys.
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(KEY_GAP, KEY_GAP);
                        for row in [
                            ["Release", "Remove", "On"],
                            ["Off", "ChannelFunction\nDefault", "Default"],
                            ["Highlight", "Lowlight", "Zero"],
                            ["Hold", "Full", "Normal"],
                        ] {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(KEY_GAP, 0.0);
                                for label in row {
                                    let (enabled, edit, hint) = action_key(&dialog.value, label);
                                    if key_button(ui, label, ACTION, enabled, None, hint) {
                                        if let Some(edit) = edit {
                                            edits.push(edit);
                                        }
                                    }
                                }
                            });
                        }
                    });

                    // Presets from the relevant pool, or the channel sets.
                    ui.vertical(|ui| {
                        dialog.side_ui(ui, pools, &mut edits);
                    });
                });

                for edit in edits {
                    dialog.value.apply(edit);
                }
                if let Some(error) = &dialog.error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(error).color(DANGER));
                }
                // A non-interactive anchor keeps keyboard focus inside the
                // dialog when the preview cannot be typed in, so Enter still
                // applies a trigger choice or an On/Off value. It covers the
                // content drawn so far, which sits inside the window frame.
                let anchor = ui.interact(
                    ui.min_rect(),
                    ui.id().with("value-input-focus"),
                    Sense::focusable_noninteractive(),
                );
                if dialog.focus && !editable {
                    anchor.request_focus();
                    dialog.focus = false;
                }
                enter_pressed = ui.input(|input| input.key_pressed(Key::Enter));
            });
        // Enter applies only when the dialog owns the keyboard focus; a
        // background prompt that kept focus must not apply this dialog.
        if enter_pressed {
            let dialog_rect = window.as_ref().map(|shown| shown.response.rect);
            let focus_inside = match (dialog_rect, ctx.memory(|memory| memory.focused())) {
                (Some(rect), Some(id)) => ctx
                    .read_response(id)
                    .is_some_and(|response| rect.contains_rect(response.rect)),
                (Some(_), None) => true,
                (None, _) => false,
            };
            if focus_inside {
                apply = true;
            }
        }
        if apply {
            let Some(dialog) = self.input.take() else {
                return;
            };
            match dialog.value.command() {
                Ok(command) => {
                    if self.model.run(&self.app, &command).is_err() {
                        let message = self.model.message.clone();
                        let mut failed = dialog;
                        failed.error = Some(message);
                        self.input = Some(failed);
                    }
                }
                Err(message) => {
                    let mut failed = dialog;
                    failed.error = Some(message);
                    self.input = Some(failed);
                }
            }
        } else if !open {
            self.input = None;
        }
    }
}

/// One keypad or action key: dark key face, dimmed when the key does not apply
/// to the current value.
fn key_button(
    ui: &mut Ui,
    label: &str,
    size: [f32; 2],
    enabled: bool,
    fill: Option<Color32>,
    hint: &str,
) -> bool {
    let colour = if enabled {
        Color32::from_gray(232)
    } else {
        Color32::from_gray(104)
    };
    let text = if label.contains('\n') {
        RichText::new(label).small().color(colour)
    } else {
        RichText::new(label).color(colour)
    };
    let button = egui::Button::new(text)
        .fill(fill.unwrap_or(KEY_BG))
        .corner_radius(2.0);
    ui.add_enabled_ui(enabled, |ui| ui.add_sized(size, button))
        .inner
        .on_hover_text(hint)
        .clicked()
}

fn specials_header(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(SPECIAL[0], SPECIAL[1]), Sense::hover());
    ui.painter().rect_filled(rect, 2.0, SPECIALS_HEAD);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Specials",
        FontId::monospace(11.0),
        SPECIALS_TEXT,
    );
}

fn special_button(ui: &mut Ui, label: &str, active: bool) -> bool {
    let text = RichText::new(label).color(if active {
        Color32::from_gray(242)
    } else {
        Color32::from_gray(186)
    });
    let button = egui::Button::new(text)
        .fill(if active { SPECIAL_ACTIVE } else { KEY_BG })
        .stroke(if active {
            Stroke::new(1.5_f32, TEAL)
        } else {
            Stroke::NONE
        })
        .corner_radius(2.0);
    ui.add_sized(SPECIAL, button)
        .on_hover_text(match label {
            "Presets" => "Show presets from the pool that applies",
            _ => "Show this attribute's named sets",
        })
        .clicked()
}

/// What the keypad keys do for the current value.
fn key_hint(key: &str) -> &'static str {
    match key {
        "." => "Decimal point",
        "+" | "-" | "*" | "/" => "Add this character to the name",
        "Thru" => "Not used for this value",
        "%" => "Percent sign",
        _ => "Add this digit",
    }
}

/// The edit key's enabled state, edit and tooltip.
fn edit_key(value: &ValueInput, key: &str) -> (bool, Option<InputEdit>, &'static str) {
    match key {
        "Back" => (
            value.kind.allows_typing(),
            Some(InputEdit::Backspace),
            "Delete the last character",
        ),
        "Del" => (
            value.can_clear_entry(),
            Some(InputEdit::ClearEntry),
            "Clear the entry",
        ),
        "Home" => (
            value.can_home(),
            Some(InputEdit::Home),
            "Set to the minimum (0)",
        ),
        "End" => (value.can_end(), Some(InputEdit::End), "Set to 100"),
        "<" => (
            value.can_step(),
            Some(InputEdit::Step(-1.0)),
            "Step down by 1",
        ),
        ">" => (value.can_step(), Some(InputEdit::Step(1.0)), "Step up by 1"),
        "+/-" => (
            value.kind == ValueKind::Text,
            Some(InputEdit::Key("+/-")),
            "Insert a minus sign",
        ),
        "%" => (
            value.key_applies("%"),
            Some(InputEdit::Key("%")),
            "Insert a percent sign",
        ),
        _ => (false, None, "Not available for this value"),
    }
}

/// The desk action key's enabled state, edit and tooltip.
fn action_key(value: &ValueInput, label: &str) -> (bool, Option<InputEdit>, &'static str) {
    match label {
        "Remove" => (
            value.can_clear_entry(),
            Some(InputEdit::ClearEntry),
            "Clear the entry",
        ),
        "On" => (
            value.can_full(),
            Some(InputEdit::On),
            if value.kind.is_on_off() {
                "Set On"
            } else {
                "Set to 100%"
            },
        ),
        "Full" => (
            value.can_full(),
            Some(InputEdit::Full),
            if value.kind.is_on_off() {
                "Set On"
            } else {
                "Set to 100%"
            },
        ),
        "Off" => (
            value.can_full(),
            Some(InputEdit::Off),
            if value.kind.is_on_off() {
                "Set Off"
            } else {
                "Set to 0%"
            },
        ),
        "Zero" => (value.can_zero(), Some(InputEdit::Zero), "Set to 0"),
        "Normal" => (true, Some(InputEdit::Restore), "Restore the stored value"),
        _ => (false, None, "Not used for this value"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, Modifiers, Pos2, RawInput, Rect, Vec2};
    use openlight_app::{App, AppOptions, JournalChoice};
    use openlight_desktop::encoder::{encoder_slots, EncoderTab};
    use openlight_desktop::input::{parse_percent, InputTarget};
    use std::path::Path;

    fn app_with_cue() -> App {
        let gdtf = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/gdtf/openlight-demo-wash.gdtf");
        let app = App::load(AppOptions {
            gdtf: vec![gdtf],
            start_runtime: false,
            journal: JournalChoice::Off,
            ..AppOptions::default()
        })
        .unwrap();
        app.execute(r#"Patch Fixture 1 At 1.001 Type "OpenLight Demo Wash" Mode "4ch""#)
            .unwrap();
        app.execute("Fixture 1 At Full").unwrap();
        app.execute("Store Cue 1 Fade 1").unwrap();
        app.execute("Clear Values").unwrap();
        app
    }

    fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_texts(shape, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn the_dialog_starts_from_the_stored_value_and_builds_one_command() {
        let app = app_with_cue();
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let row = desktop.snapshot.listings.playback[0].clone();
        assert_eq!((row.sequence, row.cue), (1, 1.0));
        assert_eq!(row.fade, 1.0);

        desktop.open_cue_input(&row, CueField::Fade);
        let dialog = desktop.input.as_ref().expect("the dialog opens");
        assert_eq!(
            dialog.value.title,
            "[Absolute] Edit 'Cue 1 Fade' [0 .. 86400]"
        );
        assert_eq!(dialog.value.text, "1");
        assert_eq!(dialog.value.kind, ValueKind::Seconds);
        assert_eq!(dialog.value.pool, None);
        assert_eq!(
            dialog.target(),
            InputTarget::CueField {
                sequence: 1,
                cue: 1.0,
                field: CueField::Fade
            }
        );
        assert_eq!(dialog.value.command().unwrap(), "Cue 1 Fade 1 Sequence 1");

        desktop.input.as_mut().unwrap().value.text = "2.5".into();
        let command = desktop.input.as_ref().unwrap().value.command().unwrap();
        desktop.model.run(&desktop.app, &command).unwrap();
        assert!(!desktop.model.error, "{}", desktop.model.message);
        let snapshot = desktop.app.snapshot();
        assert_eq!(snapshot.listings.playback[0].fade, 2.5);

        desktop.input.as_mut().unwrap().value.text = "fast".into();
        assert!(desktop.input.as_ref().unwrap().value.command().is_err());
    }

    #[test]
    fn enter_applies_the_dialog_through_the_model() {
        let app = app_with_cue();
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let row = desktop.snapshot.listings.playback[0].clone();
        desktop.open_cue_input(&row, CueField::Name);
        desktop.input.as_mut().unwrap().value.text = "Opening".into();

        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| desktop.input_dialog(ctx),
        );
        assert!(
            desktop.input.is_some(),
            "drawing alone does not close the dialog"
        );

        let enter = RawInput {
            screen_rect: Some(screen),
            events: vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(enter, |ctx| desktop.input_dialog(ctx));
        assert!(
            desktop.input.is_none(),
            "Enter applies and closes the dialog"
        );
        assert!(!desktop.model.error, "{}", desktop.model.message);
        let snapshot = desktop.app.snapshot();
        assert_eq!(snapshot.listings.playback[0].cue_name, "Opening");
    }

    #[test]
    fn clicking_a_keypad_key_edits_the_entry() {
        let app = app_with_cue();
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let row = desktop.snapshot.listings.playback[0].clone();
        desktop.open_cue_input(&row, CueField::Fade);
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let run = |events: Vec<Event>, desktop: &mut Desktop| {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| desktop.input_dialog(ctx),
            )
        };
        let _ = run(Vec::new(), &mut desktop);
        let output = run(Vec::new(), &mut desktop);
        let mut places = Vec::new();
        for clipped in &output.shapes {
            collect_places(&clipped.shape, &mut places);
        }
        let (_, at) = places
            .iter()
            .find(|(text, _)| text == "7")
            .expect("the 7 key is painted");
        let click = egui::pos2(at.x + 3.0, at.y + 6.0);
        let primary = |pressed: bool| Event::PointerButton {
            pos: click,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        let _ = run(vec![Event::PointerMoved(click)], &mut desktop);
        let _ = run(vec![primary(true)], &mut desktop);
        let _ = run(vec![primary(false)], &mut desktop);
        let dialog = desktop.input.as_ref().expect("the dialog stays open");
        assert_eq!(dialog.text(), "17", "the 7 key appends to the entry");
    }

    #[test]
    fn clicking_a_preset_then_please_applies_it_through_the_model() {
        let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/fixtures");
        let app = App::load(AppOptions {
            library: Some(library),
            start_runtime: false,
            journal: JournalChoice::Off,
            ..AppOptions::default()
        })
        .unwrap();
        app.execute(r#"Patch Fixture 1 At 1.001 Type "Generic Moving Wash" Mode "12ch""#)
            .unwrap();
        app.execute("Fixture 1 At ColorAdd_R 25").unwrap();
        app.execute(r#"Store Preset Color 1 "Warm""#).unwrap();
        app.execute("Fixture 1 At ColorAdd_R 80").unwrap();
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let slots = encoder_slots(
            &desktop.snapshot.listings.sheet_table,
            &desktop.snapshot.desk.selection,
            EncoderTab::Color,
        );
        let red = slots[0].as_ref().expect("Red is the first Color box");
        desktop.open_attribute_input(red, EncoderTab::Color.pool());

        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let run = |events: Vec<Event>, desktop: &mut Desktop| {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| desktop.input_dialog(ctx),
            )
        };
        let click_at = |desktop: &mut Desktop, label: &str| {
            let _ = run(Vec::new(), desktop);
            let output = run(Vec::new(), desktop);
            let mut places = Vec::new();
            for clipped in &output.shapes {
                collect_places(&clipped.shape, &mut places);
            }
            let (_, at) = places
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("`{label}` is painted in {places:?}"));
            egui::pos2(at.x + 4.0, at.y + 6.0)
        };
        let primary = |pos: Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        let click = click_at(&mut desktop, "1  Warm");
        let _ = run(vec![Event::PointerMoved(click)], &mut desktop);
        let _ = run(vec![primary(click, true)], &mut desktop);
        let _ = run(vec![primary(click, false)], &mut desktop);
        let dialog = desktop.input.as_ref().expect("the dialog stays open");
        assert_eq!(dialog.value.selected_preset, Some(1));
        assert_eq!(dialog.value.text, "Preset Color 1");

        let click = click_at(&mut desktop, "Please");
        let _ = run(vec![Event::PointerMoved(click)], &mut desktop);
        let _ = run(vec![primary(click, true)], &mut desktop);
        let _ = run(vec![primary(click, false)], &mut desktop);
        assert!(desktop.input.is_none(), "Please applies and closes");
        assert!(!desktop.model.error, "{}", desktop.model.message);
        let snapshot = desktop.app.snapshot();
        let cell = snapshot.listings.sheet[0]
            .cells
            .iter()
            .find(|cell| cell.key == "ColorAdd_R")
            .expect("the wash has a red cell");
        assert_eq!(cell.value.base_text, "25%");
    }

    fn collect_places(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(text) => out.push((text.galley.text().to_string(), text.pos)),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_places(shape, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn enter_applies_an_on_off_input_from_the_focus_anchor() {
        let app = app_with_cue();
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let row = desktop.snapshot.listings.playback[0].clone();
        desktop.open_cue_input(&row, CueField::Mib);
        assert!(desktop.input.as_ref().unwrap().value.kind.is_on_off());
        desktop.input.as_mut().unwrap().value.apply(InputEdit::On);

        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| desktop.input_dialog(ctx),
        );
        let enter = RawInput {
            screen_rect: Some(screen),
            events: vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(enter, |ctx| desktop.input_dialog(ctx));
        assert!(
            desktop.input.is_none(),
            "Enter applies the On/Off dialog without a typed field"
        );
        assert!(!desktop.model.error, "{}", desktop.model.message);
        assert!(desktop.app.snapshot().listings.playback[0].mib);
    }

    #[test]
    fn the_dialog_paints_the_reference_keys_and_side_panel() {
        let app = app_with_cue();
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let row = desktop.snapshot.listings.playback[0].clone();
        desktop.open_cue_input(&row, CueField::Fade);
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let run = |events: Vec<Event>, desktop: &mut Desktop| {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| desktop.input_dialog(ctx),
            )
        };
        // The window measures its content on the first frame and paints it on
        // the next, like any egui window.
        let _ = run(Vec::new(), &mut desktop);
        let output = run(Vec::new(), &mut desktop);
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect_texts(&clipped.shape, &mut texts);
        }
        for label in [
            "Please",
            "Specials",
            "Presets",
            "Channel Sets",
            "Back",
            "Home",
            "Full",
            "Normal",
            "7",
            "No presets apply to this value.",
        ] {
            assert!(
                texts.iter().any(|text| text == label),
                "missing `{label}` in {texts:?}"
            );
        }
        assert!(
            texts
                .iter()
                .any(|text| text.contains("[Absolute] Edit 'Cue 1 Fade'")),
            "title must name the field and range: {texts:?}"
        );
        assert!(
            desktop.input.is_some(),
            "drawing alone keeps the dialog open"
        );
    }

    #[test]
    fn encoder_inputs_carry_the_pool_presets_and_attribute_commands() {
        let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/fixtures");
        let app = App::load(AppOptions {
            library: Some(library),
            start_runtime: false,
            journal: JournalChoice::Off,
            ..AppOptions::default()
        })
        .unwrap();
        app.execute(r#"Patch Fixture 1 At 1.001 Type "Generic Moving Wash" Mode "12ch""#)
            .unwrap();
        app.execute("Fixture 1 At ColorAdd_R 25").unwrap();
        app.execute(r#"Store Preset Color 1 "Warm""#).unwrap();
        app.execute("Fixture 1 At ColorAdd_R 80").unwrap();

        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let slots = encoder_slots(
            &desktop.snapshot.listings.sheet_table,
            &desktop.snapshot.desk.selection,
            EncoderTab::Color,
        );
        let red = slots[0].as_ref().expect("Red is the first Color box");
        assert_eq!(red.key, "ColorAdd_R");
        desktop.open_attribute_input(red, EncoderTab::Color.pool());
        let dialog = desktop.input.as_ref().expect("the dialog opens");
        assert_eq!(dialog.value.title, "[Absolute] Edit 'Red' [0 .. 100]");
        assert_eq!(dialog.value.text, "80");
        assert_eq!(dialog.value.pool.as_deref(), Some("Color"));
        assert_eq!(dialog.value.kind, ValueKind::Percent);
        let presets: Vec<u16> = applicable_presets(
            &desktop.snapshot.listings.pools,
            dialog.value.pool.as_deref(),
        )
        .iter()
        .map(|row| row.number)
        .collect();
        assert_eq!(presets, vec![1]);

        // A typed percent sets the attribute on the selection.
        desktop.input.as_mut().unwrap().value.text = "50".into();
        let command = desktop.input.as_ref().unwrap().value.command().unwrap();
        assert_eq!(command, "At ColorAdd_R 50");
        desktop.model.run(&desktop.app, &command).unwrap();
        let snapshot = desktop.app.snapshot();
        let cell = snapshot.listings.sheet[0]
            .cells
            .iter()
            .find(|cell| cell.key == "ColorAdd_R")
            .expect("the wash has a red cell");
        assert_eq!(cell.value.base_text, "50%");

        // Choosing a preset applies it with At Preset Color 1.
        desktop.snapshot = desktop.app.snapshot();
        desktop
            .input
            .as_mut()
            .unwrap()
            .value
            .apply(InputEdit::Preset(1));
        let dialog = desktop.input.as_ref().unwrap();
        assert_eq!(dialog.value.selected_preset, Some(1));
        assert_eq!(dialog.value.text, "Preset Color 1");
        assert_eq!(dialog.value.command().unwrap(), "At Preset Color 1");
        let command = dialog.value.command().unwrap();
        desktop.model.run(&desktop.app, &command).unwrap();
        assert!(!desktop.model.error, "{}", desktop.model.message);
        let snapshot = desktop.app.snapshot();
        let cell = snapshot.listings.sheet[0]
            .cells
            .iter()
            .find(|cell| cell.key == "ColorAdd_R")
            .expect("the wash has a red cell");
        assert_eq!(cell.value.base_text, "25%");

        // Editing the text after choosing a preset drops the preset choice
        // and validates the value.
        desktop.input.as_mut().unwrap().value.text_changed();
        desktop.input.as_mut().unwrap().value.text = "101".into();
        assert!(parse_percent(&desktop.input.as_ref().unwrap().value.text).is_err());
        assert!(desktop.input.as_ref().unwrap().value.command().is_err());
    }

    #[test]
    fn playback_and_patch_inputs_build_commands_through_desktop() {
        let app = app_with_cue();
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();

        desktop.open_playback_input(0);
        let dialog = desktop.input.as_ref().unwrap();
        assert_eq!(
            dialog.value.title,
            "[Absolute] Edit 'Grand Master' [0 .. 100]"
        );
        assert_eq!(dialog.value.text, "100");
        assert_eq!(dialog.value.pool, None);
        desktop.input.as_mut().unwrap().value.text = "50".into();
        let command = desktop.input.as_ref().unwrap().value.command().unwrap();
        assert_eq!(command, "Master Grand At 50");
        desktop.model.run(&desktop.app, &command).unwrap();
        assert_eq!(desktop.app.snapshot().desk.grand, 0.5);

        desktop.snapshot = desktop.app.snapshot();
        desktop.open_playback_input(1);
        let dialog = desktop.input.as_ref().unwrap();
        assert_eq!(
            dialog.value.title,
            "[Absolute] Edit 'Executor 1' [0 .. 100]"
        );
        assert_eq!(dialog.value.text, "0");

        let row = desktop.snapshot.listings.sheet[0].clone();
        desktop.open_patch_address_input(&row);
        let dialog = desktop.input.as_ref().unwrap();
        assert_eq!(dialog.value.title, "[Absolute] Edit 'Fixture 1 Patch'");
        assert_eq!(dialog.value.text, "1.001");
        assert_eq!(dialog.value.kind, ValueKind::Address);
        desktop.input.as_mut().unwrap().value.text = "1.013".into();
        let command = desktop.input.as_ref().unwrap().value.command().unwrap();
        assert_eq!(
            command,
            "Patch Fixture 1 At 1.013 Type \"OpenLight Demo Wash\" Mode \"4ch\" Name \"Demo Wash\""
        );
        desktop.model.run(&desktop.app, &command).unwrap();
        assert!(!desktop.model.error, "{}", desktop.model.message);
        let snapshot = desktop.app.snapshot();
        assert_eq!(snapshot.listings.sheet[0].address, 13);
    }
}
