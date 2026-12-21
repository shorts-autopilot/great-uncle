//! Pool tiles and the dialogs a pool tile opens.
//!
//! The Pools, Presets, Groups, Worlds, Filters and Effects windows draw one
//! band per pool over `Listings.pools`: a coloured header block and a grid of
//! square slots. A slot with an object is a lighter tile with its name; an
//! empty slot stays dark and blank. Clicking an object tile runs the command
//! that recalls it; right-clicking an occupied tile asks before deleting it.
//! When the command line has `Store` in it, a click on any tile opens the
//! Store dialog instead: it asks for the object's name (cue 1's name for a
//! sequence) and `Please` runs that pool's `Store` command through
//! `Model::run`.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Key, Rect, RichText, ScrollArea, Sense, Stroke,
    TextEdit, TextStyle, Ui, Vec2,
};
use openlight_app::PoolRow;
use openlight_desktop::pools::{
    band_height, band_rows, filter_choices, object_label, pool_bands, pool_columns,
    preset_features, store_note, store_pending, stored_name, tile_label, tile_tooltip, Pool,
    POOL_BAND_GAP, POOL_GAP, POOL_HEADER_WIDTH, POOL_TILE,
};
use openlight_desktop::workspace::WindowKind;

use super::{enter_in_dialog, modal_backdrop, modal_pos, Desktop, ACCENT, DANGER, MUTED};

/// A stored object's slot: lighter than the empty slots around it.
const TILE_FILL: Color32 = Color32::from_rgb(66, 72, 84);
const TILE_HOVER: Color32 = Color32::from_rgb(84, 92, 106);
const TILE_TEXT: Color32 = Color32::from_rgb(232, 235, 241);
/// A slot without an object: dark and blank.
const TILE_EMPTY: Color32 = Color32::from_rgb(27, 31, 38);
const TILE_EMPTY_HOVER: Color32 = Color32::from_rgb(36, 43, 54);
const TILE_BORDER: Color32 = Color32::from_rgb(49, 56, 67);
const TILE_EMPTY_BORDER: Color32 = Color32::from_rgb(36, 41, 50);
/// The slot number in the corner of every tile.
const TILE_NUMBER_TEXT: Color32 = Color32::from_rgb(166, 174, 188);
const TILE_NUMBER: Color32 = Color32::from_rgb(108, 116, 128);
/// Band header blocks: teal for a preset pool, blue-grey for a data pool.
const PRESET_HEADER: Color32 = Color32::from_rgb(24, 92, 90);
const DATA_HEADER: Color32 = Color32::from_rgb(44, 56, 78);
const HEADER_TEXT: Color32 = Color32::from_rgb(232, 236, 242);
const HEADER_CAPTION: Color32 = Color32::from_rgb(170, 194, 196);
const PLEASE_FILL: Color32 = Color32::from_rgb(44, 108, 66);
const DELETE_FILL: Color32 = Color32::from_rgb(132, 52, 52);
const KEY_BG: Color32 = Color32::from_rgb(52, 56, 64);
const TEAL: Color32 = Color32::from_rgb(46, 158, 152);
const PICKED_FILL: Color32 = Color32::from_rgb(44, 74, 88);

const DIALOG_WIDTH: f32 = 430.0;

/// What a click on one tile asked for; applied after the pane is drawn.
enum TileAction {
    /// Open the Store dialog for this slot, prefilled from `row` when the
    /// slot already holds an object.
    Store {
        pool: Pool,
        number: u16,
        row: Option<PoolRow>,
    },
    /// Run the recall command of the clicked object.
    Recall(String),
    /// Open the delete confirmation for this slot.
    Delete {
        pool: Pool,
        number: u16,
        row: Option<PoolRow>,
    },
}

/// The modal dialog above the workspace: the name prompt for `Store`, or the
/// confirmation for deleting a pool object.
#[derive(Debug, Clone)]
pub(super) struct PoolDialog {
    pool: Pool,
    number: u16,
    action: PoolAction,
    error: Option<String>,
    /// Focus the name field on the next frame.
    focus: bool,
}

#[derive(Debug, Clone)]
enum PoolAction {
    Store {
        name: String,
        /// The features a filter allows; empty for every other pool.
        features: Vec<String>,
        /// The slot held an object, so Please replaces it.
        existing: bool,
        /// Every feature a new filter can allow, in pool order.
        choices: Vec<String>,
    },
    Delete {
        /// `Preset Color 3 "Warm"`, shown in the question.
        label: String,
    },
}

impl PoolDialog {
    /// The Store dialog for one slot. An occupied slot starts with its stored
    /// name (and, for a filter, its stored features) so Please updates it.
    fn store(pool: Pool, number: u16, row: Option<&PoolRow>, choices: Vec<String>) -> Self {
        // A sequence tile stores cue 1, whose name is not in the listing, so
        // its field starts empty; an empty name keeps the cue's stored name.
        let name = if matches!(pool, Pool::Sequences) {
            String::new()
        } else {
            row.and_then(stored_name).unwrap_or_default().to_string()
        };
        let features = if matches!(pool, Pool::Filters) {
            row.map(stored_filter_features).unwrap_or_default()
        } else {
            Vec::new()
        };
        let existing = row.is_some();
        Self {
            pool,
            number,
            action: PoolAction::Store {
                name,
                features,
                existing,
                choices,
            },
            error: None,
            focus: true,
        }
    }

    /// The delete confirmation for one occupied slot.
    fn delete(pool: Pool, number: u16, row: Option<&PoolRow>) -> Self {
        let label = object_label(&pool, row, number);
        Self {
            pool,
            number,
            action: PoolAction::Delete { label },
            error: None,
            focus: false,
        }
    }

