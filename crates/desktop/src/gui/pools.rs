//! Pool tiles and the dialogs a pool tile opens.
//!
//! Every pool window except the Pools overview is one bare grid over one pool:
//! the eight feature windows (`Dimmer` … `Shapers`), `Dynamic` (the Encoder
//! Bar tab's feature pool), `Presets` (one multi-type pool where a tile holds
//! every feature stored at that number), Groups, Worlds, Filters and Effects.
//! The grid shows the whole background-grid cells that fit the window; its
//! tiles reflow into the fitted columns on a resize and scroll without visible
//! scroll bars. A window one cell tall is one endless row that scrolls across.
//! The Pools window stacks bands over `Listings.pools` (the multi-type
//! Presets pool first, then Sequences, Groups, Worlds, Filters and Effects): a
//! coloured header block and its own reflowing grid of tiles. A slot with an object is
//! a lighter tile with its name; an empty slot stays dark and blank. Clicking
//! an object tile runs the command that recalls it; right-clicking an occupied
//! tile asks before deleting it. When the command line has `Store` in it, a
//! click on any tile opens the Store dialog instead: it asks for the object's
//! name (cue 1's name for a sequence) and `Please` runs that pool's `Store`
//! command through `Model::run`.

use eframe::egui::{
    self, scroll_area::ScrollBarVisibility, Align2, Color32, CursorIcon, FontId, Key, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, TextEdit, TextStyle, Ui, Vec2,
};
use openlight_app::PoolRow;
use openlight_desktop::pools::{
    band_rows, dialog_row, filter_choices, fitted_cells, grid_tile, is_pool_grid_window,
    object_label, pool_bands, pool_cell, store_note, store_pending, stored_name, tile_label,
    tile_row, tile_tooltip, Pool, PoolGrid, POOL_BAND_GAP, POOL_HEADER_GAP, POOL_HEADER_WIDTH,
};
use openlight_desktop::workspace::{Window, WindowKind};

use super::{
    enter_in_dialog, modal_backdrop, modal_pos, Desktop, ACCENT, DANGER, MUTED, PANE_FILL,
    WINDOW_OUTLINE,
};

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

