//! The Patch window, the fixture library and the insert form.
//!
//! The table lists patched fixtures and edits the address and the four inverts.
//! `Insert New Fixture` opens the library over the whole screen, and picking a
//! mode opens the insert form, which patches one line per fixture on Please.
//! Every edit is command text run through `Model`; nothing writes to the engine
//! directly.

use std::collections::BTreeSet;

use eframe::egui;
use eframe::egui::{
    Align, Align2, Button, Color32, FontId, Key, Label, Layout, Margin, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, TextEdit, TextStyle, Ui, UiBuilder, Vec2,
};
use openlight_app::{FixtureTypeRow, SheetRow};
use openlight_desktop::patch::{
    first_free_address, first_free_fixture, format_address, import_command, invert_command,
    overlaps, parse_address, patch_command, Axis, INVERTS,
};

use super::{Desktop, ACCENT, DANGER, MUTED, OK, SCREEN, WINDOW, WINDOW_HEADER, WINDOW_OUTLINE};

const TYPE_BLUE: Color32 = Color32::from_rgb(104, 152, 226);
const PATCH_SELECTED: Color32 = Color32::from_rgb(52, 66, 84);
const FIELD_LABEL: Color32 = Color32::from_gray(190);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Step {
    #[default]
    Library,
    Form,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    Show,
    #[default]
    Library,
}

#[derive(Debug, Clone)]
struct Editing {
    fixture: u16,
    address: String,
    focus: bool,
}

#[derive(Debug, Clone)]
struct InsertForm {
    type_key: String,
    mode: String,
    footprint: u16,
    name: String,
    quantity: String,
    fid: String,
    patch: String,
    active: Field,
    error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Quantity,
    Fid,
    Patch,
}

impl InsertForm {
    fn field_mut(&mut self) -> &mut String {
        match self.active {
            Field::Name => &mut self.name,
            Field::Quantity => &mut self.quantity,
            Field::Fid => &mut self.fid,
            Field::Patch => &mut self.patch,
        }
    }

    fn push_key(&mut self, key: char) {
        if key == '.' && self.active != Field::Patch {
            return;
        }
        self.field_mut().push(key);
    }

    fn backspace(&mut self) {
        self.field_mut().pop();
    }

    fn clear(&mut self) {
        self.field_mut().clear();
    }
}

#[derive(Default)]
pub(super) struct PatchUi {
    open: bool,
    step: Step,
    tab: Tab,
    search: String,
    type_key: Option<String>,
    mode: Option<String>,
    upload: Option<String>,
    note: String,
    select_last: bool,
    form: Option<InsertForm>,
    editing: Option<Editing>,
}

enum PatchAction {
    Import(String),
    Insert(Vec<String>),
}

impl PatchUi {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn open_library(&mut self) {
        self.open = true;
        self.step = Step::Library;
        self.form = None;
        self.editing = None;
        self.note.clear();
    }

    /// Escape walks back one level: form to library, library to the table.
    pub(super) fn back(&mut self) -> bool {
        if self.step == Step::Form {
            self.step = Step::Library;
            self.form = None;
            return true;
        }
        self.close();
        false
    }

    pub(super) fn cancel_edit(&mut self) -> bool {
        self.editing.take().is_some()
    }

    fn close(&mut self) {
        self.open = false;
        self.form = None;
        self.editing = None;
        self.upload = None;
    }

    fn open_form(&mut self, types: &[FixtureTypeRow], rows: &[SheetRow]) {
        let Some(fixture_type) = types
            .iter()
            .find(|fixture_type| Some(&fixture_type.key) == self.type_key.as_ref())
        else {
            return;
        };
        let Some(mode) = fixture_type
            .modes
            .iter()
            .find(|mode| Some(&mode.name) == self.mode.as_ref())
        else {
            return;
        };
        let numbers: Vec<u16> = rows.iter().map(|row| row.number).collect();
        let fid = first_free_fixture(&numbers);
        let used: Vec<(u16, u16)> = rows
            .iter()
            .filter(|row| row.universe == 1)
            .map(|row| (row.address, footprint_for(types, &row.type_key, &row.mode)))
            .collect();
        let address = first_free_address(&used);
        self.form = Some(InsertForm {
            type_key: fixture_type.key.clone(),
            mode: mode.name.clone(),
            footprint: mode.footprint,
            name: format!("{} {}", fixture_type.name, fid),
            quantity: "1".into(),
            fid: fid.to_string(),
            patch: format_address(1, address),
            active: Field::Name,
            error: String::new(),
        });
        self.step = Step::Form;
    }