    /// The command target, e.g. `Preset Color 3` or `Group 1`; the window
    /// title puts `Store` or `Delete` in front of it.
    fn target(&self) -> String {
        match &self.pool {
            Pool::Presets { feature } => {
                format!("{} {feature} {}", self.pool.row_kind(), self.number)
            }
            _ => format!("{} {}", self.pool.row_kind(), self.number),
        }
    }
}

/// The pool windows' session state: the modal dialog a tile click opened. One
/// owner, so the dialog and its reset on Escape or a closed window stay
/// together; nothing here is saved.
#[derive(Debug, Default)]
pub(super) struct PoolUi {
    /// The dialog above the workspace: the Store name prompt or the delete
    /// confirmation for one pool tile.
    dialog: Option<PoolDialog>,
}

impl PoolUi {
    /// Escape cancels the open dialog. Returns `false` when there is none, so
    /// the key falls through to the rest of the desk.
    pub(super) fn escape(&mut self) -> bool {
        self.dialog.take().is_some()
    }

    /// A pool window closed: any pool dialog ends with it.
    pub(super) fn close(&mut self) {
        self.dialog = None;
    }
}

/// Whether this window kind shows pool bands.
pub(super) fn is_pool_window(kind: WindowKind) -> bool {
    matches!(
        kind,
        WindowKind::Pools
            | WindowKind::Presets
            | WindowKind::Groups
            | WindowKind::Worlds
            | WindowKind::Filters
            | WindowKind::Effects
    )
}

/// The features a stored filter allows, read back from its listing detail.
fn stored_filter_features(row: &PoolRow) -> Vec<String> {
    row.detail
        .split(',')
        .map(str::trim)
        .filter(|feature| !feature.is_empty())
        .map(str::to_string)
        .collect()
}

