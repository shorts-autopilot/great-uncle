//! The shared value input dialog behind every editable cell.
//!
//! Right-clicking an editable Sequence Sheet cell opens it with the stored
//! value, a field that fits the value (text, number pad, trigger choices or
//! on/off) and the preset column on the right. `Please` or Enter turns the
//! entry into one command through `Model::run`; Escape or `Cancel` closes it
//! without changing anything.

use eframe::egui::{self, Color32, Key, RichText, ScrollArea, TextEdit, TextStyle, Ui};
use openlight_app::{format_cue_number, CueTriggerKind, PlaybackRow, PoolRow};
use openlight_desktop::input::{
    applicable_presets, cue_field_input, cue_value_command, CueField, MAX_SECONDS,
};

use super::{Desktop, DANGER, MUTED};

const DIALOG_WIDTH: f32 = 560.0;
const MAIN_WIDTH: f32 = 310.0;
const PRESET_WIDTH: f32 = 180.0;
const KEYPAD_BUTTON: [f32; 2] = [50.0, 27.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputKind {
    Text,
    Seconds,
    Trigger(CueTriggerKind),
    OnOff,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum InputTarget {
    CueField {
        sequence: u16,
        cue: f64,
        field: CueField,
    },
}

#[derive(Debug, Clone)]
pub(super) struct InputDialog {
    title: String,
    detail: String,
    kind: InputKind,
    text: String,
    on: bool,
    pool: Option<&'static str>,
    target: InputTarget,
    error: Option<String>,
    focus: bool,
}

impl Desktop {
    /// Open the shared input dialog for one editable Sequence Sheet cell.
    pub(super) fn open_cue_input(&mut self, row: &PlaybackRow, field: CueField) {
        let cue = format_cue_number(row.cue);
        let (kind, detail) = match field {
            CueField::Name => (InputKind::Text, "Cue name.".to_string()),
            CueField::Trigger => (
                InputKind::Trigger(row.trigger_kind),
                "Go, Follow or Time. Follow and Time wait the seconds you enter.".to_string(),
            ),
            CueField::Fade => (
                InputKind::Seconds,
                format!("Fade in seconds, 0 to {MAX_SECONDS}."),
            ),
            CueField::Delay => (
                InputKind::Seconds,
                format!("Delay in seconds, 0 to {MAX_SECONDS}."),
            ),
            CueField::Mib => (InputKind::OnOff, "Move in black for this cue.".to_string()),
        };
        self.input = Some(InputDialog {
            title: format!("Edit Cue {cue} · {}", field.label()),
            detail,
            kind,
            text: cue_field_input(row, field),
            on: row.mib,
            pool: field.preset_pool(),
            target: InputTarget::CueField {
                sequence: row.sequence,
                cue: row.cue,
                field,
            },
            error: None,
            focus: true,
        });
    }

    /// Draw the input dialog, if one is open, above the workspace.
    pub(super) fn input_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.input.as_mut() else {
            return;
        };
        let pools = &self.snapshot.listings.pools;
        let screen = ctx.screen_rect();
        let pos = egui::pos2(
            (screen.center().x - DIALOG_WIDTH / 2.0).max(screen.left() + 8.0),
            (screen.center().y - 190.0).max(screen.top() + 8.0),
        );
        // A dim backdrop under the dialog blocks clicks on the workspace, so
        // another cell cannot replace the entry while the dialog is open.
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
        let mut close = false;
        let mut enter_pressed = false;
        let window = egui::Window::new(dialog.title.clone())
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos)
            .default_width(DIALOG_WIDTH)
            .show(ctx, |ui| {
                ui.label(RichText::new(&dialog.detail).small().color(MUTED));
                ui.add_space(6.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(MAIN_WIDTH);
                        dialog.main_ui(ui);
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(PRESET_WIDTH);
                        dialog.presets_ui(ui, pools);
                    });
                });
                ui.add_space(6.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .button("Please")
                        .on_hover_text("Apply and close")
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    enter_pressed = ui.input(|input| input.key_pressed(Key::Enter));
                    if let Some(error) = &dialog.error {
                        ui.label(RichText::new(error).color(DANGER));
                    }
                });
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
            match dialog.command() {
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
        } else if close || !open {
            self.input = None;
        }
    }
}

impl InputDialog {
    #[cfg(test)]
    pub(super) fn target(&self) -> InputTarget {
        self.target
    }

    #[cfg(test)]
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    fn command(&self) -> Result<String, String> {
        let InputTarget::CueField {
            sequence,
            cue,
            field,
        } = self.target;
        let trigger_kind = match self.kind {
            InputKind::Trigger(kind) => kind,
            _ => CueTriggerKind::Go,
        };
        cue_value_command(sequence, cue, field, &self.text, trigger_kind, self.on)
    }