    fn modal_ui(
        &mut self,
        ui: &mut Ui,
        types: &[FixtureTypeRow],
        rows: &[SheetRow],
    ) -> Option<PatchAction> {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Insert New Fixtures")
                    .strong()
                    .color(Color32::from_gray(228)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .small_button(RichText::new("X").color(DANGER))
                    .on_hover_text("Close")
                    .clicked()
                {
                    close = true;
                }
            });
        });
        if close {
            self.close();
            return None;
        }
        ui.separator();
        match self.step {
            Step::Library => self.library_ui(ui, types, rows),
            Step::Form => self.form_ui(ui, types, rows),
        }
    }

    fn library_ui(
        &mut self,
        ui: &mut Ui,
        types: &[FixtureTypeRow],
        rows: &[SheetRow],
    ) -> Option<PatchAction> {
        // A dropped fixture type is the "upload" path that needs no file dialog.
        let dropped = ui.ctx().input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .find_map(|file| file.path.as_ref().map(|path| path.display().to_string()))
        });
        if let Some(path) = dropped {
            if import_command(&path).is_some() {
                self.upload = None;
                return Some(PatchAction::Import(path));
            }
            self.note = "Drop a .gdtf or .olft fixture type.".into();
        }

        let mut upload = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Search").small().color(MUTED));
            let width = (ui.available_width() - 260.0).max(120.0);
            ui.add(
                TextEdit::singleline(&mut self.search)
                    .desired_width(width)
                    .hint_text("Type to search..."),
            );
            if ui.button("Clear").clicked() {
                self.search.clear();
            }
        });
        if let Some(path) = self.upload.as_mut() {
            let mut import = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Fixture type file").small().color(MUTED));
                ui.add(
                    TextEdit::singleline(path)
                        .desired_width(380.0)
                        .hint_text("path to a .gdtf or .olft file"),
                );
                if ui.button("Import").clicked() {
                    import = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
            ui.label(
                RichText::new("Or drop the file anywhere in this window.")
                    .small()
                    .color(MUTED),
            );
            if import {
                let path = self.upload.take().unwrap_or_default();
                match import_command(&path) {
                    Some(_) => upload = Some(path),
                    None => self.note = "Use a .gdtf or .olft file.".into(),
                }
            } else if cancel {
                self.upload = None;
            }
        }
        if !self.note.is_empty() {
            ui.label(RichText::new(&self.note).small().color(MUTED));
        }

        let mut show_tab = self.tab == Tab::Show;
        let mut library_tab = self.tab == Tab::Library;
        ui.horizontal(|ui| {
            if tab_button(ui, "Show", show_tab) {
                show_tab = true;
                library_tab = false;
            }
            if tab_button(ui, "Library", library_tab) {
                library_tab = true;
                show_tab = false;
            }
        });
        self.tab = if show_tab { Tab::Show } else { Tab::Library };

        if self.select_last {
            if let Some(last) = types.last() {
                self.type_key = Some(last.key.clone());
                self.mode = last.modes.first().map(|mode| mode.name.clone());
            }
            self.select_last = false;
        }

        let used_keys: BTreeSet<String> = rows.iter().map(|row| row.type_key.clone()).collect();
        let search = self.search.trim().to_lowercase();
        let visible: Vec<&FixtureTypeRow> = types
            .iter()
            .filter(|fixture_type| match self.tab {
                Tab::Show => used_keys.contains(&fixture_type.key),
                Tab::Library => true,
            })
            .filter(|fixture_type| {
                search.is_empty()
                    || fixture_type.manufacturer.to_lowercase().contains(&search)
                    || fixture_type.name.to_lowercase().contains(&search)
            })
            .collect();

        if self
            .type_key
            .as_ref()
            .is_none_or(|key| !visible.iter().any(|fixture_type| &fixture_type.key == key))
        {
            match visible.first() {
                Some(first) => {
                    self.type_key = Some(first.key.clone());
                    self.mode = first.modes.first().map(|mode| mode.name.clone());
                }
                None => {
                    self.type_key = None;
                    self.mode = None;
                }
            }
        }

        let mut makes: Vec<(String, usize)> = Vec::new();
        for fixture_type in &visible {
            match makes.iter_mut().find(|(manufacturer, _)| {
                manufacturer.as_str() == fixture_type.manufacturer.as_str()
            }) {
                Some((_, count)) => *count += 1,
                None => makes.push((fixture_type.manufacturer.clone(), 1)),
            }
        }

        let selected_type = visible
            .iter()
            .find(|fixture_type| Some(&fixture_type.key) == self.type_key.as_ref())
            .copied();
        let selected_make = selected_type
            .map(|fixture_type| fixture_type.manufacturer.clone())
            .or_else(|| makes.first().map(|(manufacturer, _)| manufacturer.clone()))
            .unwrap_or_default();

        let mut clicked_make = None;
        let mut clicked_type = None;
        let mut clicked_mode = None;

        let column_height = (ui.available_height() - 46.0).max(150.0);
        let gap = 6.0;
        let column_width = ((ui.available_width() - gap * 2.0) / 3.0).max(140.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            ui.allocate_ui_with_layout(
                Vec2::new(column_width, column_height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(column_width);
                    column_header(ui, "Manufacturer");
                    ScrollArea::vertical()
                        .id_salt("patch-manufacturers")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(column_width);
                            for (manufacturer, count) in &makes {
                                let detail = format!(
                                    "{count} Fixture{}",
                                    if *count == 1 { "" } else { "s" }
                                );
                                if list_row(
                                    ui,
                                    manufacturer == &selected_make,
                                    manufacturer,
                                    &detail,
                                )
                                .clicked()
                                {
                                    clicked_make = Some(manufacturer.clone());
                                }
                            }
                        });
                },
            );

            ui.allocate_ui_with_layout(
                Vec2::new(column_width, column_height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(column_width);
                    column_header(ui, "Fixture");
                    ScrollArea::vertical()
                        .id_salt("patch-types")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(column_width);
                            for fixture_type in &visible {
                                if fixture_type.manufacturer != selected_make {
                                    continue;
                                }
                                let detail = format!(
                                    "{} Mode{}",
                                    fixture_type.modes.len(),
                                    if fixture_type.modes.len() == 1 {
                                        ""
                                    } else {
                                        "s"
                                    }
                                );
                                if list_row(
                                    ui,
                                    Some(&fixture_type.key) == self.type_key.as_ref(),
                                    &fixture_type.name,
                                    &detail,
                                )
                                .clicked()
                                {
                                    clicked_type = Some((
                                        fixture_type.key.clone(),
                                        fixture_type.modes.first().map(|mode| mode.name.clone()),
                                    ));
                                }
                            }
                        });
                },
            );

            ui.allocate_ui_with_layout(
                Vec2::new(column_width, column_height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(column_width);
                    column_header(ui, "Mode");
                    ScrollArea::vertical()
                        .id_salt("patch-modes")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(column_width);
                            if let Some(fixture_type) = selected_type {
                                for mode in &fixture_type.modes {
                                    if list_row(
                                        ui,
                                        Some(&mode.name) == self.mode.as_ref(),
                                        &mode.name,
                                        &format!("DMX Footprint: {}", mode.footprint),
                                    )
                                    .clicked()
                                    {
                                        clicked_mode = Some(mode.name.clone());
                                    }
                                }
                                ui.add_space(8.0);
                                column_header(ui, "DMX layout");
                                if let Some(mode) = fixture_type
                                    .modes
                                    .iter()
                                    .find(|mode| Some(&mode.name) == self.mode.as_ref())
                                {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} channel{}",
                                            mode.footprint,
                                            if mode.footprint == 1 { "" } else { "s" }
                                        ))
                                        .small()
                                        .color(MUTED),
                                    );
                                    for channel in &mode.channels {
                                        let fine = channel
                                            .fine_offset
                                            .map(|fine| format!(" (fine {fine})"))
                                            .unwrap_or_default();
                                        ui.label(
                                            RichText::new(format!(
                                                "{:>3}  {}{}",
                                                channel.offset, channel.attribute, fine
                                            ))
                                            .monospace()
                                            .small()
                                            .color(Color32::from_gray(200)),
                                        );
                                    }
                                }
                            } else {
                                ui.label(
                                    RichText::new("No fixture type selected.")
                                        .small()
                                        .color(MUTED),
                                );
                            }
                        });
                },
            );
        });

        if let Some(manufacturer) = clicked_make {
            if let Some(fixture_type) = visible
                .iter()
                .find(|fixture_type| fixture_type.manufacturer == manufacturer)
            {
                self.type_key = Some(fixture_type.key.clone());
                self.mode = fixture_type.modes.first().map(|mode| mode.name.clone());
            }
        }
        if let Some((key, mode)) = clicked_type {
            self.type_key = Some(key);
            self.mode = mode;
        }
        if let Some(mode) = clicked_mode {
            self.mode = Some(mode);
        }

        let selected_type = types
            .iter()
            .find(|fixture_type| Some(&fixture_type.key) == self.type_key.as_ref());
        let selected_mode = selected_type.and_then(|fixture_type| {
            fixture_type
                .modes
                .iter()
                .find(|mode| Some(&mode.name) == self.mode.as_ref())
        });

        ui.separator();
        ui.horizontal(|ui| {
            let description = selected_type
                .map(|fixture_type| fixture_type.description.as_str())
                .filter(|description| !description.is_empty())
                .unwrap_or("No fixture types loaded. Insert one to start.");
            ui.label(RichText::new(description).small().color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let enabled = selected_type.is_some() && selected_mode.is_some();
                if ui.add_enabled(enabled, Button::new("Select")).clicked() {
                    self.open_form(types, rows);
                }
                if ui.button("Insert New Fixture Type").clicked() {
                    self.upload = Some(String::new());
                }
            });
        });

        upload.map(PatchAction::Import)
    }

    fn form_ui(
        &mut self,
        ui: &mut Ui,
        types: &[FixtureTypeRow],
        rows: &[SheetRow],
    ) -> Option<PatchAction> {
        let Some(form) = self.form.as_mut() else {
            self.step = Step::Library;
            return None;
        };
        let mut please = false;
        let mut back = false;
        ui.horizontal_top(|ui| {
            let available = ui.available_size();
            let body_height = (available.y - 60.0).max(160.0);
            let left_width = (available.x * 0.58).max(250.0);
            ui.allocate_ui_with_layout(
                Vec2::new(left_width, body_height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(left_width);
                    egui::Grid::new("insert-fixture-form")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Fixture Type").color(FIELD_LABEL));
                            ui.label(RichText::new(&form.type_key).monospace());
                            ui.end_row();

                            ui.label(RichText::new("Mode").color(FIELD_LABEL));
                            ui.label(RichText::new(&form.mode).monospace());
                            ui.end_row();

                            ui.label(RichText::new("DMX Footprint").color(FIELD_LABEL));
                            ui.label(RichText::new(form.footprint.to_string()).monospace());
                            ui.end_row();

                            field_label(ui, form.active, Field::Name, "Name");
                            let response =
                                ui.add(TextEdit::singleline(&mut form.name).desired_width(220.0));
                            if response.gained_focus() {
                                form.active = Field::Name;
                            }
                            ui.end_row();

                            field_label(ui, form.active, Field::Quantity, "Quantity");
                            let response = ui
                                .add(TextEdit::singleline(&mut form.quantity).desired_width(220.0));
                            if response.gained_focus() {
                                form.active = Field::Quantity;
                            }
                            ui.end_row();

                            field_label(ui, form.active, Field::Fid, "FID");
                            let response =
                                ui.add(TextEdit::singleline(&mut form.fid).desired_width(220.0));
                            if response.gained_focus() {
                                form.active = Field::Fid;
                            }
                            ui.end_row();

                            ui.label(RichText::new("IDType").color(FIELD_LABEL));
                            ui.label(RichText::new("Fixture").monospace());
                            ui.end_row();

                            ui.label(RichText::new("CID").color(FIELD_LABEL));
                            ui.label(RichText::new("-").monospace().color(MUTED));
                            ui.end_row();

                            field_label(ui, form.active, Field::Patch, "Patch");
                            let response = ui.add(
                                TextEdit::singleline(&mut form.patch)
                                    .desired_width(220.0)
                                    .hint_text("1.001"),
                            );
                            if response.gained_focus() {
                                form.active = Field::Patch;
                            }
                            ui.end_row();
                        });
                },
            );
            ui.add_space(10.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), body_height),
                Layout::top_down(Align::Min),
                |ui| {
                    please = keypad(ui, form);
                },
            );
        });
        if !form.error.is_empty() {
            ui.label(RichText::new(&form.error).small().color(DANGER));
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Back").clicked() {
                back = true;
            }
            ui.label(
                RichText::new("Please inserts the fixtures and closes this window.")
                    .small()
                    .color(MUTED),
            );
        });

        if back {
            self.step = Step::Library;
            self.form = None;
            return None;
        }
        if please || ui.input(|input| input.key_pressed(Key::Enter)) {
            let form = self.form.as_ref()?;
            match insert_commands(form, types, rows) {
                Ok(commands) => return Some(PatchAction::Insert(commands)),
                Err(error) => {
                    if let Some(form) = self.form.as_mut() {
                        form.error = error;
                    }
                }
            }
        }
        None
    }
}