impl Desktop {
    /// Draw a pool window: a status bar over one band of square tiles for
    /// each pool the window shows. With `Store` in the command line the bar
    /// says so and a tile click opens the Store dialog instead of recalling.
    pub(super) fn pool_window(&mut self, ui: &mut Ui, kind: WindowKind) {
        let known = self.snapshot.listings.preset_pools.clone();
        let pools = self.snapshot.listings.pools.clone();
        let bands = pool_bands(kind, &known, &pools);
        if bands.is_empty() {
            return;
        }
        // The ordered preset pool list numbers the bands: Preset 1 is Dimmer.
        let ordered = preset_features(&known, &pools);
        let storing = store_pending(&self.model.input);
        let (text, colour) = if storing {
            (
                "Store in the command line: click a tile to save there".to_string(),
                ACCENT,
            )
        } else {
            let colour = if self.model.error { DANGER } else { MUTED };
            (self.model.message.clone(), colour)
        };
        ui.add(egui::Label::new(RichText::new(text).small().color(colour)).truncate());
        ui.add_space(4.0);

        let mut action: Option<TileAction> = None;
        ScrollArea::both()
            .id_salt("pool-bands")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui
                    .available_width()
                    .max(POOL_HEADER_WIDTH + POOL_GAP + POOL_TILE);
                let columns = pool_columns(width);
                for pool in &bands {
                    let rows: Vec<&PoolRow> =
                        pools.iter().filter(|row| pool.contains(row)).collect();
                    let highest = rows.iter().map(|row| row.number).max().unwrap_or(0);
                    let row_count = band_rows(highest, columns);
                    let (band, _) = ui.allocate_exact_size(
                        Vec2::new(width, band_height(row_count)),
                        Sense::hover(),
                    );
                    let clip = ui.clip_rect();
                    paint_band_header(ui, band, pool, &pool.caption(&ordered));
                    let grid_left = band.left() + POOL_HEADER_WIDTH + POOL_GAP;
                    for row_index in 0..row_count {
                        let top = band.top() + row_index as f32 * (POOL_TILE + POOL_GAP);
                        let row_rect = Rect::from_min_size(
                            egui::pos2(grid_left, top),
                            Vec2::new(width - POOL_HEADER_WIDTH - POOL_GAP, POOL_TILE),
                        );
                        // Only the rows inside the scroll viewport are drawn.
                        if !row_rect.intersects(clip) {
                            continue;
                        }
                        for column in 0..columns {
                            let index = row_index * columns + column + 1;
                            let Ok(number) = u16::try_from(index) else {
                                break;
                            };
                            let tile = Rect::from_min_size(
                                egui::pos2(grid_left + column as f32 * (POOL_TILE + POOL_GAP), top),
                                Vec2::splat(POOL_TILE),
                            );
                            let row = rows.iter().find(|row| row.number == number).copied();
                            let actionable = row.is_some() || storing;
                            let response = ui.interact(
                                tile,
                                ui.id()
                                    .with(("pool-tile", pool.row_kind(), pool.title(), number)),
                                Sense::click(),
                            );
                            let response = if actionable {
                                response.on_hover_cursor(CursorIcon::PointingHand)
                            } else {
                                response
                            };
                            let active = row.is_some_and(|row| row.active);
                            let label = row.map(|row| tile_label(pool, row));
                            paint_tile(
                                ui,
                                tile,
                                number,
                                label.as_deref(),
                                active,
                                response.hovered(),
                                storing,
                            );
                            let response = response
                                .on_hover_text(tile_tooltip(pool, row, number, active, storing));
                            if response.clicked() {
                                if storing {
                                    action = Some(TileAction::Store {
                                        pool: pool.clone(),
                                        number,
                                        row: row.cloned(),
                                    });
                                } else if let Some(row) = row {
                                    action = Some(TileAction::Recall(pool.recall_command(row)));
                                }
                            } else if response.secondary_clicked() && !storing && pool.deletable() {
                                if let Some(row) = row {
                                    action = Some(TileAction::Delete {
                                        pool: pool.clone(),
                                        number,
                                        row: Some(row.clone()),
                                    });
                                }
                            }
                        }
                    }
                    ui.add_space(POOL_BAND_GAP);
                }
            });

        match action {
            Some(TileAction::Store { pool, number, row }) => {
                self.open_store_dialog(pool, number, row);
            }
            Some(TileAction::Recall(command)) => {
                let _ = self.model.run(&self.app, &command);
            }
            Some(TileAction::Delete { pool, number, row }) => {
                self.input = None;
                self.pool_ui.dialog = Some(PoolDialog::delete(pool, number, row.as_ref()));
            }
            None => {}
        }
    }

    /// Open the Store dialog for one tile of a pool. `row` is the stored
    /// object when the slot is not empty.
    fn open_store_dialog(&mut self, pool: Pool, number: u16, row: Option<PoolRow>) {
        let choices = if matches!(pool, Pool::Filters) {
            filter_choices(&self.snapshot.listings.preset_pools)
        } else {
            Vec::new()
        };
        self.input = None;
        self.pool_ui.dialog = Some(PoolDialog::store(pool, number, row.as_ref(), choices));
    }

    /// Clear the command line when it carries `Store`: a finished, cancelled or
    /// dismissed store consumes the keyword.
    pub(super) fn clear_store_command(&mut self) {
        if store_pending(&self.model.input) {
            self.model.input.clear();
        }
    }

    /// Draw the pool dialog, if one is open, above the workspace.
    pub(super) fn pool_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.pool_ui.dialog.as_mut() else {
            return;
        };
        let title = match &dialog.action {
            PoolAction::Store { .. } => format!("Store {}", dialog.target()),
            PoolAction::Delete { .. } => format!("Delete {}", dialog.target()),
        };
        let pos = modal_pos(ctx.screen_rect(), DIALOG_WIDTH, 280.0);
        // The dim backdrop blocks clicks on the workspace, the same way the
        // shared input dialog does.
        modal_backdrop(ctx, "pool-dialog-backdrop");
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let mut enter_pressed = false;
        let window = egui::Window::new(title)
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos)
            .default_width(DIALOG_WIDTH)
            .show(ctx, |ui| {
                ui.set_width(DIALOG_WIDTH - 16.0);
                match &mut dialog.action {
                    PoolAction::Store {
                        name,
                        features,
                        existing,
                        choices,
                    } => {
                        ui.label(
                            RichText::new(store_note(&dialog.pool, *existing))
                                .small()
                                .color(MUTED),
                        );
                        let sequence = matches!(dialog.pool, Pool::Sequences);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let label = if sequence { "Cue 1 name" } else { "Name" };
                            ui.label(RichText::new(label).color(Color32::from_gray(210)));
                            let width = (ui.available_width() - 4.0).max(60.0);
                            let hint = if sequence {
                                "optional cue name"
                            } else {
                                "optional name"
                            };
                            let response = ui.add(
                                TextEdit::singleline(name)
                                    .desired_width(width)
                                    .font(TextStyle::Monospace)
                                    .hint_text(hint),
                            );
                            if dialog.focus {
                                response.request_focus();
                                dialog.focus = false;
                            }
                        });
                        if matches!(dialog.pool, Pool::Filters) {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Features the filter allows")
                                    .small()
                                    .color(MUTED),
                            );
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                                for choice in choices.iter() {
                                    let selected = features
                                        .iter()
                                        .any(|feature| feature.eq_ignore_ascii_case(choice));
                                    let button = egui::Button::new(
                                        RichText::new(choice)
                                            .size(12.0)
                                            .color(Color32::from_gray(228)),
                                    )
                                    .fill(if selected {
                                        PICKED_FILL
                                    } else {
                                        Color32::from_rgb(40, 46, 56)
                                    })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if selected { TEAL } else { TILE_BORDER },
                                    ))
                                    .corner_radius(2);
                                    if ui.add(button).clicked() {
                                        match features.iter().position(|feature| {
                                            feature.eq_ignore_ascii_case(choice)
                                        }) {
                                            Some(index) => {
                                                features.remove(index);
                                            }
                                            None => features.push(choice.clone()),
                                        }
                                    }
                                }
                            });
                        }
                        enter_pressed = ui.input(|input| input.key_pressed(Key::Enter));
                    }
                    PoolAction::Delete { label } => {
                        ui.label(
                            RichText::new(format!("Delete {label}?"))
                                .color(Color32::from_gray(228)),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("The object is removed from its pool.")
                                .small()
                                .color(MUTED),
                        );
                    }
                }
                if let Some(error) = &dialog.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(error).small().color(DANGER));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let (label, fill) = match &dialog.action {
                        PoolAction::Store { .. } => ("Please", PLEASE_FILL),
                        PoolAction::Delete { .. } => ("Delete", DELETE_FILL),
                    };
                    let primary =
                        egui::Button::new(RichText::new(label).color(Color32::from_gray(240)))
                            .fill(fill)
                            .corner_radius(2);
                    if ui.add_sized([96.0, 28.0], primary).clicked() {
                        apply = true;
                    }
                    let cancel_button =
                        egui::Button::new(RichText::new("Cancel").color(Color32::from_gray(220)))
                            .fill(KEY_BG)
                            .corner_radius(2);
                    if ui.add_sized([96.0, 28.0], cancel_button).clicked() {
                        cancel = true;
                    }
                });
            });
        // Enter applies only while the keyboard focus is inside the dialog:
        // the name field owns it after the dialog opens, so a background
        // prompt cannot apply the store.
        if enter_pressed && enter_in_dialog(ctx, window.as_ref().map(|shown| shown.response.rect)) {
            apply = true;
        }
        if apply {
            let Some(mut dialog) = self.pool_ui.dialog.take() else {
                return;
            };
            let command = match &dialog.action {
                PoolAction::Store { name, features, .. } => {
                    dialog.pool.store_command(dialog.number, name, features)
                }
                PoolAction::Delete { .. } => Ok(dialog.pool.delete_command(dialog.number)),
            };
            match command {
                Ok(command) => match self.model.run(&self.app, &command) {
                    Ok(_) => self.clear_store_command(),
                    Err(_) => {
                        dialog.error = Some(self.model.message.clone());
                        self.pool_ui.dialog = Some(dialog);
                    }
                },
                Err(message) => {
                    dialog.error = Some(message);
                    self.pool_ui.dialog = Some(dialog);
                }
            }
        } else if cancel || !open {
            self.pool_ui.dialog = None;
            self.clear_store_command();
        }
    }
}