    fn main_ui(&mut self, ui: &mut Ui) {
        match self.kind {
            InputKind::Text => {
                ui.label(RichText::new("Name").small().color(MUTED));
                let response = ui.add(
                    TextEdit::singleline(&mut self.text)
                        .desired_width(MAIN_WIDTH)
                        .font(TextStyle::Monospace)
                        .hint_text("Cue name"),
                );
                self.take_focus(&response);
                ui.label(
                    RichText::new("Empty clears the cue name.")
                        .small()
                        .color(MUTED),
                );
            }
            InputKind::Seconds => {
                ui.label(RichText::new("Seconds").small().color(MUTED));
                self.text_field(ui, "e.g. 2.5");
                ui.add_space(4.0);
                keypad(ui, &mut self.text);
            }
            InputKind::Trigger(kind) => {
                let mut selected = kind;
                ui.horizontal(|ui| {
                    for choice in [
                        CueTriggerKind::Go,
                        CueTriggerKind::Follow,
                        CueTriggerKind::Time,
                    ] {
                        ui.selectable_value(&mut selected, choice, choice.label());
                    }
                });
                self.kind = InputKind::Trigger(selected);
                ui.add_space(4.0);
                if selected == CueTriggerKind::Go {
                    ui.label(
                        RichText::new("The cue waits for Go, Go- or Go Cue.")
                            .small()
                            .color(MUTED),
                    );
                } else {
                    ui.label(
                        RichText::new(format!("{} time in seconds", selected.label()))
                            .small()
                            .color(MUTED),
                    );
                    self.text_field(ui, "e.g. 1.5");
                    ui.add_space(4.0);
                    keypad(ui, &mut self.text);
                }
            }
            InputKind::OnOff => {
                ui.label(RichText::new("Move in black").small().color(MUTED));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.on, true, "On");
                    ui.selectable_value(&mut self.on, false, "Off");
                });
                ui.label(
                    RichText::new(
                        "On: dark fixtures jump to the non-intensity values before the fade.",
                    )
                    .small()
                    .color(MUTED),
                );
            }
        }
    }

    fn text_field(&mut self, ui: &mut Ui, hint: &str) {
        let response = ui.add(
            TextEdit::singleline(&mut self.text)
                .desired_width(MAIN_WIDTH)
                .font(TextStyle::Monospace)
                .hint_text(hint),
        );
        self.take_focus(&response);
    }

    fn take_focus(&mut self, response: &egui::Response) {
        if self.focus {
            response.request_focus();
            self.focus = false;
        }
    }

    fn presets_ui(&self, ui: &mut Ui, pools: &[PoolRow]) {
        ui.label(
            RichText::new("Presets")
                .strong()
                .color(Color32::from_gray(210)),
        );
        let Some(feature) = self.pool else {
            ui.add_space(2.0);
            ui.label(
                RichText::new("No presets apply to this value.")
                    .small()
                    .color(MUTED),
            );
            return;
        };
        let presets = applicable_presets(pools, Some(feature));
        if presets.is_empty() {
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!("No {feature} presets stored."))
                    .small()
                    .color(MUTED),
            );
            return;
        }
        ui.add_space(2.0);
        ScrollArea::vertical()
            .id_salt("value-input-presets")
            .max_height(240.0)
            .show(ui, |ui| {
                for preset in presets {
                    let name = if preset.name.trim().is_empty() || preset.name == "-" {
                        String::new()
                    } else {
                        format!("  {}", preset.name)
                    };
                    ui.label(
                        RichText::new(format!("{} {}{name}", preset.detail, preset.number))
                            .monospace()
                            .color(Color32::from_gray(220)),
                    );
                }
            });
    }
}

/// Append digits to the input field with the on-screen keypad.
fn keypad(ui: &mut Ui, text: &mut String) {
    for row in [["7", "8", "9"], ["4", "5", "6"], ["1", "2", "3"]] {
        ui.horizontal(|ui| {
            for key in row {
                if ui
                    .add_sized(KEYPAD_BUTTON, egui::Button::new(key))
                    .clicked()
                {
                    text.push_str(key);
                }
            }
        });
    }
    ui.horizontal(|ui| {
        if ui
            .add_sized(KEYPAD_BUTTON, egui::Button::new("0"))
            .clicked()
        {
            text.push('0');
        }
        if ui
            .add_sized(KEYPAD_BUTTON, egui::Button::new("."))
            .clicked()
            && !text.contains('.')
        {
            text.push('.');
        }
        if ui
            .add_sized(KEYPAD_BUTTON, egui::Button::new("Back"))
            .on_hover_text("Delete the last character")
            .clicked()
        {
            text.pop();
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Clear").clicked() {
            text.clear();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, Modifiers, Pos2, RawInput, Rect, Vec2};
    use openlight_app::{App, AppOptions, JournalChoice};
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
        assert_eq!(dialog.text, "1");
        assert_eq!(dialog.kind, InputKind::Seconds);
        assert_eq!(dialog.pool, None);
        assert_eq!(
            dialog.target,
            InputTarget::CueField {
                sequence: 1,
                cue: 1.0,
                field: CueField::Fade
            }
        );
        assert_eq!(dialog.command().unwrap(), "Cue 1 Fade 1 Sequence 1");

        desktop.input.as_mut().unwrap().text = "2.5".into();
        let command = desktop.input.as_ref().unwrap().command().unwrap();
        desktop.model.run(&desktop.app, &command).unwrap();
        assert!(!desktop.model.error, "{}", desktop.model.message);
        let snapshot = desktop.app.snapshot();
        assert_eq!(snapshot.listings.playback[0].fade, 2.5);

        desktop.input.as_mut().unwrap().text = "fast".into();
        assert!(desktop.input.as_ref().unwrap().command().is_err());
    }

    #[test]
    fn enter_applies_the_dialog_through_the_model() {
        let app = app_with_cue();
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let row = desktop.snapshot.listings.playback[0].clone();
        desktop.open_cue_input(&row, CueField::Name);
        desktop.input.as_mut().unwrap().text = "Opening".into();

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
}