impl Desktop {
    /// The Patch window body. Its one bottom action opens the library.
    pub(super) fn patch(&mut self, ui: &mut Ui) {
        let rows = self.snapshot.listings.sheet.clone();
        let mut commands = Vec::new();
        let mut open_library = false;
        let mut commit = None;
        // Reserve the footer before the table claims the rest of the window, or
        // the scroll area fills the body and the button is drawn out of sight.
        let table_height = (ui.available_height() - 44.0).max(80.0);
        ScrollArea::both()
            .max_height(table_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("patch-fixtures")
                    .num_columns(9)
                    .striped(true)
                    .spacing([12.0, 2.0])
                    .min_col_width(24.0)
                    .show(ui, |ui| {
                        for header in ["FID", "Name", "FixtureType", "Mode", "Patch"] {
                            ui.label(
                                RichText::new(header)
                                    .small()
                                    .strong()
                                    .color(Color32::from_gray(205)),
                            );
                        }
                        for (_, _, header, _) in INVERTS {
                            ui.label(
                                RichText::new(header)
                                    .small()
                                    .strong()
                                    .color(Color32::from_gray(205)),
                            );
                        }
                        ui.end_row();

                        // The universe strip the desk shows above the fixtures.
                        for text in ["None", "Univ", "1 Universal", "1 Default"] {
                            ui.label(RichText::new(text).small().color(MUTED));
                        }
                        ui.label("");
                        for _ in 0..4 {
                            ui.label("");
                        }
                        ui.end_row();

                        for row in &rows {
                            ui.label(
                                RichText::new(row.number.to_string())
                                    .monospace()
                                    .color(Color32::from_gray(155)),
                            );
                            ui.label(RichText::new(&row.name).monospace());
                            ui.label(RichText::new(&row.type_key).monospace().color(TYPE_BLUE));
                            ui.label(RichText::new(&row.mode).monospace().color(TYPE_BLUE));

                            let editing = self
                                .patch
                                .editing
                                .as_ref()
                                .is_some_and(|edit| edit.fixture == row.number);
                            if editing {
                                let edit = self.patch.editing.as_mut().unwrap();
                                let response = ui.add(
                                    TextEdit::singleline(&mut edit.address)
                                        .desired_width(64.0)
                                        .font(TextStyle::Monospace),
                                );
                                if std::mem::take(&mut edit.focus) {
                                    response.request_focus();
                                }
                                if response.lost_focus() {
                                    commit = Some((
                                        row.number,
                                        edit.address.clone(),
                                        row.type_key.clone(),
                                        row.mode.clone(),
                                        row.name.clone(),
                                    ));
                                }
                            } else {
                                let response = ui.add(
                                    Label::new(RichText::new(row.patch()).monospace())
                                        .sense(Sense::click()),
                                );
                                if response.secondary_clicked() {
                                    self.patch.editing = Some(Editing {
                                        fixture: row.number,
                                        address: row.patch(),
                                        focus: true,
                                    });
                                }
                                response.on_hover_text("Right-click to edit the address");
                            }

                            for (index, (axis, encoder, _, hover)) in INVERTS.iter().enumerate() {
                                let mut value = invert_value(row, *axis, *encoder);
                                ui.push_id((row.number, index), |ui| {
                                    let response =
                                        ui.checkbox(&mut value, "").on_hover_text(*hover);
                                    if response.changed() {
                                        commands.push(invert_command(
                                            row.number, *axis, *encoder, value,
                                        ));
                                    }
                                });
                            }
                            ui.end_row();
                        }
                        if rows.is_empty() {
                            ui.label(
                                RichText::new("No fixtures patched. Insert one to build the rig.")
                                    .small()
                                    .color(MUTED),
                            );
                        }
                    });
            });