/// Paint the coloured pool header block at the left of a band: a small caption
/// (`Preset 4`, `Data Pool`) over the pool name.
fn paint_band_header(ui: &Ui, band: Rect, pool: &Pool, caption: &str) {
    let header = Rect::from_min_size(band.min, Vec2::new(POOL_HEADER_WIDTH, band.height()));
    let painter = ui.painter().with_clip_rect(header);
    let preset = matches!(pool, Pool::Presets { .. });
    painter.rect_filled(header, 3, if preset { PRESET_HEADER } else { DATA_HEADER });
    let title = painter.layout(
        pool.title().to_string(),
        FontId::monospace(12.0),
        HEADER_TEXT,
        POOL_HEADER_WIDTH - 14.0,
    );
    let caption_height = 11.0;
    let block = caption_height + 2.0 + title.size().y;
    let top = header.center().y - block / 2.0;
    painter.text(
        egui::pos2(header.left() + 8.0, top),
        Align2::LEFT_TOP,
        caption,
        FontId::monospace(9.0),
        HEADER_CAPTION,
    );
    painter.galley(
        egui::pos2(header.left() + 8.0, top + caption_height + 2.0),
        title,
        HEADER_TEXT,
    );
}

/// Paint one square slot. An object slot is lighter and shows its label; an
/// empty slot stays dark and blank. Every slot shows its number small in the
/// corner, and an active object or a hovered clickable slot gets the accent
/// border.
fn paint_tile(
    ui: &Ui,
    rect: Rect,
    number: u16,
    label: Option<&str>,
    active: bool,
    hovered: bool,
    storing: bool,
) {
    let occupied = label.is_some();
    let (fill, border, width) = match (occupied, hovered) {
        (true, true) => (TILE_HOVER, ACCENT, 1.5_f32),
        (true, false) if active => (TILE_FILL, ACCENT, 1.5),
        (true, false) => (TILE_FILL, TILE_BORDER, 1.0),
        (false, true) if storing => (TILE_EMPTY_HOVER, ACCENT, 1.5),
        (false, _) => (TILE_EMPTY, TILE_EMPTY_BORDER, 1.0),
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 3, fill);
    painter.text(
        egui::pos2(rect.left() + 4.0, rect.top() + 2.0),
        Align2::LEFT_TOP,
        number.to_string(),
        FontId::monospace(9.0),
        if occupied {
            TILE_NUMBER_TEXT
        } else {
            TILE_NUMBER
        },
    );
    if let Some(label) = label {
        let galley = painter.layout(
            label.to_string(),
            FontId::monospace(11.0),
            TILE_TEXT,
            rect.width() - 8.0,
        );
        let pos = egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0 + 2.0,
        );
        painter.galley(pos, galley, TILE_TEXT);
    }
    painter.rect_stroke(
        rect,
        3,
        Stroke::new(width, border),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
    use openlight_app::{App, AppOptions, JournalChoice};
    use std::path::Path;

    fn app_with_wash() -> App {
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
        app
    }

    /// A wash with one object in every data pool (a group, world, filter,
    /// effect and two sequences) and an empty selection.
    fn app_with_data_pools() -> App {
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Group 1 "Front""#).unwrap();
        app.execute(r#"Store World 1 "Stage""#).unwrap();
        app.execute(r#"Store Filter 1 "Dim only" Dimmer"#).unwrap();
        app.execute(r#"Store Effect 1 "Pulse""#).unwrap();
        app.execute("Store Cue 1").unwrap();
        app.execute("Store Cue 1 Sequence 2").unwrap();
        app.execute("Clear").unwrap();
        assert!(
            app.snapshot().desk.selection.is_empty(),
            "the selection starts empty"
        );
        app
    }

    fn collect_text_places(shape: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(text) => out.push((text.galley.text().to_string(), text.pos)),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_text_places(shape, out);
                }
            }
            _ => {}
        }
    }

    fn collect_fill_rects(shape: &egui::Shape, colour: Color32, out: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Rect(rect) if rect.fill == colour => out.push(rect.rect),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_fill_rects(shape, colour, out);
                }
            }
            _ => {}
        }
    }

    /// A headless pool window drawn in one fixed pane, with the pool dialog
    /// above it, so the real click and type path can be exercised.
    struct Pane {
        ctx: Context,
        desktop: Desktop,
        kind: WindowKind,
        screen: Rect,
        pane: Rect,
        /// Draw the real command prompt above the pool pane.
        prompt: bool,
    }

    impl Pane {
        fn new(app: App, kind: WindowKind) -> Self {
            let mut desktop = Desktop::for_test(app);
            desktop.snapshot = desktop.app.snapshot();
            Self {
                ctx: Context::default(),
                desktop,
                kind,
                screen: Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0)),
                pane: Rect::from_min_size(Pos2::new(60.0, 60.0), Vec2::new(520.0, 620.0)),
                prompt: false,
            }
        }

        /// Draw the real command prompt above the pool pane, so a test can
        /// type `Store` through it.
        fn with_prompt(mut self) -> Self {
            self.prompt = true;
            self
        }

        /// A pane of any size, on a screen tall or wide enough to hold it.
        fn new_sized(app: App, kind: WindowKind, pane_size: Vec2) -> Self {
            let mut pane = Self::new(app, kind);
            pane.screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, pane_size.y + 140.0));
            pane.pane = Rect::from_min_size(Pos2::new(60.0, 60.0), pane_size);
            pane
        }

        fn run(&mut self, events: Vec<Event>) -> egui::FullOutput {
            let screen = self.screen;
            let pane = self.pane;
            let kind = self.kind;
            let prompt = self.prompt;
            let ctx = &self.ctx;
            let desktop = &mut self.desktop;
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    desktop.keys(ctx);
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            if prompt {
                                let prompt_rect =
                                    Rect::from_min_size(Pos2::ZERO, Vec2::new(520.0, 32.0));
                                ui.scope_builder(
                                    egui::UiBuilder::new().max_rect(prompt_rect),
                                    |ui| {
                                        desktop.command_prompt(ui);
                                    },
                                );
                            }
                            ui.scope_builder(egui::UiBuilder::new().max_rect(pane), |ui| {
                                desktop.pool_window(ui, kind);
                            });
                        });
                    desktop.pool_dialog(ctx);
                },
            )
        }

        /// Two settled frames, so hover state and the first layout are done.
        fn frame(&mut self) -> egui::FullOutput {
            let _ = self.run(Vec::new());
            self.run(Vec::new())
        }

        fn places(output: &egui::FullOutput) -> Vec<(String, Pos2)> {
            let mut places = Vec::new();
            for clipped in &output.shapes {
                collect_text_places(&clipped.shape, &mut places);
            }
            places
        }

        fn fills(output: &egui::FullOutput, colour: Color32) -> Vec<Rect> {
            let mut rects = Vec::new();
            for clipped in &output.shapes {
                collect_fill_rects(&clipped.shape, colour, &mut rects);
            }
            rects
        }

        fn click(&mut self, pos: Pos2) {
            let button = |pressed: bool| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            };
            let _ = self.run(vec![Event::PointerMoved(pos)]);
            let _ = self.run(vec![button(true)]);
            let _ = self.run(vec![button(false)]);
        }

        fn click_text(&mut self, label: &str) {
            let output = self.frame();
            let places = Self::places(&output);
            let (_, at) = places
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("`{label}` is painted: {places:?}"));
            self.click(Pos2::new(at.x + 4.0, at.y + 6.0));
        }

        /// Put a line in the command line, the way the prompt does.
        fn command_line(&mut self, line: &str) {
            self.desktop.model.input = line.to_string();
        }

        /// Click the empty tile 1 of the band whose header is `title`: find
        /// the band header, then the number `1` of its first tile.
        fn click_empty_tile_one(&mut self, title: &str) {
            let output = self.frame();
            let places = Self::places(&output);
            let (_, header) = places
                .iter()
                .find(|(text, _)| text == title)
                .unwrap_or_else(|| panic!("the {title} band header is painted: {places:?}"));
            let (_, number) = places
                .iter()
                .find(|(text, at)| {
                    text == "1" && at.x > header.x + 50.0 && (at.y - header.y).abs() < 75.0
                })
                .unwrap_or_else(|| panic!("the {title} 1 tile number is painted: {places:?}"));
            self.click(Pos2::new(number.x + 16.0, number.y + 24.0));
        }
    }

    #[test]
    fn the_presets_window_paints_named_tiles_on_a_square_grid() {
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Preset Color 1 "Warm""#).unwrap();
        let mut pane = Pane::new(app, WindowKind::Presets);
        let output = pane.frame();

        let occupied = Pane::fills(&output, TILE_FILL);
        let empty = Pane::fills(&output, TILE_EMPTY);
        let places = Pane::places(&output);
        assert_eq!(occupied.len(), 1, "one stored Color preset, one tile");
        let tile = occupied[0];
        assert!(
            (tile.width() - POOL_TILE).abs() < 0.01 && (tile.height() - POOL_TILE).abs() < 0.01,
            "a tile is one square of the pool grid: {tile:?}"
        );
        assert!(
            empty.len() > 10,
            "empty slots are dark tiles: {}",
            empty.len()
        );
        assert!(
            empty.iter().all(|slot| {
                (slot.width() - POOL_TILE).abs() < 0.01 && (slot.height() - POOL_TILE).abs() < 0.01
            }),
            "every slot is the same square"
        );
        assert!(
            TILE_FILL.r() > TILE_EMPTY.r()
                && TILE_FILL.g() > TILE_EMPTY.g()
                && TILE_FILL.b() > TILE_EMPTY.b(),
            "an object tile is lighter than an empty one"
        );
        assert!(
            places.iter().any(|(text, _)| text == "Warm"),
            "an object tile shows its name: {places:?}"
        );
        assert!(places.iter().any(|(text, _)| text == "Color"));
        assert!(places.iter().any(|(text, _)| text == "Preset 4"));
        assert!(places.iter().any(|(text, _)| text == "Dimmer"));
        // The next slot to the right is dark and blank: no name in it.
        let neighbour = Rect::from_min_size(
            Pos2::new(tile.right() + POOL_GAP, tile.top()),
            Vec2::splat(POOL_TILE),
        );
        assert!(
            empty
                .iter()
                .any(|slot| (slot.min - neighbour.min).length() < 0.5),
            "the Colour 2 slot sits in the next grid square"
        );
        assert!(
            !places
                .iter()
                .any(|(text, at)| text == "Warm" && !tile.contains(*at)),
            "the name stays inside its tile"
        );
    }

    #[test]
    fn clicking_an_object_tile_applies_the_preset_to_the_programmer() {
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Preset Color 1 "Warm""#).unwrap();
        app.execute("Fixture 1 At ColorAdd_R 80").unwrap();
        let mut pane = Pane::new(app, WindowKind::Presets);
        let output = pane.frame();
        let tile = Pane::fills(&output, TILE_FILL)
            .first()
            .copied()
            .expect("the Warm tile is painted");
        pane.click(tile.center());

        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        assert!(
            pane.desktop
                .model
                .message
                .contains("Applied preset Color 1 \"Warm\""),
            "{}",
            pane.desktop.model.message
        );
        let snapshot = pane.desktop.app.snapshot();
        let cell = snapshot.listings.sheet[0]
            .cells
            .iter()
            .find(|cell| cell.key == "ColorAdd_R")
            .expect("the wash has a red channel");
        assert!(
            (cell.value.base_level - 0.75).abs() < 1e-6,
            "the preset value 75 replaced the programmer value 80: {}",
            cell.value.base_level
        );
    }

    #[test]
    fn store_then_an_empty_tile_asks_for_a_name_and_stores_the_preset() {
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 40").unwrap();
        let mut pane = Pane::new(app, WindowKind::Presets);
        pane.command_line("Store");

        pane.click_empty_tile_one("Color");
        let dialog = pane
            .desktop
            .pool_ui
            .dialog
            .as_ref()
            .expect("an empty tile opens the Store dialog");
        assert_eq!(dialog.target(), "Preset Color 1");
        assert!(
            matches!(&dialog.action, PoolAction::Store { name, existing: false, .. } if name.is_empty()),
            "a new object starts with an empty name"
        );

        // The name field takes the keyboard focus; type the name.
        let _ = pane.run(Vec::new());
        let _ = pane.run(vec![Event::Text("Warm".to_string())]);
        let dialog = pane.desktop.pool_ui.dialog.as_ref().unwrap();
        assert!(
            matches!(&dialog.action, PoolAction::Store { name, .. } if name == "Warm"),
            "the typed name is in the field: {:?}",
            dialog.action
        );

        pane.click_text("Please");
        assert!(
            pane.desktop.pool_ui.dialog.is_none(),
            "Please closes the dialog"
        );
        assert!(
            pane.desktop.model.input.is_empty(),
            "a successful store clears the command line"
        );
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        let snapshot = pane.desktop.app.snapshot();
        assert!(
            snapshot
                .listings
                .pools
                .iter()
                .any(|row| row.kind == "Preset"
                    && row.detail == "Color"
                    && row.number == 1
                    && row.name == "Warm"),
            "{:?}",
            snapshot.listings.pools
        );
        let cell = snapshot.listings.sheet[0]
            .cells
            .iter()
            .find(|cell| cell.key == "ColorAdd_R")
            .expect("the wash has a red channel");
        assert!(
            (cell.value.base_level - 0.4).abs() < 1e-6,
            "the preset stored the programmer's 40: {}",
            cell.value.base_level
        );

        // The new preset tile appears in the pool with its name.
        pane.desktop.snapshot = pane.desktop.app.snapshot();
        let output = pane.frame();
        assert!(
            Pane::places(&output).iter().any(|(text, _)| text == "Warm"),
            "the stored preset shows on its tile"
        );
    }

    #[test]
    fn storing_over_an_occupied_tile_prefills_its_name_and_updates_it() {
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Preset Color 1 "Warm""#).unwrap();
        app.execute("Fixture 1 At ColorAdd_R 20").unwrap();
        let mut pane = Pane::new(app, WindowKind::Presets);
        pane.command_line("Store");
        let output = pane.frame();
        let tile = Pane::fills(&output, TILE_FILL)
            .first()
            .copied()
            .expect("the Warm tile is painted");
        pane.click(tile.center());
        let dialog = pane.desktop.pool_ui.dialog.as_ref().unwrap();
        assert_eq!(dialog.target(), "Preset Color 1");
        assert!(
            matches!(&dialog.action, PoolAction::Store { name, existing: true, .. } if name == "Warm"),
            "an occupied tile starts from its stored name: {:?}",
            dialog.action
        );
        // Enter in the name field applies and closes the dialog.
        let _ = pane.run(Vec::new());
        let _ = pane.run(vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(
            pane.desktop.pool_ui.dialog.is_none(),
            "Enter applies and closes the dialog"
        );
        assert!(
            pane.desktop.model.input.is_empty(),
            "a successful store clears the command line"
        );
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        let snapshot = pane.desktop.app.snapshot();
        let row = snapshot
            .listings
            .pools
            .iter()
            .find(|row| row.kind == "Preset" && row.number == 1)
            .unwrap();
        assert_eq!(row.name, "Warm", "the name is kept");
        let cell = snapshot.listings.sheet[0]
            .cells
            .iter()
            .find(|cell| cell.key == "ColorAdd_R")
            .unwrap();
        assert!(
            (cell.value.base_level - 0.2).abs() < 1e-6,
            "the updated preset stored the programmer's 20: {}",
            cell.value.base_level
        );
    }

    #[test]
    fn a_failed_store_keeps_the_dialog_open_with_its_error() {
        let app = app_with_wash();
        // No selection: a filter store with no feature chosen is rejected
        // before any command runs.
        let mut pane = Pane::new(app, WindowKind::Filters);
        pane.command_line("Store");
        pane.click_empty_tile_one("Filters");
        let dialog = pane
            .desktop
            .pool_ui
            .dialog
            .as_ref()
            .expect("the Store dialog opens for a filter");
        assert_eq!(dialog.target(), "Filter 1");
        pane.click_text("Please");
        let dialog = pane
            .desktop
            .pool_ui
            .dialog
            .as_ref()
            .expect("a failed store keeps the dialog open");
        assert!(
            dialog
                .error
                .as_deref()
                .is_some_and(|error| error.contains("feature")),
            "{:?}",
            dialog.error
        );
        assert!(
            store_pending(&pane.desktop.model.input),
            "Store stays in the command line until it succeeds"
        );

        // Escape cancels the dialog and clears Store from the command line.
        let _ = pane.run(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(
            pane.desktop.pool_ui.dialog.is_none(),
            "Escape closes the dialog"
        );
        assert!(
            !store_pending(&pane.desktop.model.input),
            "Escape clears Store from the command line"
        );
    }

    #[test]
    fn right_clicking_an_object_tile_asks_before_deleting_it() {
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Preset Color 1 "Warm""#).unwrap();
        let mut pane = Pane::new(app, WindowKind::Presets);
        let output = pane.frame();
        let pos = Pane::fills(&output, TILE_FILL)[0].center();
        let secondary = |pressed: bool| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::default(),
        };
        let _ = pane.run(vec![Event::PointerMoved(pos)]);
        let _ = pane.run(vec![secondary(true)]);
        let _ = pane.run(vec![secondary(false)]);
        let dialog = pane
            .desktop
            .pool_ui
            .dialog
            .as_ref()
            .expect("right-clicking an object tile opens the delete confirmation");
        assert_eq!(dialog.target(), "Preset Color 1");
        assert!(
            matches!(&dialog.action, PoolAction::Delete { label } if label == "Preset Color 1 \"Warm\""),
            "{:?}",
            dialog.action
        );
        assert!(
            pane.desktop
                .app
                .snapshot()
                .listings
                .pools
                .iter()
                .any(|row| row.kind == "Preset" && row.number == 1),
            "nothing is deleted before the confirmation"
        );
        pane.click_text("Delete");
        assert!(pane.desktop.pool_ui.dialog.is_none());
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        let snapshot = pane.desktop.app.snapshot();
        assert!(
            !snapshot
                .listings
                .pools
                .iter()
                .any(|row| row.kind == "Preset" && row.number == 1),
            "the preset is gone from the pool: {:?}",
            snapshot.listings.pools
        );
    }

    #[test]
    fn a_store_in_the_command_line_opens_the_dialog_and_cancel_clears_it() {
        let app = app_with_wash();
        let mut pane = Pane::new(app, WindowKind::Presets);
        let output = pane.frame();
        assert!(
            !Pane::places(&output)
                .iter()
                .any(|(text, _)| text == "Store"),
            "the pool window has no Store toggle"
        );
        // Without Store in the command line an empty tile does nothing.
        pane.click_empty_tile_one("Color");
        assert!(
            pane.desktop.pool_ui.dialog.is_none(),
            "an empty tile does not open a dialog without Store"
        );

        pane.command_line("Store");
        pane.click_empty_tile_one("Color");
        assert!(
            pane.desktop.pool_ui.dialog.is_some(),
            "the tile click opens the Store dialog"
        );
        pane.click_text("Cancel");
        assert!(
            pane.desktop.pool_ui.dialog.is_none(),
            "Cancel closes the dialog"
        );
        assert!(
            !store_pending(&pane.desktop.model.input),
            "Cancel clears Store from the command line"
        );
        assert!(
            pane.desktop.app.snapshot().listings.pools.is_empty(),
            "nothing was stored"
        );
    }

    #[test]
    fn store_typed_in_the_command_prompt_arms_the_tile_click() {
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 40").unwrap();
        let mut pane = Pane::new(app, WindowKind::Presets).with_prompt();
        // The prompt asks for keyboard focus on its first frame.
        pane.desktop.focus_command = true;
        let _ = pane.run(Vec::new());
        let _ = pane.run(Vec::new());
        let _ = pane.run(vec![Event::Text("Store".to_string())]);
        assert_eq!(
            pane.desktop.model.input, "Store",
            "the real command prompt holds the typed Store"
        );

        pane.click_empty_tile_one("Color");
        let dialog = pane
            .desktop
            .pool_ui
            .dialog
            .as_ref()
            .expect("the tile click opens the Store dialog");
        assert_eq!(dialog.target(), "Preset Color 1");
        // The open dialog covers the prompt in the app; hide the prompt here
        // so the dialog's own Please button is the only one painted.
        pane.prompt = false;
        let _ = pane.run(Vec::new());
        let _ = pane.run(vec![Event::Text("Warm".to_string())]);
        pane.click_text("Please");
        assert!(pane.desktop.pool_ui.dialog.is_none());
        assert!(
            pane.desktop.model.input.is_empty(),
            "the store clears the command prompt"
        );
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        let snapshot = pane.desktop.app.snapshot();
        assert!(
            snapshot
                .listings
                .pools
                .iter()
                .any(|row| row.kind == "Preset"
                    && row.detail == "Color"
                    && row.number == 1
                    && row.name == "Warm"),
            "{:?}",
            snapshot.listings.pools
        );
    }

    #[test]
    fn closing_a_pool_window_clears_its_dialog() {
        let app = app_with_wash();
        let mut pane = Pane::new(app, WindowKind::Presets);
        pane.command_line("Store");
        pane.click_empty_tile_one("Color");
        assert!(
            pane.desktop.pool_ui.dialog.is_some(),
            "the tile click opens the Store dialog"
        );
        pane.desktop.pool_ui.close();
        assert!(
            pane.desktop.pool_ui.dialog.is_none(),
            "the dialog ends with its pool window"
        );
        assert!(
            store_pending(&pane.desktop.model.input),
            "the command line keeps Store: the pool window does not own it"
        );
        assert!(is_pool_window(WindowKind::Pools));
        assert!(is_pool_window(WindowKind::Effects));
        assert!(!is_pool_window(WindowKind::SequenceSheet));
    }

    #[test]
    fn clicking_data_pool_tiles_runs_their_recall_commands() {
        // A group tile selects the group's fixtures.
        let mut pane = Pane::new(app_with_data_pools(), WindowKind::Groups);
        pane.click_text("Front");
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        assert_eq!(
            pane.desktop.app.snapshot().desk.selection,
            vec![1],
            "the Group 1 tile selected fixture 1"
        );

        // A world, filter and effect tile switch on, and off on a second click.
        let active = |pane: &Pane, kind: &str| {
            pane.desktop
                .app
                .snapshot()
                .listings
                .pools
                .iter()
                .find(|row| row.kind == kind && row.number == 1)
                .is_some_and(|row| row.active)
        };
        for (window, label, pool_kind) in [
            (WindowKind::Worlds, "Stage", "World"),
            (WindowKind::Filters, "Dim only", "Filter"),
            (WindowKind::Effects, "Pulse", "Effect"),
        ] {
            let mut pane = Pane::new(app_with_data_pools(), window);
            if pool_kind == "Effect" {
                // Starting an effect targets the selection, so select one.
                pane.desktop.app.execute("Fixture 1").unwrap();
            }
            assert!(!active(&pane, pool_kind), "{pool_kind} 1 starts off");
            pane.click_text(label);
            assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
            assert!(
                active(&pane, pool_kind),
                "the tile switched {pool_kind} 1 on"
            );
            pane.desktop.snapshot = pane.desktop.app.snapshot();
            pane.click_text(label);
            assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
            assert!(
                !active(&pane, pool_kind),
                "a second click switched {pool_kind} 1 off"
            );
        }

        // A sequence tile in the Pools window makes it the active sequence.
        let mut pane = Pane::new_sized(
            app_with_data_pools(),
            WindowKind::Pools,
            Vec2::new(520.0, 1900.0),
        );
        assert_eq!(
            pane.desktop.app.snapshot().listings.active_sequence,
            Some(1)
        );
        pane.click_text("Sequence 2");
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        assert_eq!(
            pane.desktop.app.snapshot().listings.active_sequence,
            Some(2),
            "the Sequence 2 tile made it the active sequence"
        );
    }

    #[test]
    fn store_saves_a_group_and_a_filter_with_feature_chips() {
        // A group from the current selection.
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 30").unwrap();
        let mut pane = Pane::new(app, WindowKind::Groups);
        pane.command_line("Store");
        pane.click_empty_tile_one("Groups");
        let dialog = pane
            .desktop
            .pool_ui
            .dialog
            .as_ref()
            .expect("the Store dialog opens");
        assert_eq!(dialog.target(), "Group 1");
        let _ = pane.run(Vec::new());
        let _ = pane.run(vec![Event::Text("Front".to_string())]);
        pane.click_text("Please");
        assert!(
            pane.desktop.pool_ui.dialog.is_none(),
            "Please closes the dialog"
        );
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        pane.desktop.snapshot = pane.desktop.app.snapshot();
        let output = pane.frame();
        assert!(
            Pane::places(&output)
                .iter()
                .any(|(text, _)| text == "Front"),
            "the stored group shows on its tile"
        );

        // A filter with one feature chip chosen.
        let app = app_with_wash();
        let mut pane = Pane::new(app, WindowKind::Filters);
        pane.command_line("Store");
        pane.click_empty_tile_one("Filters");
        let dialog = pane
            .desktop
            .pool_ui
            .dialog
            .as_ref()
            .expect("the Store dialog opens for a filter");
        assert_eq!(dialog.target(), "Filter 1");
        let _ = pane.run(Vec::new());
        let _ = pane.run(vec![Event::Text("Red only".to_string())]);
        pane.click_text("Color");
        pane.click_text("Please");
        assert!(
            pane.desktop.pool_ui.dialog.is_none(),
            "Please closes the dialog"
        );
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        pane.desktop.snapshot = pane.desktop.app.snapshot();
        let row = pane
            .desktop
            .snapshot
            .listings
            .pools
            .iter()
            .find(|row| row.kind == "Filter" && row.number == 1)
            .cloned()
            .expect("Filter 1 is stored");
        assert_eq!(row.name, "Red only");
        assert_eq!(row.detail, "Color", "the chip chose the Color feature");
        let output = pane.frame();
        assert!(
            Pane::places(&output)
                .iter()
                .any(|(text, _)| text == "Red only"),
            "the stored filter shows on its tile"
        );
    }

    #[test]
    fn store_on_an_empty_sequence_tile_stores_cue_one() {
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 40").unwrap();
        let mut pane = Pane::new_sized(app, WindowKind::Pools, Vec2::new(520.0, 1900.0));
        pane.command_line("Store");
        pane.click_empty_tile_one("Sequences");
        let dialog = pane
            .desktop
            .pool_ui
            .dialog
            .as_ref()
            .expect("the Store dialog opens for a sequence");
        assert_eq!(dialog.target(), "Sequence 1");
        assert!(
            matches!(&dialog.action, PoolAction::Store { name, existing: false, .. } if name.is_empty()),
            "a new sequence starts with an empty cue name: {:?}",
            dialog.action
        );
        let _ = pane.run(Vec::new());
        let _ = pane.run(vec![Event::Text("Opening".to_string())]);
        pane.click_text("Please");
        assert!(
            pane.desktop.pool_ui.dialog.is_none(),
            "Please closes the dialog"
        );
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        let snapshot = pane.desktop.app.snapshot();
        let sequence = snapshot
            .listings
            .pools
            .iter()
            .find(|row| row.kind == "Sequence" && row.number == 1)
            .cloned()
            .expect("Sequence 1 is stored");
        assert_eq!(sequence.detail, "1 cue");
        assert_eq!(
            sequence.name, "Sequence 1",
            "a sequence keeps its default pool name"
        );
        let cue = snapshot
            .listings
            .playback
            .iter()
            .find(|row| row.sequence == 1 && row.cue == 1.0)
            .expect("sequence 1 has cue 1");
        assert_eq!(cue.cue_name, "Opening", "cue 1 took the typed name");
    }
}