/// Whether this window kind shows pool tiles.
pub(super) fn is_pool_window(kind: WindowKind) -> bool {
    is_pool_grid_window(kind) || matches!(kind, WindowKind::Pools)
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
    /// Draw a single-pool grid window inside its whole grid footprint: the
    /// tiles fill the window's base-grid cells, aligned to the workspace grid,
    /// and the title, drag strip and close button are a compact overlay on the
    /// top row. The resize grip sits in the bottom-right corner.
    pub(super) fn draw_pool_grid_frame(
        &mut self,
        ui: &mut Ui,
        window: &Window,
        title: &str,
        footprint: Rect,
    ) -> (bool, Option<Pos2>, Option<Pos2>) {
        let mut close = false;
        let mut drag_start = None;
        let mut resize_start = None;

        ui.painter().rect_filled(footprint, 3, PANE_FILL);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(footprint));
        child.set_clip_rect(footprint);
        child.push_id(window.id, |ui| {
            ui.set_clip_rect(footprint);
            self.window_body(window.id, window.kind, ui);
        });

        // The top strip drags the window; the close button is created after
        // the strip and wins the corner hit test. Both sit over the grid with
        // a translucent backing so the base-grid cells stay visible around
        // them.
        let header_rect = Rect::from_min_size(
            footprint.min,
            Vec2::new((footprint.width() - 22.0).max(0.0), 20.0),
        );
        let header = child
            .interact(
                header_rect,
                child.id().with(("window-drag", window.id.0)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Grab);
        if header.drag_started() {
            drag_start = header.interact_pointer_pos();
        }

        let painter = child.painter().with_clip_rect(footprint);
        let title_galley = painter.layout(
            title.to_string(),
            FontId::proportional(13.0),
            Color32::from_rgb(222, 226, 233),
            (header_rect.width() - 10.0).max(0.0),
        );
        let title_rect = Rect::from_min_size(
            Pos2::new(footprint.left() + 3.0, footprint.top() + 2.0),
            title_galley.size() + Vec2::new(8.0, 4.0),
        );
        painter.rect_filled(
            title_rect,
            2,
            Color32::from_rgba_unmultiplied(14, 17, 22, 190),
        );
        painter.galley(
            Pos2::new(title_rect.left() + 4.0, title_rect.top() + 2.0),
            title_galley,
            Color32::from_rgb(222, 226, 233),
        );

        let close_rect = Rect::from_min_size(
            Pos2::new(footprint.right() - 21.0, footprint.top() + 3.0),
            Vec2::splat(17.0),
        );
        let close_response = child
            .interact(
                close_rect,
                child.id().with(("window-close", window.id.0)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Close window");
        painter.rect_filled(
            close_rect,
            2,
            if close_response.hovered() {
                Color32::from_rgb(72, 78, 90)
            } else {
                Color32::from_rgba_unmultiplied(30, 34, 42, 210)
            },
        );
        painter.text(
            close_rect.center(),
            Align2::CENTER_CENTER,
            "×",
            FontId::proportional(14.0),
            DANGER,
        );
        if close_response.clicked() {
            close = true;
        }

        let grip = Rect::from_min_size(footprint.max - Vec2::splat(15.0), Vec2::splat(15.0));
        let grip_response = child.interact(
            grip,
            child.id().with(("window-resize", window.id.0)),
            Sense::drag(),
        );
        painter.rect_filled(grip, 2, Color32::from_rgba_unmultiplied(20, 23, 29, 170));
        painter.line_segment(
            [
                grip.right_bottom() - Vec2::new(2.0, 10.0),
                grip.right_bottom() - Vec2::new(10.0, 2.0),
            ],
            Stroke::new(1.0_f32, MUTED),
        );
        painter.rect_stroke(
            grip,
            2,
            Stroke::new(0.5_f32, Color32::from_rgb(70, 78, 90)),
            egui::StrokeKind::Inside,
        );
        if grip_response.drag_started() {
            resize_start = grip_response.interact_pointer_pos();
        }

        ui.painter().rect_stroke(
            footprint.shrink(1.0),
            egui::CornerRadius::same(3),
            Stroke::new(1.0_f32, WINDOW_OUTLINE),
            egui::StrokeKind::Inside,
        );
        (close, drag_start, resize_start)
    }

    /// Draw a pool window. A single-pool window shows one bare grid of tiles
    /// that reflows to the cells that fit its size; the Pools window shows one
    /// band per pool. With `Store` in the command line a tile click opens the
    /// Store dialog instead of recalling.
    pub(super) fn pool_window(&mut self, ui: &mut Ui, kind: WindowKind) {
        let pools = self.snapshot.listings.pools.clone();
        let bands = pool_bands(kind, self.encoder_tab);
        if bands.is_empty() {
            return;
        }
        let storing = store_pending(&self.model.input);
        let mut action: Option<TileAction> = None;
        let screen = ui.ctx().screen_rect();
        let cell = pool_cell(screen.width(), screen.height());
        if is_pool_grid_window(kind) {
            draw_pool_grid(ui, &bands[0], &pools, cell, storing, &mut action);
        } else {
            draw_pool_bands(ui, &bands, &pools, cell, storing, &mut action);
        }
        self.apply_pool_action(action);
    }

    /// Apply the action a tile click produced this frame.
    fn apply_pool_action(&mut self, action: Option<TileAction>) {
        match action {
            Some(TileAction::Store { pool, number, row }) => {
                self.open_store_dialog(pool, number, row);
            }
            Some(TileAction::Recall(command)) => {
                let _ = self.model.run(&self.app, &command);
            }
            Some(TileAction::Delete { pool, number, row }) => {
                self.input = None;
                let row = row.map(|row| dialog_row(&pool, &row, &self.snapshot.listings.pools));
                self.pool_ui.dialog = Some(PoolDialog::delete(pool, number, row.as_ref()));
            }
            None => {}
        }
    }

    /// Open the Store dialog for one tile of a pool. `row` is the stored
    /// object when the slot is not empty.
    fn open_store_dialog(&mut self, pool: Pool, number: u16, row: Option<PoolRow>) {
        let row = row.map(|row| dialog_row(&pool, &row, &self.snapshot.listings.pools));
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

/// Draw one single-pool window as a bare grid of tiles. The grid shows the
/// whole background-grid cells that fit the window. With two rows or more the
/// tiles reflow into the fitted columns and scroll down over every slot; a
/// window one cell tall is one endless row that scrolls across. Scroll bars
/// stay hidden, the wheel scrolls, and a resize re-fits the cells and returns
/// the grid to its first slot.
fn draw_pool_grid(
    ui: &mut Ui,
    pool: &Pool,
    pools: &[PoolRow],
    cell: (f32, f32),
    storing: bool,
    action: &mut Option<TileAction>,
) {
    let available = ui.available_size();
    let grid = PoolGrid::fit(available.x, available.y, cell);
    let fit_id = ui.id().with("pool-grid-fit");
    let current = (grid.columns, grid.rows);
    let previous: Option<(usize, usize)> = ui.data(|data| data.get_temp(fit_id));
    let refit = previous.is_some_and(|previous| previous != current);
    ui.data_mut(|data| data.insert_temp(fit_id, current));

    let area = Vec2::new(grid.area.0, grid.area.1);
    let content_size = Vec2::new(grid.content.0, grid.content.1);
    // A window one cell tall scrolls across over one endless row; any taller
    // window scrolls down, so the row order never breaks.
    ui.style_mut().always_scroll_the_only_direction = true;
    let mut scroll = ScrollArea::new([grid.single_row, !grid.single_row])
        .id_salt(ui.id().with("pool-grid-scroll"))
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, false])
        .max_width(area.x)
        .max_height(area.y);
    if refit {
        scroll = scroll.scroll_offset(Vec2::ZERO);
    }
    scroll.show_viewport(ui, |ui, viewport| {
        let (content, _) = ui.allocate_exact_size(content_size, Sense::hover());
        let origin = content.min;
        let clip = ui.clip_rect();
        if grid.single_row {
            let (first, last) = grid.visible_columns(viewport.min.x, viewport.max.x, cell.0);
            for column in first..last {
                let Some(number) = grid.number(column, 0) else {
                    break;
                };
                let (x, y, width, height) = grid_tile(column, 0, cell);
                let tile = Rect::from_min_size(origin + Vec2::new(x, y), Vec2::new(width, height));
                if !tile.intersects(clip) {
                    continue;
                }
                let row = tile_row(pool, pools, number);
                draw_pool_tile(ui, pool, number, row.as_ref(), tile, storing, action);
            }
        } else {
            let (first_row, last_row) = grid.visible_rows(viewport.min.y, viewport.max.y, cell.1);
            for row_index in first_row..last_row {
                for column in 0..grid.columns {
                    let Some(number) = grid.number(column, row_index) else {
                        break;
                    };
                    let (x, y, width, height) = grid_tile(column, row_index, cell);
                    let tile =
                        Rect::from_min_size(origin + Vec2::new(x, y), Vec2::new(width, height));
                    if !tile.intersects(clip) {
                        continue;
                    }
                    let row = tile_row(pool, pools, number);
                    draw_pool_tile(ui, pool, number, row.as_ref(), tile, storing, action);
                }
            }
        }
    });
}

/// Draw the Pools window: one band per pool, stacked. A band has a coloured
/// header block and its own grid of background-grid tiles; the columns fit the
/// window width and the band shows its stored objects plus a dark row to store
/// into. Scroll bars stay hidden; the wheel scrolls through the bands.
fn draw_pool_bands(
    ui: &mut Ui,
    bands: &[Pool],
    pools: &[PoolRow],
    cell: (f32, f32),
    storing: bool,
    action: &mut Option<TileAction>,
) {
    ScrollArea::vertical()
        .id_salt("pool-bands")
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width();
            for pool in bands {
                let columns = fitted_cells(
                    (width - POOL_HEADER_WIDTH - POOL_HEADER_GAP).max(0.0),
                    cell.1,
                    cell,
                )
                .0;
                let rows: Vec<&PoolRow> = pools.iter().filter(|row| pool.contains(row)).collect();
                let highest = rows.iter().map(|row| row.number).max().unwrap_or(0);
                let row_count = band_rows(highest, columns);
                let band_width = POOL_HEADER_WIDTH + POOL_HEADER_GAP + columns as f32 * cell.0;
                let (band, _) = ui.allocate_exact_size(
                    Vec2::new(band_width, row_count as f32 * cell.1),
                    Sense::hover(),
                );
                let clip = ui.clip_rect();
                paint_band_header(ui, band, pool, &pool.caption());
                let grid_left = band.left() + POOL_HEADER_WIDTH + POOL_HEADER_GAP;
                for row_index in 0..row_count {
                    for column in 0..columns {
                        let index = row_index * columns + column + 1;
                        let Ok(number) = u16::try_from(index) else {
                            break;
                        };
                        let (x, y, width, height) = grid_tile(column, row_index, cell);
                        let tile = Rect::from_min_size(
                            egui::pos2(grid_left + x, band.top() + y),
                            Vec2::new(width, height),
                        );
                        if !tile.intersects(clip) {
                            continue;
                        }
                        let row = tile_row(pool, pools, number);
                        draw_pool_tile(ui, pool, number, row.as_ref(), tile, storing, action);
                    }
                }
                ui.add_space(POOL_BAND_GAP);
            }
        });
}