        if let Some((fixture, text, type_key, mode, name)) = commit {
            match parse_address(&text) {
                Some((universe, address)) => {
                    commands.push(patch_command(
                        fixture, universe, address, &type_key, &mode, &name,
                    ));
                    self.patch.editing = None;
                }
                None => {
                    self.patch.note = "Address must look like 1.001.".into();
                }
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .add_sized([170.0, 28.0], Button::new("Insert New Fixture"))
                .clicked()
            {
                open_library = true;
            }
            if !self.patch.note.is_empty() {
                ui.label(RichText::new(&self.patch.note).small().color(MUTED));
            }
        });

        for command in commands {
            if self.model.run(&self.app, &command).is_err() {
                self.patch.note = self.model.message.clone();
            }
        }
        if open_library {
            self.show_add_picker = false;
            self.patch.open_library();
        }
    }

    /// Draw the insert flow over the whole workspace, replacing the windows.
    pub(super) fn patch_modal(&mut self, ui: &mut Ui, screen: Rect) {
        let types = self.snapshot.listings.types.clone();
        let rows = self.snapshot.listings.sheet.clone();
        ui.painter()
            .rect_filled(screen, 0.0, Color32::from_black_alpha(205));
        let rect = screen.shrink(10.0);
        let mut modal = ui.new_child(UiBuilder::new().max_rect(rect));
        modal.set_clip_rect(rect);
        let mut action = None;
        egui::Frame::new()
            .fill(WINDOW)
            .stroke(Stroke::new(1.0_f32, WINDOW_OUTLINE))
            .inner_margin(Margin::same(8))
            .show(&mut modal, |ui| {
                ui.set_min_size(rect.size() - Vec2::splat(16.0));
                action = self.patch.modal_ui(ui, &types, &rows);
            });
        if let Some(action) = action {
            self.patch_action(action);
        }
    }

    fn patch_action(&mut self, action: PatchAction) {
        match action {
            PatchAction::Import(path) => {
                let Some(command) = import_command(&path) else {
                    self.patch.note = "Use a .gdtf or .olft file.".into();
                    return;
                };
                let result = self.model.run(&self.app, &command);
                self.patch.note = self.model.message.clone();
                if result.is_ok() {
                    self.patch.select_last = true;
                }
            }
            PatchAction::Insert(commands) => {
                let mut failure = None;
                for command in commands {
                    if self.model.run(&self.app, &command).is_err() {
                        failure = Some(self.model.message.clone());
                        break;
                    }
                }
                match failure {
                    Some(error) => {
                        if let Some(form) = self.patch.form.as_mut() {
                            form.error = error;
                        }
                    }
                    None => self.patch.close(),
                }
            }
        }
    }
}

fn insert_commands(
    form: &InsertForm,
    types: &[FixtureTypeRow],
    rows: &[SheetRow],
) -> Result<Vec<String>, String> {
    let quantity: u16 = form
        .quantity
        .trim()
        .parse()
        .map_err(|_| "Quantity must be a whole number.".to_string())?;
    if quantity == 0 || quantity > 64 {
        return Err("Quantity must be 1 to 64.".into());
    }
    let fid: u16 = form
        .fid
        .trim()
        .parse()
        .map_err(|_| "FID must be a whole number.".to_string())?;
    if fid == 0 {
        return Err("FID starts at 1.".into());
    }
    let (universe, address) =
        parse_address(&form.patch).ok_or_else(|| "Patch must look like 1.001.".to_string())?;
    if form.footprint == 0 {
        return Err("This mode has no DMX channels.".into());
    }
    if fid.checked_add(quantity - 1).is_none() {
        return Err("That FID range runs past 65535.".into());
    }
    let base = form.name.trim();
    if base.is_empty() {
        return Err("Give the fixture a name.".into());
    }

    let mut used: Vec<(u16, u16)> = rows
        .iter()
        .filter(|row| row.universe == universe)
        .map(|row| (row.address, footprint_for(types, &row.type_key, &row.mode)))
        .collect();
    let mut commands = Vec::new();
    for index in 0..quantity {
        let number = fid + index;
        if rows.iter().any(|row| row.number == number) {
            return Err(format!("Fixture {number} is already patched."));
        }
        let offset = u32::from(address) + u32::from(index) * u32::from(form.footprint);
        let end = offset + u32::from(form.footprint) - 1;
        if end > 512 {
            return Err(format!("Fixture {number} runs past address 512."));
        }
        let slot = offset as u16;
        if overlaps(&used, slot, form.footprint) {
            return Err(format!(
                "Address {universe}.{slot:03} overlaps another fixture."
            ));
        }
        used.push((slot, form.footprint));
        let name = if quantity > 1 {
            format!("{base} {}", index + 1)
        } else {
            base.to_string()
        };
        commands.push(patch_command(
            number,
            universe,
            slot,
            &form.type_key,
            &form.mode,
            &name,
        ));
    }
    Ok(commands)
}