/// Draw one pool tile, its hover text and its click action.
fn draw_pool_tile(
    ui: &mut Ui,
    pool: &Pool,
    number: u16,
    row: Option<&PoolRow>,
    tile: Rect,
    storing: bool,
    action: &mut Option<TileAction>,
) {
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
    let response = response.on_hover_text(tile_tooltip(pool, row, number, active, storing));
    if response.clicked() {
        if storing {
            *action = Some(TileAction::Store {
                pool: pool.clone(),
                number,
                row: row.cloned(),
            });
        } else if let Some(row) = row {
            *action = Some(TileAction::Recall(pool.recall_command(row)));
        }
    } else if response.secondary_clicked() && !storing && pool.deletable() {
        if let Some(row) = row {
            *action = Some(TileAction::Delete {
                pool: pool.clone(),
                number,
                row: Some(row.clone()),
            });
        }
    }
}

/// Paint the coloured pool header block at the left of a band: a small caption
/// (`Preset Pool`, `Data Pool`) over the pool name.
fn paint_band_header(ui: &Ui, band: Rect, pool: &Pool, caption: &str) {
    let header = Rect::from_min_size(band.min, Vec2::new(POOL_HEADER_WIDTH, band.height()));
    let painter = ui
        .painter()
        .with_clip_rect(header.intersect(ui.clip_rect()));
    let preset = matches!(pool, Pool::Presets { .. } | Pool::AllPresets);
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
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 3, fill);
    painter.text(
        egui::pos2(rect.left() + 4.0, rect.bottom() - 3.0),
        Align2::LEFT_BOTTOM,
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
    use openlight_desktop::encoder::EncoderTab;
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

    /// A wash with Color 1 "Warm" and Color 2 "Cool" stored and an empty
    /// programmer.
    fn app_with_color_presets() -> App {
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Preset Color 1 "Warm""#).unwrap();
        app.execute(r#"Store Preset Color 2 "Cool""#).unwrap();
        app.execute("Clear").unwrap();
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

        /// The pane at an exact size on the default 1280 × 800 screen, so the
        /// background grid cell stays 106.67 × 100 points.
        fn with_size(mut self, size: Vec2) -> Self {
            self.pane = Rect::from_min_size(Pos2::new(60.0, 60.0), size);
            self
        }

        /// Wheel over the pane until `done` sees the painted places.
        fn wheel_until(
            &mut self,
            delta: Vec2,
            steps: usize,
            mut done: impl FnMut(&[(String, Pos2)]) -> bool,
        ) {
            let pos = self.pane.center();
            let _ = self.run(vec![Event::PointerMoved(pos)]);
            let _ = self.frame();
            for _ in 0..steps {
                let _ = self.run(vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta,
                    modifiers: Modifiers::default(),
                }]);
                let output = self.frame();
                if done(&Self::places(&output)) {
                    // Let the wheel's smoothing finish before the caller resizes.
                    for _ in 0..12 {
                        let _ = self.frame();
                    }
                    return;
                }
            }
            panic!("the wheel did not reach the expected pool cells");
        }

        /// Click tile 1 of a pool grid: the centre of its top-left cell.
        fn click_tile_one(&mut self) {
            let cell = pool_cell(self.screen.width(), self.screen.height());
            self.click(self.pane.min + Vec2::new(cell.0 / 2.0, cell.1 / 2.0));
        }

        /// Scroll the pane down with the mouse wheel until the band whose
        /// header is `title` has its first tile inside the viewport.
        fn scroll_to_band(&mut self, title: &str) {
            let pos = self.pane.center();
            let _ = self.run(vec![Event::PointerMoved(pos)]);
            for _ in 0..60 {
                let _ = self.run(vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -60.0),
                    modifiers: Modifiers::default(),
                }]);
                let output = self.frame();
                let places = Self::places(&output);
                let Some((_, header)) = places.iter().find(|(text, _)| text == title) else {
                    continue;
                };
                let visible = places.iter().any(|(text, at)| {
                    let click = Pos2::new(at.x + 16.0, at.y - 10.0);
                    text == "1"
                        && at.x > header.x + 50.0
                        && (at.y - header.y).abs() < 140.0
                        && self.pane.shrink(12.0).contains(click)
                });
                if visible {
                    return;
                }
            }
            panic!("scrolled the pane to the {title} band");
        }

        /// Click the empty tile 1 of the band whose header is `title`: find
        /// the band header, then the nearest tile number `1` to its right.
        fn click_empty_tile_one(&mut self, title: &str) {
            let output = self.frame();
            let places = Self::places(&output);
            let (_, header) = places
                .iter()
                .find(|(text, _)| text == title)
                .unwrap_or_else(|| panic!("the {title} band header is painted: {places:?}"));
            let (_, number) = places
                .iter()
                .filter(|(text, at)| text == "1" && at.x > header.x + 50.0)
                .min_by(|a, b| {
                    (a.1.y - header.y)
                        .abs()
                        .total_cmp(&(b.1.y - header.y).abs())
                })
                .unwrap_or_else(|| panic!("the {title} 1 tile number is painted: {places:?}"));
            self.click(Pos2::new(number.x + 16.0, number.y - 10.0));
        }
    }

    #[test]
    fn the_presets_window_is_one_grid_of_multi_type_presets() {
        let app = app_with_wash();
        app.execute("Fixture 1 At 40").unwrap();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        let mut pane = Pane::new(app, WindowKind::Presets);
        pane.command_line("Store");
        pane.click_tile_one();
        let dialog = pane
            .desktop
            .pool_ui
            .dialog
            .as_ref()
            .expect("an empty Presets tile opens the Store dialog");
        assert_eq!(dialog.target(), "Preset 1");
        assert!(
            matches!(&dialog.action, PoolAction::Store { name, existing: false, .. } if name.is_empty()),
            "a new preset starts with an empty name: {:?}",
            dialog.action
        );
        let _ = pane.run(Vec::new());
        let _ = pane.run(vec![Event::Text("Look".to_string())]);
        pane.click_text("Please");
        assert!(pane.desktop.pool_ui.dialog.is_none());
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        let snapshot = pane.desktop.app.snapshot();
        let presets: Vec<_> = snapshot
            .listings
            .pools
            .iter()
            .filter(|row| row.kind == "Preset" && row.number == 1)
            .collect();
        assert_eq!(
            presets.len(),
            2,
            "Preset 1 holds its Dimmer and Color values: {presets:?}"
        );
        assert!(presets.iter().all(|row| row.name == "Look"));
        assert!(presets.iter().any(|row| row.detail == "Dimmer"));
        assert!(presets.iter().any(|row| row.detail == "Color"));
        assert!(
            !snapshot
                .listings
                .pools
                .iter()
                .any(|row| row.kind == "Preset" && row.detail == "Position"),
            "pools without programmer values are not stored: {:?}",
            snapshot.listings.pools
        );

        pane.desktop.snapshot = pane.desktop.app.snapshot();
        let output = pane.frame();
        let places = Pane::places(&output);
        let occupied = Pane::fills(&output, TILE_FILL);
        let empty = Pane::fills(&output, TILE_EMPTY);
        let cell = pool_cell(1280.0, 800.0);
        let (_, _, width, height) = grid_tile(0, 0, cell);
        assert_eq!(occupied.len(), 1, "the two pools share one Preset 1 tile");
        let tile = occupied[0];
        assert!(
            (tile.width() - width).abs() < 0.01 && (tile.height() - height).abs() < 0.01,
            "a tile fills one background grid cell: {tile:?}"
        );
        assert_eq!(
            places.iter().filter(|(text, _)| text == "Look").count(),
            1,
            "one multi-type tile shows the shared name: {places:?}"
        );
        assert_eq!(
            empty.len(),
            23,
            "4 × 6 fitted cells, one occupied: {empty:?}"
        );
        assert!(empty.iter().all(|slot| {
            (slot.width() - width).abs() < 0.01 && (slot.height() - height).abs() < 0.01
        }));
        // No splits: no feature headers and no Preset 4 band caption.
        for band in ["Dimmer", "Color", "Preset 4", "Preset Pool"] {
            assert!(
                !places.iter().any(|(text, _)| text == band),
                "the Presets window has no band `{band}`: {places:?}"
            );
        }
        // 4 columns fit: 1-4 on the top row, 5-8 below.
        assert!(places.iter().any(|(text, _)| text == "4"));
        assert!(places.iter().any(|(text, _)| text == "5"));
        assert!(places.iter().any(|(text, _)| text == "24"));
        assert!(!places.iter().any(|(text, _)| text == "25"));
        let neighbour =
            Rect::from_min_size(tile.min + Vec2::new(cell.0, 0.0), Vec2::new(width, height));
        assert!(
            empty
                .iter()
                .any(|slot| (slot.min - neighbour.min).length() < 0.5),
            "the Preset 2 slot sits one background grid cell right"
        );
    }

    #[test]
    fn clicking_a_multi_type_preset_tile_applies_every_pool_at_its_number() {
        let app = app_with_wash();
        app.execute("Fixture 1 At 40").unwrap();
        app.execute("Fixture 1 At ColorAdd_R Full").unwrap();
        app.execute(r#"Store Preset 1 "Look""#).unwrap();
        app.execute("Fixture 1 At 10").unwrap();
        app.execute("Fixture 1 At ColorAdd_R 20").unwrap();
        let mut pane = Pane::new(app, WindowKind::Presets);
        pane.click_text("Look");
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        assert!(
            pane.desktop
                .model
                .message
                .contains("Applied preset 1 \"Look\""),
            "{}",
            pane.desktop.model.message
        );
        let snapshot = pane.desktop.app.snapshot();
        let dimmer = snapshot.listings.sheet[0]
            .cells
            .iter()
            .find(|cell| cell.key == "Dimmer")
            .expect("the wash has a dimmer");
        let red = snapshot.listings.sheet[0]
            .cells
            .iter()
            .find(|cell| cell.key == "ColorAdd_R")
            .expect("the wash has a red channel");
        assert!(
            (dimmer.value.base_level - 0.4).abs() < 1e-6,
            "Preset 1 applied its Dimmer value: {}",
            dimmer.value.base_level
        );
        assert!(
            (red.value.base_level - 1.0).abs() < 1e-6,
            "Preset 1 applied its Color value: {}",
            red.value.base_level
        );
    }

    #[test]
    fn right_clicking_a_multi_type_preset_tile_deletes_every_pool_at_its_number() {
        let app = app_with_wash();
        app.execute("Fixture 1 At 40").unwrap();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Preset 1 "Look""#).unwrap();
        app.execute("Clear").unwrap();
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
            .expect("right-clicking the preset tile opens the delete confirmation");
        assert_eq!(dialog.target(), "Preset 1");
        assert!(
            matches!(&dialog.action, PoolAction::Delete { label } if label == "Preset 1 \"Look\""),
            "{:?}",
            dialog.action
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
            "Delete Preset 1 removed the Dimmer and Color entries: {:?}",
            snapshot.listings.pools
        );
    }

    #[test]
    fn dialogs_over_a_mixed_name_preset_do_not_use_its_combined_tile_label() {
        let app = app_with_wash();
        app.execute("Fixture 1 At 40").unwrap();
        app.execute(r#"Store Preset Dimmer 1 "Warm""#).unwrap();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Preset Color 1 "Sunset""#).unwrap();
        app.execute("Clear").unwrap();
        let mut pane = Pane::new(app, WindowKind::Presets);
        let output = pane.frame();
        let places = Pane::places(&output);
        assert!(
            places.iter().any(|(text, _)| text == "Warm / Sunset"),
            "the tile joins the stored names: {places:?}"
        );

        pane.command_line("Store");
        pane.click_tile_one();
        let dialog = pane
            .desktop
            .pool_ui
            .dialog
            .as_ref()
            .expect("Store opens the update dialog for a stored preset");
        assert_eq!(dialog.target(), "Preset 1");
        assert!(
            matches!(&dialog.action, PoolAction::Store { name, existing: true, .. } if name.is_empty()),
            "mixed names do not prefill the combined label: {:?}",
            dialog.action
        );
        pane.click_text("Cancel");
        assert!(pane.desktop.pool_ui.dialog.is_none());

        let pos = Pane::fills(&pane.frame(), TILE_FILL)[0].center();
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
            .expect("right-click opens the delete confirmation");
        assert!(
            matches!(&dialog.action, PoolAction::Delete { label } if label == "Preset 1"),
            "mixed names drop the combined label from the delete question: {:?}",
            dialog.action
        );
        pane.click_text("Cancel");

        // Please with an empty name keeps each feature's own stored name.
        pane.command_line("Store");
        pane.click_tile_one();
        pane.click_text("Please");
        assert!(!pane.desktop.model.error, "{}", pane.desktop.model.message);
        let snapshot = pane.desktop.app.snapshot();
        let name = |feature: &str| {
            snapshot
                .listings
                .pools
                .iter()
                .find(|row| row.kind == "Preset" && row.number == 1 && row.detail == feature)
                .unwrap_or_else(|| {
                    panic!("{feature} preset 1 exists: {:?}", snapshot.listings.pools)
                })
                .name
                .clone()
        };
        assert_eq!(name("Dimmer"), "Warm");
        assert_eq!(name("Color"), "Sunset");
    }

    #[test]
    fn the_pools_window_shows_the_multi_type_presets_band_first() {
        let app = app_with_wash();
        app.execute("Fixture 1 At 40").unwrap();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Preset 1 "Look""#).unwrap();
        app.execute("Clear").unwrap();
        let mut pane = Pane::new(app, WindowKind::Pools);
        let output = pane.frame();
        let places = Pane::places(&output);
        assert!(
            places.iter().any(|(text, _)| text == "Preset Pool"),
            "the band caption: {places:?}"
        );
        assert!(
            places.iter().any(|(text, _)| text == "Presets"),
            "the band header: {places:?}"
        );
        assert_eq!(
            places.iter().filter(|(text, _)| text == "Look").count(),
            1,
            "one multi-type tile per preset number"
        );
        for typed in ["Preset 1", "Preset 2", "Preset 4", "Preset 8"] {
            assert!(
                !places.iter().any(|(text, _)| text == typed),
                "the Pools window has no typed preset band `{typed}`"
            );
        }
    }

    #[test]
    fn a_type_window_shows_only_its_pool_on_the_background_grid() {
        let mut pane = Pane::new(app_with_color_presets(), WindowKind::Color);
        let output = pane.frame();
        let places = Pane::places(&output);
        let occupied = Pane::fills(&output, TILE_FILL);
        let empty = Pane::fills(&output, TILE_EMPTY);
        let cell = pool_cell(1280.0, 800.0);
        let (_, _, width, height) = grid_tile(0, 0, cell);
        assert!((cell.0 - 1280.0 / 12.0).abs() < 0.01);
        assert!((cell.1 - 800.0 / 8.0).abs() < 0.01);
        // A 520 × 620 pane fits 4 columns and 6 rows: 24 whole cells.
        assert_eq!(occupied.len(), 2, "two Color presets, two tiles");
        assert_eq!(empty.len(), 22, "4 × 6 fitted cells, two occupied");
        for tile in occupied.iter().chain(&empty) {
            assert!(
                (tile.width() - width).abs() < 0.01 && (tile.height() - height).abs() < 0.01,
                "a tile fills one background grid cell: {tile:?}"
            );
        }
        let warm = places
            .iter()
            .find(|(text, _)| text == "Warm")
            .expect("the Warm tile shows its name");
        let cool = places
            .iter()
            .find(|(text, _)| text == "Cool")
            .expect("the Cool tile shows its name");
        assert!(occupied.iter().any(|tile| tile.contains(warm.1)));
        assert!(occupied.iter().any(|tile| tile.contains(cool.1)));
        assert!(
            (occupied[1].min.x - occupied[0].min.x - cell.0).abs() < 0.01,
            "tile 2 sits one background grid cell right of tile 1"
        );
        assert!((occupied[1].min.y - occupied[0].min.y).abs() < 0.01);
        let place = |label: &str| {
            places
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("slot {label} is painted: {places:?}"))
                .1
        };
        let one = place("1");
        let four = place("4");
        let five = place("5");
        let thirteen = place("13");
        assert!(
            (four.x - one.x - 3.0 * cell.0).abs() < 0.01 && (four.y - one.y).abs() < 0.01,
            "with 4 columns slot 4 ends the top row"
        );
        assert!(
            (five.x - one.x).abs() < 0.01 && (five.y - one.y - cell.1).abs() < 0.01,
            "slot 5 starts the second row below slot 1"
        );
        assert!(
            (thirteen.y - one.y - 3.0 * cell.1).abs() < 0.01,
            "slot 13 is on the fourth row"
        );
        let below =
            Rect::from_min_size(occupied[0].min + Vec2::new(0.0, cell.1), occupied[0].size());
        assert!(
            empty
                .iter()
                .any(|tile| (tile.min - below.min).length() < 0.5),
            "slot 5 sits one cell below slot 1"
        );
        assert!(places.iter().any(|(text, _)| text == "24"));
        assert!(
            !places.iter().any(|(text, _)| text == "25"),
            "a window 6 cells tall shows no seventh row at rest: {places:?}"
        );
        // Only the Color pool is shown: no other pool name or band caption.
        for other in [
            "Dimmer", "Position", "Gobo", "Beam", "Focus", "Control", "Shapers", "Preset 1",
            "Preset 4",
        ] {
            assert!(
                !places.iter().any(|(text, _)| text == other),
                "a Color window shows no `{other}`: {places:?}"
            );
        }
        // The old programmer message line is gone.
        assert!(
            !places.iter().any(|(text, _)| text.starts_with("Ready.")),
            "no programmer text line at the top: {places:?}"
        );
    }

    #[test]
    fn resizing_a_pool_window_reflows_its_rows_to_the_fitted_cells() {
        let cell = pool_cell(1280.0, 800.0);
        let (_, _, width, height) = grid_tile(0, 0, cell);

        let mut small = Pane::new(app_with_color_presets(), WindowKind::Color)
            .with_size(Vec2::new(440.0, 400.0));
        let small_out = small.frame();
        let small_occupied = Pane::fills(&small_out, TILE_FILL);
        let small_empty = Pane::fills(&small_out, TILE_EMPTY);
        let small_places = Pane::places(&small_out);
        assert_eq!(small_occupied.len(), 2);
        assert_eq!(small_empty.len(), 14, "4 × 4 fitted cells, two occupied");
        let small_one = small_places
            .iter()
            .find(|(text, _)| text == "1")
            .expect("slot 1")
            .1;
        let small_four = small_places
            .iter()
            .find(|(text, _)| text == "4")
            .expect("slot 4")
            .1;
        assert!(
            (small_four.y - small_one.y).abs() < 0.01
                && (small_four.x - small_one.x - 3.0 * cell.0).abs() < 0.01,
            "in 4 columns slot 4 ends the top row"
        );

        let mut narrow = Pane::new(app_with_color_presets(), WindowKind::Color)
            .with_size(Vec2::new(320.0, 500.0));
        let narrow_out = narrow.frame();
        let narrow_occupied = Pane::fills(&narrow_out, TILE_FILL);
        let narrow_empty = Pane::fills(&narrow_out, TILE_EMPTY);
        let narrow_places = Pane::places(&narrow_out);
        assert_eq!(narrow_occupied.len(), 2);
        assert_eq!(narrow_empty.len(), 13, "3 × 5 fitted cells, two occupied");
        let narrow_one = narrow_places
            .iter()
            .find(|(text, _)| text == "1")
            .expect("slot 1")
            .1;
        let narrow_four = narrow_places
            .iter()
            .find(|(text, _)| text == "4")
            .expect("slot 4")
            .1;
        assert!(
            (narrow_four.y - narrow_one.y - cell.1).abs() < 0.01,
            "in 3 columns slot 4 reflows to the second row"
        );
        assert!(
            (narrow_four.x - narrow_one.x).abs() < 0.01,
            "slot 4 starts the second row at the left edge"
        );
        for (small_tile, narrow_tile) in small_occupied.iter().zip(&narrow_occupied) {
            assert!(
                (small_tile.min - narrow_tile.min).length() < 0.01,
                "the first tiles keep their cells"
            );
            assert!((small_tile.size() - narrow_tile.size()).length() < 0.01);
            assert!(
                (narrow_tile.width() - width).abs() < 0.01
                    && (narrow_tile.height() - height).abs() < 0.01
            );
        }
        assert!(narrow_empty.iter().all(|tile| {
            (tile.width() - width).abs() < 0.01 && (tile.height() - height).abs() < 0.01
        }));
        let grid_right = narrow.pane.left() + 3.0 * cell.0 + 1.0;
        for tile in narrow_occupied.iter().chain(&narrow_empty) {
            assert!(
                tile.right() <= grid_right,
                "no tile past the fitted columns: {tile:?}"
            );
        }

        // A taller window with the same columns keeps each number in its cell
        // and shows more rows of the endless grid.
        let mut tall = Pane::new(app_with_color_presets(), WindowKind::Color)
            .with_size(Vec2::new(440.0, 600.0));
        let tall_out = tall.frame();
        let tall_empty = Pane::fills(&tall_out, TILE_EMPTY);
        let tall_places = Pane::places(&tall_out);
        assert_eq!(tall_empty.len(), 22, "4 × 6 fitted cells, two occupied");
        assert!(tall_places.iter().any(|(text, _)| text == "17"));
        assert!(!small_places.iter().any(|(text, _)| text == "17"));
        for (text, at) in &small_places {
            if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let (_, tall_at) = tall_places
                .iter()
                .find(|(other, _)| other == text)
                .unwrap_or_else(|| panic!("slot {text} is still painted"));
            assert!(
                (*tall_at - *at).length() < 0.01,
                "slot {text} keeps its cell on a taller window"
            );
        }
    }

    #[test]
    fn a_pool_grid_scrolls_down_through_endless_rows() {
        let mut pane = Pane::new(app_with_color_presets(), WindowKind::Color);
        let output = pane.frame();
        let places = Pane::places(&output);
        assert!(places.iter().any(|(text, _)| text == "1"));
        assert!(
            places.iter().any(|(text, _)| text == "24"),
            "4 × 6 cells at rest: {places:?}"
        );
        assert!(!places.iter().any(|(text, _)| text == "25"));

        pane.wheel_until(Vec2::new(0.0, -80.0), 120, |places| {
            places.iter().any(|(text, _)| text == "100")
        });
        let output = pane.frame();
        let places = Pane::places(&output);
        assert!(
            places.iter().any(|(text, _)| text == "100"),
            "slot 100 is reachable on the endless grid: {places:?}"
        );
        assert!(
            !places.iter().any(|(text, _)| text == "1"),
            "the first row scrolled away"
        );
    }

    #[test]
    fn a_one_cell_tall_pool_window_scrolls_across_one_endless_row() {
        let cell = pool_cell(1280.0, 800.0);
        let mut pane = Pane::new(app_with_color_presets(), WindowKind::Color)
            .with_size(Vec2::new(320.0, 100.0));
        let output = pane.frame();
        let places = Pane::places(&output);
        assert!(places.iter().any(|(text, _)| text == "1"));
        assert!(places.iter().any(|(text, _)| text == "2"));
        assert!(places.iter().any(|(text, _)| text == "3"));
        assert!(
            !places.iter().any(|(text, _)| text == "4"),
            "3 cells wide shows 1-3 at rest: {places:?}"
        );
        assert!(
            !places.iter().any(|(text, _)| text == "7"),
            "one cell tall has no second row"
        );

        // The wheel scrolls across the single row, keeping 1, 2, 3 … in order.
        pane.wheel_until(Vec2::new(0.0, -60.0), 60, |places| {
            places.iter().any(|(text, _)| text == "5")
        });
        let output = pane.frame();
        let places = Pane::places(&output);
        let four = places
            .iter()
            .find(|(text, _)| text == "4")
            .expect("slot 4 scrolled in")
            .1;
        let five = places
            .iter()
            .find(|(text, _)| text == "5")
            .expect("slot 5 scrolled in")
            .1;
        assert!(
            four.x < five.x && (four.y - five.y).abs() < 0.01,
            "the single row keeps its order across"
        );
        assert!(!places.iter().any(|(text, _)| text == "7"));

        // Making the window taller turns it back into rows, re-fits the cells
        // and returns the grid to its first slot.
        pane.pane = Rect::from_min_size(Pos2::new(60.0, 60.0), Vec2::new(320.0, 300.0));
        let output = pane.frame();
        let places = Pane::places(&output);
        let first = places
            .iter()
            .find(|(text, _)| text == "1")
            .expect("the grid returns to slot 1")
            .1;
        let four = places
            .iter()
            .find(|(text, _)| text == "4")
            .expect("slot 4 on the second row")
            .1;
        assert!((first.x - (pane.pane.left() + 4.0)).abs() < 25.0);
        assert!(
            (four.y - first.y - cell.1).abs() < 0.01,
            "slot 4 drops to row two: {places:?}"
        );
        assert!(places.iter().any(|(text, _)| text == "9"));
        assert!(
            !places.iter().any(|(text, _)| text == "10"),
            "a 3 × 3 cell window shows slots 1-9: {places:?}"
        );
    }

    /// Paint one window through the real workspace chrome at a grid footprint.
    fn paint_workspace_window(app: App, kind: WindowKind, size: (u16, u16)) -> egui::FullOutput {
        let mut desktop = Desktop::for_test(app);
        let id = desktop
            .model
            .add_window_at(kind, Some((0, 0)))
            .expect("the window fits the screen");
        assert!(desktop.model.workspace.resize(id, size.0, size.1));
        desktop.snapshot = desktop.app.snapshot();
        let ctx = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
            ..Default::default()
        };
        let _ = ctx.run(input(), |ctx| desktop.workspace_panel(ctx));
        ctx.run(input(), |ctx| desktop.workspace_panel(ctx))
    }

    #[test]
    fn a_pool_window_fills_its_background_grid_footprint() {
        let cell = pool_cell(1280.0, 800.0);
        let (_, _, width, height) = grid_tile(0, 0, cell);
        for (cols, rows) in [(4u16, 3u16), (3, 5), (2, 2)] {
            let output =
                paint_workspace_window(app_with_color_presets(), WindowKind::Color, (cols, rows));
            let places = Pane::places(&output);
            let occupied = Pane::fills(&output, TILE_FILL);
            let empty = Pane::fills(&output, TILE_EMPTY);
            let total = usize::from(cols) * usize::from(rows);
            assert_eq!(occupied.len(), 2, "{cols} x {rows}");
            assert_eq!(
                empty.len(),
                total - 2,
                "{cols} x {rows}: every footprint cell is a tile"
            );
            for tile in occupied.iter().chain(&empty) {
                assert!(
                    (tile.width() - width).abs() < 0.01 && (tile.height() - height).abs() < 0.01,
                    "{cols} x {rows}: a tile fills one background grid cell: {tile:?}"
                );
            }
            let first = occupied
                .iter()
                .min_by(|a, b| {
                    a.top()
                        .total_cmp(&b.top())
                        .then(a.left().total_cmp(&b.left()))
                })
                .unwrap();
            assert!(
                (first.left() - 1.0).abs() < 0.01 && (first.top() - 1.0).abs() < 0.01,
                "{cols} x {rows}: tile 1 sits in the window's top-left base cell: {first:?}"
            );
            let place = |label: &str| {
                places
                    .iter()
                    .find(|(text, _)| text == label)
                    .unwrap_or_else(|| {
                        panic!("{cols} x {rows}: slot {label} is painted: {places:?}")
                    })
                    .1
            };
            let one = place("1");
            let two = place("2");
            assert!(
                (two.x - one.x - cell.0).abs() < 0.01 && (two.y - one.y).abs() < 0.01,
                "{cols} x {rows}: slot 2 sits beside slot 1"
            );
            let next_row = place(&(usize::from(cols) + 1).to_string());
            assert!(
                (next_row.x - one.x).abs() < 0.01 && (next_row.y - one.y - cell.1).abs() < 0.01,
                "{cols} x {rows}: slot {} starts the second row",
                cols + 1
            );
            assert!(places.iter().any(|(text, _)| text == &total.to_string()));
            assert!(!places
                .iter()
                .any(|(text, _)| text == &(total + 1).to_string()));
            assert!(
                places.iter().any(|(text, _)| text == "Color"),
                "the title is painted over the grid"
            );
        }
    }

    #[test]
    fn a_one_cell_tall_pool_window_in_the_workspace_is_one_row() {
        let cell = pool_cell(1280.0, 800.0);
        let output = paint_workspace_window(app_with_color_presets(), WindowKind::Color, (2, 1));
        let places = Pane::places(&output);
        let one = places
            .iter()
            .find(|(text, _)| text == "1")
            .expect("slot 1")
            .1;
        let two = places
            .iter()
            .find(|(text, _)| text == "2")
            .expect("slot 2")
            .1;
        assert!(
            (two.x - one.x - cell.0).abs() < 0.01 && (two.y - one.y).abs() < 0.01,
            "the one row keeps its order across"
        );
        assert!(
            !places.iter().any(|(text, _)| text == "3"),
            "a two-by-one window shows no second row: {places:?}"
        );
        assert_eq!(Pane::fills(&output, TILE_FILL).len(), 2);
        assert_eq!(
            Pane::fills(&output, TILE_EMPTY).len(),
            0,
            "two fitted cells, both occupied"
        );
    }

    #[test]
    fn dynamic_window_follows_the_encoder_bar_tab() {
        let app = app_with_wash();
        app.execute("Fixture 1 At 50").unwrap();
        app.execute(r#"Store Preset Dimmer 1 "Half""#).unwrap();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Preset Color 1 "Warm""#).unwrap();
        app.execute("Clear").unwrap();
        let mut pane = Pane::new(app, WindowKind::Dynamic);
        assert_eq!(pane.desktop.encoder_tab, EncoderTab::Dimmer);
        assert_eq!(
            pane.desktop.window_title(WindowKind::Dynamic).as_ref(),
            "Dynamic · Dimmer"
        );
        let output = pane.frame();
        let places = Pane::places(&output);
        assert!(
            places.iter().any(|(text, _)| text == "Half"),
            "the default Dimmer tab shows the Dimmer pool: {places:?}"
        );
        assert!(!places.iter().any(|(text, _)| text == "Warm"));

        pane.desktop.encoder_tab = EncoderTab::Color;
        assert_eq!(
            pane.desktop.window_title(WindowKind::Dynamic).as_ref(),
            "Dynamic · Color"
        );
        let output = pane.frame();
        let places = Pane::places(&output);
        assert!(
            places.iter().any(|(text, _)| text == "Warm"),
            "the Color tab shows the Color pool: {places:?}"
        );
        assert!(!places.iter().any(|(text, _)| text == "Half"));
    }

    #[test]
    fn clicking_an_object_tile_applies_the_preset_to_the_programmer() {
        let app = app_with_wash();
        app.execute("Fixture 1 At ColorAdd_R 75").unwrap();
        app.execute(r#"Store Preset Color 1 "Warm""#).unwrap();
        app.execute("Fixture 1 At ColorAdd_R 80").unwrap();
        let mut pane = Pane::new(app, WindowKind::Color);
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
        let mut pane = Pane::new(app, WindowKind::Color);
        pane.command_line("Store");

        pane.click_tile_one();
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
        let mut pane = Pane::new(app, WindowKind::Color);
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
        pane.click_tile_one();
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
        let mut pane = Pane::new(app, WindowKind::Color);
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
        let mut pane = Pane::new(app, WindowKind::Color);
        let output = pane.frame();
        let places = Pane::places(&output);
        assert!(
            !places
                .iter()
                .any(|(text, _)| text == "Store" || text.contains("Store in the command line")),
            "the pool window has no Store toggle or status line: {places:?}"
        );
        assert!(
            !places.iter().any(|(text, _)| text.starts_with("Ready.")),
            "the pool window has no programmer message line: {places:?}"
        );
        // Without Store in the command line an empty tile does nothing.
        pane.click_tile_one();
        assert!(
            pane.desktop.pool_ui.dialog.is_none(),
            "an empty tile does not open a dialog without Store"
        );

        pane.command_line("Store");
        let output = pane.frame();
        assert!(
            !Pane::places(&output)
                .iter()
                .any(|(text, _)| text.contains("Store in the command line")),
            "no status line while storing either"
        );
        pane.click_tile_one();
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
        let mut pane = Pane::new(app, WindowKind::Color).with_prompt();
        // The prompt asks for keyboard focus on its first frame.
        pane.desktop.focus_command = true;
        let _ = pane.run(Vec::new());
        let _ = pane.run(Vec::new());
        let _ = pane.run(vec![Event::Text("Store".to_string())]);
        assert_eq!(
            pane.desktop.model.input, "Store",
            "the real command prompt holds the typed Store"
        );

        pane.click_tile_one();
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
        let mut pane = Pane::new(app, WindowKind::Color);
        pane.command_line("Store");
        pane.click_tile_one();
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
        assert!(is_pool_window(WindowKind::Color));
        assert!(is_pool_window(WindowKind::Dynamic));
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
        let mut pane = Pane::new(app_with_data_pools(), WindowKind::Pools);
        pane.scroll_to_band("Sequences");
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
        pane.click_tile_one();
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
        pane.click_tile_one();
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
        let mut pane = Pane::new(app, WindowKind::Pools);
        pane.scroll_to_band("Sequences");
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