fn footprint_for(types: &[FixtureTypeRow], key: &str, mode: &str) -> u16 {
    types
        .iter()
        .find(|fixture_type| fixture_type.key == key)
        .and_then(|fixture_type| {
            fixture_type
                .modes
                .iter()
                .find(|candidate| candidate.name == mode)
        })
        .map(|mode| mode.footprint)
        .unwrap_or(1)
}

fn invert_value(row: &SheetRow, axis: Axis, encoder: bool) -> bool {
    match (axis, encoder) {
        (Axis::Pan, false) => row.invert.pan_dmx,
        (Axis::Tilt, false) => row.invert.tilt_dmx,
        (Axis::Pan, true) => row.invert.pan_encoder,
        (Axis::Tilt, true) => row.invert.tilt_encoder,
    }
}

fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> bool {
    ui.add_sized(
        Vec2::new(150.0, 26.0),
        Button::new(RichText::new(label).color(if selected {
            ACCENT
        } else {
            Color32::from_gray(190)
        }))
        .fill(if selected { SCREEN } else { WINDOW_HEADER })
        .stroke(Stroke::NONE)
        .corner_radius(0),
    )
    .clicked()
}

fn column_header(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, WINDOW_HEADER);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.0),
        Color32::from_gray(205),
    );
}

fn list_row(ui: &mut Ui, selected: bool, title: &str, detail: &str) -> Response {
    let height = if detail.is_empty() { 24.0 } else { 36.0 };
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let fill = if selected {
        PATCH_SELECTED
    } else if response.hovered() {
        Color32::from_rgb(36, 42, 52)
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 1.0, fill);
    }
    ui.painter().text(
        rect.left_top() + Vec2::new(8.0, 4.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(13.0),
        if selected {
            ACCENT
        } else {
            Color32::from_gray(212)
        },
    );
    if !detail.is_empty() {
        ui.painter().text(
            rect.left_top() + Vec2::new(8.0, 19.0),
            Align2::LEFT_TOP,
            detail,
            FontId::proportional(11.0),
            Color32::from_gray(140),
        );
    }
    response
}

fn field_label(ui: &mut Ui, active: Field, field: Field, text: &str) {
    ui.label(RichText::new(text).color(if active == field { ACCENT } else { FIELD_LABEL }));
}

fn keypad(ui: &mut Ui, form: &mut InsertForm) -> bool {
    let mut please = false;
    let width = ui.available_width();
    let button_width = ((width - 8.0) / 3.0).max(40.0);
    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
    ui.horizontal(|ui| {
        if ui
            .add_sized([(width - 4.0) / 2.0, 30.0], Button::new("Del"))
            .clicked()
        {
            form.backspace();
        }
        if ui
            .add_sized([(width - 4.0) / 2.0, 30.0], Button::new("Backspace"))
            .clicked()
        {
            form.backspace();
        }
    });
    for keys in [["7", "8", "9"], ["4", "5", "6"], ["1", "2", "3"]] {
        ui.horizontal(|ui| {
            for key in keys {
                if ui
                    .add_sized([button_width, 30.0], Button::new(key))
                    .clicked()
                {
                    form.push_key(key.chars().next().unwrap_or('0'));
                }
            }
        });
    }
    ui.horizontal(|ui| {
        if ui
            .add_sized([button_width, 30.0], Button::new("0"))
            .clicked()
        {
            form.push_key('0');
        }
        if ui
            .add_sized([button_width, 30.0], Button::new("."))
            .clicked()
        {
            form.push_key('.');
        }
        if ui
            .add_sized(
                [button_width, 30.0],
                Button::new(RichText::new("Clear").color(Color32::from_gray(230)))
                    .fill(Color32::from_rgb(96, 40, 40)),
            )
            .clicked()
        {
            form.clear();
        }
    });
    if ui
        .add_sized(
            [width, 34.0],
            Button::new(RichText::new("Please").color(Color32::from_gray(230))).fill(OK),
        )
        .on_hover_text("Insert these fixtures")
        .clicked()
    {
        please = true;
    }
    please
}
