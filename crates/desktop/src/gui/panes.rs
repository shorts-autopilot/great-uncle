//! The pane inside each window kind.
//!
//! Every pane reads [`Snapshot`] and never touches the engine: a control turns
//! a click into the same command text a typist would send and hands it to
//! [`Model`]. That is what keeps the window from becoming a second engine.
//!
//! [`Snapshot`]: openlight_app::Snapshot
//! [`Model`]: openlight_desktop::Model

use eframe::egui;
use eframe::egui::{
    pos2, Align, Align2, Color32, FontId, Key, Label, Layout, Painter, Rect, RichText, ScrollArea,
    Sense, Stroke, TextEdit, TextStyle, Ui, Vec2,
};
use openlight_app::{format_cue_number, PlaybackRow, TimecodeRowKind};
use openlight_desktop::input::{cue_field_text, CueField};
use openlight_desktop::model::{delete_command, pool_command, step_percent};
use openlight_desktop::workspace::WindowId;
use openlight_desktop::workspace::WindowKind::{
    self, CommandLine, CommandLineHistory, DmxSheet, Effects, EncoderBar, Filters, FixtureSheet,
    Groups, Masters, Patch, Playbacks, Pools, Presets, RunningPlaybacks, SequenceSheet, Status,
    ThreeD, Timecode, Worlds,
};

use super::{Desktop, ACCENT, DANGER, MUTED, OK, PANE_FILL, WINDOW_HEADER};

/// Fixture-sheet geometry, in points. Name, FID and Patch stay frozen at the
/// left and the header row stays frozen at the top, so a wide or long rig keeps
/// its titles in view. The Name column narrows toward `SHEET_NAME_MIN_WIDTH` in
/// a narrow tile so at least one parameter column still shows. A parameter
/// column sizes itself to its header, and is never narrower than
/// `SHEET_PARAM_WIDTH`.
const SHEET_NAME_WIDTH: f32 = 180.0;
const SHEET_NAME_MIN_WIDTH: f32 = 72.0;
const SHEET_FID_WIDTH: f32 = 44.0;
const SHEET_PATCH_WIDTH: f32 = 60.0;
const SHEET_PARAM_WIDTH: f32 = 76.0;
const SHEET_COLUMN_GAP: f32 = 10.0;
const SHEET_CELL_PADDING: f32 = 10.0;
const SHEET_HEADER_HEIGHT: f32 = 20.0;
const SHEET_ROW_HEIGHT: f32 = 17.0;
const SHEET_RULE: Color32 = Color32::from_rgb(52, 59, 70);
const SHEET_NAME: Color32 = Color32::from_gray(222);
const SHEET_VALUE: Color32 = Color32::from_gray(226);
const SHEET_HEADER: Color32 = Color32::from_gray(198);
const SHEET_IDENTIFIER: Color32 = Color32::from_gray(190);

/// Sequence-sheet geometry, in points. The No column stays frozen at the left
/// and the header row stays frozen at the top, like the Fixture Sheet. Name
/// has a floor and a ceiling; the other four columns fit their headers.
const SEQ_NO_WIDTH: f32 = 64.0;
const SEQ_NAME_MIN_WIDTH: f32 = 140.0;
const SEQ_NAME_MAX_WIDTH: f32 = 240.0;
const SEQ_TRIG_WIDTH: f32 = 112.0;
const SEQ_FADE_WIDTH: f32 = 76.0;
const SEQ_DELAY_WIDTH: f32 = 76.0;
const SEQ_MIB_WIDTH: f32 = 56.0;
/// The row the active cue is on: clearly blue against the dark sheet.
const SEQ_ACTIVE_ROW: Color32 = Color32::from_rgb(30, 64, 112);
const SEQ_ACTIVE_TEXT: Color32 = Color32::from_gray(240);

/// Where the Fixture Sheet's frozen columns end and each parameter column
/// starts, relative to the table's left edge. Kept apart from painting so the
/// frozen geometry can be tested without a window.
#[derive(Debug, Clone, PartialEq)]
struct SheetLayout {
    name_x: f32,
    fid_x: f32,
    patch_x: f32,
    param_x: Vec<f32>,
    frozen_width: f32,
    total_width: f32,
}

/// The Name column width that leaves room for one parameter column when the
/// sheet is narrower than its comfortable width.
fn sheet_name_width(available: f32) -> f32 {
    let rest = SHEET_FID_WIDTH + SHEET_PATCH_WIDTH + 3.0 * SHEET_COLUMN_GAP + SHEET_PARAM_WIDTH;
    (available - rest).clamp(SHEET_NAME_MIN_WIDTH, SHEET_NAME_WIDTH)
}

impl SheetLayout {
    fn new(widths: &[f32], name_width: f32) -> Self {
        let name_x = 0.0;
        let fid_x = name_x + name_width + SHEET_COLUMN_GAP;
        let patch_x = fid_x + SHEET_FID_WIDTH + SHEET_COLUMN_GAP;
        let frozen_width = patch_x + SHEET_PATCH_WIDTH + SHEET_COLUMN_GAP;
        let mut param_x = Vec::with_capacity(widths.len());
        let mut x = frozen_width;
        for width in widths {
            param_x.push(x);
            x += width + SHEET_COLUMN_GAP;
        }
        Self {
            name_x,
            fid_x,
            patch_x,
            param_x,
            frozen_width,
            total_width: (x - SHEET_COLUMN_GAP).max(frozen_width),
        }
    }
}

/// Where each Sequence Sheet column starts, relative to the table's left
/// edge. Kept apart from painting so the geometry can be tested without a
/// window.
#[derive(Debug, Clone, PartialEq)]
struct SequenceLayout {
    name_x: f32,
    name_width: f32,
    trig_x: f32,
    fade_x: f32,
    delay_x: f32,
    mib_x: f32,
    frozen_width: f32,
    total_width: f32,
}

fn sequence_layout(available: f32) -> SequenceLayout {
    let fixed = SEQ_NO_WIDTH
        + SEQ_TRIG_WIDTH
        + SEQ_FADE_WIDTH
        + SEQ_DELAY_WIDTH
        + SEQ_MIB_WIDTH
        + 5.0 * SHEET_COLUMN_GAP;
    let name_width = (available - fixed).clamp(SEQ_NAME_MIN_WIDTH, SEQ_NAME_MAX_WIDTH);
    let name_x = SEQ_NO_WIDTH + SHEET_COLUMN_GAP;
    let trig_x = name_x + name_width + SHEET_COLUMN_GAP;
    let fade_x = trig_x + SEQ_TRIG_WIDTH + SHEET_COLUMN_GAP;
    let delay_x = fade_x + SEQ_FADE_WIDTH + SHEET_COLUMN_GAP;
    let mib_x = delay_x + SEQ_DELAY_WIDTH + SHEET_COLUMN_GAP;
    SequenceLayout {
        name_x,
        name_width,
        trig_x,
        fade_x,
        delay_x,
        mib_x,
        frozen_width: SEQ_NO_WIDTH + SHEET_COLUMN_GAP,
        total_width: mib_x + SEQ_MIB_WIDTH,
    }
}

/// The rows whose cells can be touched by `view`, given the first row's top.
fn visible_rows(view: Rect, body_top: f32, rows: usize) -> std::ops::Range<usize> {
    let first = ((view.top() - body_top) / SHEET_ROW_HEIGHT)
        .floor()
        .max(0.0) as usize;
    let last = (((view.bottom() - body_top) / SHEET_ROW_HEIGHT)
        .ceil()
        .max(0.0) as usize)
        .min(rows);
    first..last
}

impl Desktop {
    /// Draw the pane for one window kind from the current snapshot.
    pub(super) fn window_body(&mut self, id: WindowId, kind: WindowKind, ui: &mut Ui) {
        match kind {
            ThreeD => self.view3d_pane(id, ui),
            EncoderBar => self.encoder_bar_pane(id, ui),
            FixtureSheet => self.sheet(ui),
            SequenceSheet => self.sequence_sheet(ui),
            Playbacks => self.playbacks(ui),
            Pools => self.pools(ui, None),
            Presets => self.pools(ui, Some("Preset")),
            Groups => self.pools(ui, Some("Group")),
            Worlds => self.pools(ui, Some("World")),
            Filters => self.pools(ui, Some("Filter")),
            Effects => self.pools(ui, Some("Effect")),
            Timecode => self.timecode(ui),
            CommandLine => self.command_line(ui),
            CommandLineHistory => self.command_history(ui),
            DmxSheet => self.dmx_sheet(ui),
            Masters => self.masters(ui),
            RunningPlaybacks => self.running_playbacks(ui),
            Patch => self.patch(ui),
            Status => self.status(ui),
        }
    }

    /// The Fixture Sheet is only a table: every patched fixture as a row and
    /// every attribute the show uses as a column, so the whole rig's current
    /// output reads at a glance. Values are read-only and in the attribute's own
    /// terms — degrees for a position, percent for an intensity, a set name for
    /// a wheel. The header row and the Name/FID/Patch columns stay put while the
    /// parameter cells scroll under them.
    fn sheet(&self, ui: &mut Ui) {
        let table = &self.snapshot.listings.sheet_table;
        if table.rows.is_empty() {
            ui.label("No fixtures patched.");
            return;
        }

        // A parameter column fits its header and a value such as `-270°` or a
        // set name. Sizing to the live value would scan every cell each frame
        // and make columns jitter while the rig runs.
        let widths: Vec<f32> = table
            .columns
            .iter()
            .map(|column| {
                (sheet_text_width(ui, &column.label) + SHEET_CELL_PADDING).max(SHEET_PARAM_WIDTH)
            })
            .collect();

        // Column starts relative to the table's left edge. The frozen block
        // ends where the parameter columns begin, gap included, so no value can
        // peek out beside a frozen cell.
        let name_width = sheet_name_width(ui.available_width());
        let SheetLayout {
            name_x,
            fid_x,
            patch_x,
            param_x,
            frozen_width,
            total_width,
        } = SheetLayout::new(&widths, name_width);
        let body_height = SHEET_ROW_HEIGHT * table.rows.len() as f32;
        let total_height = SHEET_HEADER_HEIGHT + body_height;

        ScrollArea::both()
            .id_salt("fixture-sheet")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (content, _) =
                    ui.allocate_exact_size(Vec2::new(total_width, total_height), Sense::hover());
                let origin = content.min;
                let view = ui.clip_rect();
                let painter = ui.painter().with_clip_rect(view);
                let stripe = ui.visuals().faint_bg_color;
                let body_top = origin.y + SHEET_HEADER_HEIGHT;
                let frozen_right = (view.left() + frozen_width).min(view.right());

                // Only the rows in view are painted, so a long rig scrolls
                // without paying for every row each frame.
                let rows = visible_rows(view, body_top, table.rows.len());

                // Body: stripes and parameter values. These scroll both ways;
                // the frozen layers below paint over them.
                for (index, row) in table
                    .rows
                    .iter()
                    .enumerate()
                    .take(rows.end)
                    .skip(rows.start)
                {
                    let y = body_top + index as f32 * SHEET_ROW_HEIGHT;
                    if index % 2 == 1 {
                        painter.rect_filled(
                            Rect::from_min_max(
                                pos2(view.left(), y),
                                pos2(view.right(), y + SHEET_ROW_HEIGHT),
                            ),
                            egui::CornerRadius::ZERO,
                            stripe,
                        );
                    }
                    for ((value, width), x) in row.values.iter().zip(&widths).zip(&param_x) {
                        let Some(value) = value else {
                            continue;
                        };
                        let rect = Rect::from_min_size(
                            pos2(origin.x + x, y),
                            Vec2::new(*width, SHEET_ROW_HEIGHT),
                        );
                        paint_sheet_text(&painter, rect, &value.text, true, SHEET_VALUE);
                    }
                }

                // The Name, FID and Patch columns stay at the left edge while
                // the parameters scroll horizontally under them.
                let strip = Rect::from_min_max(
                    pos2(view.left(), view.top() + SHEET_HEADER_HEIGHT),
                    pos2(frozen_right, view.bottom()),
                );
                painter.rect_filled(strip, egui::CornerRadius::ZERO, PANE_FILL);
                for (index, row) in table
                    .rows
                    .iter()
                    .enumerate()
                    .take(rows.end)
                    .skip(rows.start)
                {
                    let y = body_top + index as f32 * SHEET_ROW_HEIGHT;
                    if index % 2 == 1 {
                        painter.rect_filled(
                            Rect::from_min_max(
                                pos2(view.left(), y),
                                pos2(frozen_right, y + SHEET_ROW_HEIGHT),
                            ),
                            egui::CornerRadius::ZERO,
                            stripe,
                        );
                    }
                    // A fixture whose mode cannot be read has no parameters;
                    // mark its name and explain the error on hover. Every name
                    // shows itself on hover, so a clipped name stays readable.
                    let name_rect = Rect::from_min_size(
                        pos2(view.left(), y),
                        Vec2::new(name_width, SHEET_ROW_HEIGHT),
                    );
                    let name_hint = row.error.as_deref().unwrap_or(row.name.as_str());
                    ui.interact(
                        name_rect,
                        ui.id().with(("fixture-sheet-name", row.number)),
                        Sense::hover(),
                    )
                    .on_hover_text(name_hint);
                    let name_colour = if row.error.is_some() {
                        DANGER
                    } else {
                        SHEET_NAME
                    };
                    paint_sheet_text(&painter, name_rect, &row.name, false, name_colour);
                    let fid_rect = Rect::from_min_size(
                        pos2(view.left() + fid_x, y),
                        Vec2::new(SHEET_FID_WIDTH, SHEET_ROW_HEIGHT),
                    );
                    paint_sheet_text(
                        &painter,
                        fid_rect,
                        &row.number.to_string(),
                        false,
                        SHEET_IDENTIFIER,
                    );
                    let patch_rect = Rect::from_min_size(
                        pos2(view.left() + patch_x, y),
                        Vec2::new(SHEET_PATCH_WIDTH, SHEET_ROW_HEIGHT),
                    );
                    paint_sheet_text(&painter, patch_rect, &row.patch(), false, SHEET_IDENTIFIER);
                }

                // The header row stays at the top. Parameter headers scroll
                // horizontally with their columns; the frozen three are painted
                // again last so a scrolled header cannot show through them.
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(view.left(), view.top()),
                        pos2(view.right(), view.top() + SHEET_HEADER_HEIGHT),
                    ),
                    egui::CornerRadius::ZERO,
                    WINDOW_HEADER,
                );
                for ((column, width), x) in table.columns.iter().zip(&widths).zip(&param_x) {
                    let rect = Rect::from_min_size(
                        pos2(origin.x + x, view.top()),
                        Vec2::new(*width, SHEET_HEADER_HEIGHT),
                    );
                    if rect.right() < view.left() || rect.left() > view.right() {
                        continue;
                    }
                    paint_sheet_text(&painter, rect, &column.label, true, SHEET_HEADER);
                }
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(view.left(), view.top()),
                        pos2(frozen_right, view.top() + SHEET_HEADER_HEIGHT),
                    ),
                    egui::CornerRadius::ZERO,
                    WINDOW_HEADER,
                );
                let header_rect = |x: f32, width: f32| {
                    Rect::from_min_size(
                        pos2(view.left() + x, view.top()),
                        Vec2::new(width, SHEET_HEADER_HEIGHT),
                    )
                };
                paint_sheet_text(
                    &painter,
                    header_rect(name_x, name_width),
                    "Name",
                    false,
                    SHEET_HEADER,
                );
                paint_sheet_text(
                    &painter,
                    header_rect(fid_x, SHEET_FID_WIDTH),
                    "FID",
                    false,
                    SHEET_HEADER,
                );
                paint_sheet_text(
                    &painter,
                    header_rect(patch_x, SHEET_PATCH_WIDTH),
                    "Patch",
                    false,
                    SHEET_HEADER,
                );
                painter.line_segment(
                    [
                        pos2(view.left(), view.top() + SHEET_HEADER_HEIGHT),
                        pos2(view.right(), view.top() + SHEET_HEADER_HEIGHT),
                    ],
                    Stroke::new(1.0_f32, SHEET_RULE),
                );
            });
    }

    /// The Sequence Sheet is one table, like the Fixture Sheet: every cue in
    /// the active (main) sequence as a row, with No, Name, Trig, Fade, Delay
    /// and MIB columns. The active cue row is blue. Name, Trig, Fade, Delay and
    /// MIB are edited by right-clicking the cell, which opens the shared input
    /// dialog; the command it runs names the sequence explicitly.
    fn sequence_sheet(&mut self, ui: &mut Ui) {
        let active_sequence = self.snapshot.listings.active_sequence;
        let active_pool = active_sequence.and_then(|number| {
            self.snapshot
                .listings
                .pools
                .iter()
                .find(|row| row.kind == "Sequence" && row.number == number)
        });
        if let Some(number) = active_sequence {
            let default_name = format!("Sequence {number}");
            let caption = match active_pool {
                Some(row) if row.name != "-" && !row.name.eq_ignore_ascii_case(&default_name) => {
                    format!("{default_name}  \"{}\"", row.name)
                }
                _ => default_name,
            };
            ui.horizontal(|ui| {
                ui.monospace(
                    RichText::new(caption)
                        .strong()
                        .color(Color32::from_gray(220)),
                );
                ui.label(RichText::new("main").small().color(ACCENT));
                if let Some(row) = active_pool {
                    ui.label(RichText::new(&row.detail).small().color(MUTED));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("right-click a cell to edit")
                            .small()
                            .color(MUTED),
                    );
                });
            });
        }
        let rows: Vec<&PlaybackRow> = self
            .snapshot
            .listings
            .playback
            .iter()
            .filter(|row| Some(row.sequence) == active_sequence)
            .collect();
        if rows.is_empty() {
            ui.label("No cues stored.");
            return;
        }
        let layout = sequence_layout(ui.available_width());
        let columns = [
            (CueField::Name, layout.name_x, layout.name_width, false),
            (CueField::Trigger, layout.trig_x, SEQ_TRIG_WIDTH, false),
            (CueField::Fade, layout.fade_x, SEQ_FADE_WIDTH, true),
            (CueField::Delay, layout.delay_x, SEQ_DELAY_WIDTH, true),
            (CueField::Mib, layout.mib_x, SEQ_MIB_WIDTH, false),
        ];
        let body_height = SHEET_ROW_HEIGHT * rows.len() as f32;
        let total_height = SHEET_HEADER_HEIGHT + body_height;
        let mut pending: Option<(usize, CueField)> = None;

        ScrollArea::both()
            .id_salt("sequence-sheet")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (content, _) = ui.allocate_exact_size(
                    Vec2::new(layout.total_width, total_height),
                    Sense::hover(),
                );
                let origin = content.min;
                let view = ui.clip_rect();
                let painter = ui.painter().with_clip_rect(view);
                let stripe = ui.visuals().faint_bg_color;
                let body_top = origin.y + SHEET_HEADER_HEIGHT;
                let frozen_right = (view.left() + layout.frozen_width).min(view.right());
                let rows_in_view = visible_rows(view, body_top, rows.len());
                let scroll_clip = Rect::from_min_max(
                    pos2(
                        (view.left() + layout.frozen_width).min(view.right()),
                        view.top() + SHEET_HEADER_HEIGHT,
                    ),
                    view.max,
                );

                // Body: stripes, the blue active row and the editable cells.
                // Only rows in view are painted, so a long cue list stays live.
                for index in rows_in_view.clone() {
                    let row = rows[index];
                    let y = body_top + index as f32 * SHEET_ROW_HEIGHT;
                    if row.active {
                        painter.rect_filled(
                            Rect::from_min_max(
                                pos2(view.left(), y),
                                pos2(view.right(), y + SHEET_ROW_HEIGHT),
                            ),
                            egui::CornerRadius::ZERO,
                            SEQ_ACTIVE_ROW,
                        );
                    } else if index % 2 == 1 {
                        painter.rect_filled(
                            Rect::from_min_max(
                                pos2(view.left(), y),
                                pos2(view.right(), y + SHEET_ROW_HEIGHT),
                            ),
                            egui::CornerRadius::ZERO,
                            stripe,
                        );
                    }
                    for (field, x, width, right_aligned) in columns {
                        let rect = Rect::from_min_size(
                            pos2(origin.x + x, y),
                            Vec2::new(width, SHEET_ROW_HEIGHT),
                        );
                        let text = cue_field_text(row, field);
                        paint_sheet_text(
                            &painter,
                            rect,
                            &text,
                            right_aligned,
                            if row.active {
                                SEQ_ACTIVE_TEXT
                            } else {
                                SHEET_VALUE
                            },
                        );
                        let hit = rect.intersect(scroll_clip);
                        if hit.width() <= 0.0 || hit.height() <= 0.0 {
                            continue;
                        }
                        let response = ui.interact(
                            hit,
                            ui.id().with((
                                "sequence-sheet-cell",
                                row.sequence,
                                index,
                                field.label(),
                            )),
                            Sense::click(),
                        );
                        if response.secondary_clicked() {
                            pending = Some((index, field));
                        }
                        response.on_hover_text(format!("Right-click to edit {}", field.label()));
                    }
                }

                // The No column stays at the left edge while the other columns
                // scroll horizontally under it.
                let strip = Rect::from_min_max(
                    pos2(view.left(), view.top() + SHEET_HEADER_HEIGHT),
                    pos2(frozen_right, view.bottom()),
                );
                painter.rect_filled(strip, egui::CornerRadius::ZERO, PANE_FILL);
                for index in rows_in_view.clone() {
                    let row = rows[index];
                    let y = body_top + index as f32 * SHEET_ROW_HEIGHT;
                    if row.active {
                        painter.rect_filled(
                            Rect::from_min_max(
                                pos2(view.left(), y),
                                pos2(frozen_right, y + SHEET_ROW_HEIGHT),
                            ),
                            egui::CornerRadius::ZERO,
                            SEQ_ACTIVE_ROW,
                        );
                    } else if index % 2 == 1 {
                        painter.rect_filled(
                            Rect::from_min_max(
                                pos2(view.left(), y),
                                pos2(frozen_right, y + SHEET_ROW_HEIGHT),
                            ),
                            egui::CornerRadius::ZERO,
                            stripe,
                        );
                    }
                    let no_rect = Rect::from_min_size(
                        pos2(view.left(), y),
                        Vec2::new(SEQ_NO_WIDTH, SHEET_ROW_HEIGHT),
                    );
                    paint_sheet_text(
                        &painter,
                        no_rect,
                        &format_cue_number(row.cue),
                        false,
                        if row.active {
                            SEQ_ACTIVE_TEXT
                        } else {
                            SHEET_IDENTIFIER
                        },
                    );
                }

                // The header row stays at the top; scrollable headers scroll
                // with their columns and the frozen No header paints over them
                // last so a scrolled header cannot show through it.
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(view.left(), view.top()),
                        pos2(view.right(), view.top() + SHEET_HEADER_HEIGHT),
                    ),
                    egui::CornerRadius::ZERO,
                    WINDOW_HEADER,
                );
                for (field, x, width, right_aligned) in columns {
                    let rect = Rect::from_min_size(
                        pos2(origin.x + x, view.top()),
                        Vec2::new(width, SHEET_HEADER_HEIGHT),
                    );
                    if rect.right() < view.left() || rect.left() > view.right() {
                        continue;
                    }
                    paint_sheet_text(&painter, rect, field.label(), right_aligned, SHEET_HEADER);
                }
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(view.left(), view.top()),
                        pos2(frozen_right, view.top() + SHEET_HEADER_HEIGHT),
                    ),
                    egui::CornerRadius::ZERO,
                    WINDOW_HEADER,
                );
                let no_header = Rect::from_min_size(
                    pos2(view.left(), view.top()),
                    Vec2::new(SEQ_NO_WIDTH, SHEET_HEADER_HEIGHT),
                );
                paint_sheet_text(&painter, no_header, "No", false, SHEET_HEADER);
                painter.line_segment(
                    [
                        pos2(view.left(), view.top() + SHEET_HEADER_HEIGHT),
                        pos2(view.right(), view.top() + SHEET_HEADER_HEIGHT),
                    ],
                    Stroke::new(1.0_f32, SHEET_RULE),
                );
            });
        if let Some((index, field)) = pending {
            let row = rows[index].clone();
            self.open_cue_input(&row, field);
        }
    }

    fn pools(&mut self, ui: &mut Ui, filter: Option<&str>) {
        if !self
            .snapshot
            .listings
            .pools
            .iter()
            .any(|row| pool_matches(&row.kind, filter))
        {
            ui.label(match filter {
                Some(kind) => format!("No {kind} entries stored."),
                None => {
                    "No sequences, presets, groups, worlds, filters or effects stored.".to_string()
                }
            });
            return;
        }
        let mut action = None;
        ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("pools")
                    .num_columns(6)
                    .striped(true)
                    .spacing([12.0, 3.0])
                    .show(ui, |ui| {
                        for header in ["", "", "Kind", "No.", "Name", "Detail"] {
                            ui.monospace(RichText::new(header).strong());
                        }
                        ui.end_row();
                        for row in self
                            .snapshot
                            .listings
                            .pools
                            .iter()
                            .filter(|row| pool_matches(&row.kind, filter))
                        {
                            if row.kind == "Sequence" {
                                if row.active {
                                    ui.label(RichText::new("active").small().color(OK));
                                } else if ui.small_button("Select").clicked() {
                                    action = Some(pool_command(
                                        &row.kind,
                                        row.number,
                                        &row.detail,
                                        row.active,
                                    ));
                                }
                                ui.label("");
                            } else {
                                if ui
                                    .small_button(if row.active { "Off" } else { "Use" })
                                    .clicked()
                                {
                                    action = Some(pool_command(
                                        &row.kind,
                                        row.number,
                                        &row.detail,
                                        row.active,
                                    ));
                                }
                                if ui.small_button("Del").clicked() {
                                    action =
                                        Some(delete_command(&row.kind, row.number, &row.detail));
                                }
                            }
                            ui.monospace(&row.kind);
                            ui.monospace(row.number.to_string());
                            ui.monospace(&row.name);
                            ui.monospace(&row.detail);
                            ui.end_row();
                        }
                    });
            });
        if let Some(action) = action {
            self.token(&action);
        }
    }

    fn timecode(&mut self, ui: &mut Ui) {
        let rows = &self.snapshot.listings.timecode;
        if rows.is_empty() {
            ui.label("No timecode shows stored.");
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Locate:");
            ui.add(
                TextEdit::singleline(&mut self.timecode_at)
                    .desired_width(110.0)
                    .font(TextStyle::Monospace),
            );
            ui.label("Event:");
            ui.add(
                TextEdit::singleline(&mut self.timecode_event)
                    .desired_width(190.0)
                    .hint_text("Sequence 1 Cue 1"),
            );
        });
        let at = self.timecode_at.trim().to_string();
        let event = self.timecode_event.trim().to_string();
        let mut action = None;
        ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("timecode")
                    .num_columns(7)
                    .striped(true)
                    .spacing([12.0, 3.0])
                    .show(ui, |ui| {
                        for header in ["", "TC", "Kind", "Track", "Time", "Name", "Action"] {
                            ui.monospace(RichText::new(header).strong());
                        }
                        ui.end_row();
                        for row in rows {
                            if row.kind == TimecodeRowKind::Show {
                                ui.horizontal(|ui| {
                                    if ui.small_button("Start").clicked() {
                                        action = Some(format!("Timecode {} Start", row.timecode));
                                    }
                                    if ui.small_button("Pause").clicked() {
                                        action = Some(format!("Timecode {} Pause", row.timecode));
                                    }
                                    if ui.small_button("Stop").clicked() {
                                        action = Some(format!("Timecode {} Stop", row.timecode));
                                    }
                                    if !at.is_empty() && ui.small_button("Locate").clicked() {
                                        action = Some(format!("Timecode {} At {at}", row.timecode));
                                    }
                                    if !at.is_empty()
                                        && !event.is_empty()
                                        && ui.small_button("Add").clicked()
                                    {
                                        action = Some(format!(
                                            "Timecode {} Add {at} {event}",
                                            row.timecode
                                        ));
                                    }
                                });
                            } else {
                                ui.label("");
                            }
                            ui.monospace(row.timecode.to_string());
                            ui.monospace(row.kind.label());
                            ui.monospace(if row.track == 0 {
                                "-".to_string()
                            } else {
                                row.track.to_string()
                            });
                            ui.monospace(&row.at);
                            ui.monospace(&row.name);
                            ui.monospace(&row.action);
                            ui.end_row();
                        }
                    });
            });
        if let Some(action) = action {
            self.token(&action);
        }
    }

    fn playbacks(&mut self, ui: &mut Ui) {
        let mut pending = None;
        let mut flash_action = None;
        let mut open_fader: Option<u16> = None;
        // A slider handles the primary button for dragging, so a right-click
        // is read from the pointer over the slider's own rectangle.
        let right_clicked = |ui: &Ui, rect: Rect| {
            ui.input(|input| {
                input.pointer.button_pressed(egui::PointerButton::Secondary)
                    && input
                        .pointer
                        .interact_pos()
                        .is_some_and(|pointer| rect.contains(pointer))
            })
        };
        let has_executor: [bool; 9] = std::array::from_fn(|index| {
            self.snapshot
                .desk
                .executors
                .iter()
                .any(|view| usize::from(view.number) == index + 1)
        });
        let flash: [bool; 9] = std::array::from_fn(|index| {
            self.snapshot
                .desk
                .executors
                .iter()
                .find(|view| usize::from(view.number) == index + 1)
                .map(|view| view.flash)
                .unwrap_or(false)
        });
        ScrollArea::vertical()
            .id_salt("playback-controls")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.monospace(format!(
                    "FADERS  ·  page {}  {}",
                    self.snapshot.desk.page, self.snapshot.desk.page_name
                ));
                ScrollArea::horizontal()
                    .id_salt("playback-faders")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().slider_width = 48.0;
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.horizontal(|ui| {
                            for number in 1..=9 {
                                ui.vertical(|ui| {
                                    ui.monospace(format!("{number}"));
                                    let enabled = has_executor[number - 1];
                                    let before = self.faders[number - 1];
                                    let response = ui.add_enabled(
                                        enabled,
                                        egui::Slider::new(
                                            &mut self.faders[number - 1],
                                            0.0..=100.0,
                                        )
                                        .vertical()
                                        .show_value(true),
                                    );
                                    if response.changed() {
                                        pending =
                                            Some((number as u16, self.faders[number - 1] / 100.0));
                                    }
                                    if response.has_focus() {
                                        let step = step_from_keys(ui);
                                        if step != 0.0 {
                                            self.faders[number - 1] = step_percent(before, step);
                                            pending = Some((
                                                number as u16,
                                                self.faders[number - 1] / 100.0,
                                            ));
                                        }
                                    }
                                    if enabled && right_clicked(ui, response.rect) {
                                        open_fader = Some(number as u16);
                                    }
                                    let _ = response.on_hover_text(
                                        "Drag or use the arrow keys; right-click to type a value",
                                    );
                                    if enabled
                                        && ui
                                            .selectable_label(
                                                flash[number - 1],
                                                RichText::new("F").small(),
                                            )
                                            .on_hover_text("Flash")
                                            .clicked()
                                    {
                                        flash_action = Some(if flash[number - 1] {
                                            format!("Executor {number} Flash Off")
                                        } else {
                                            format!("Executor {number} Flash")
                                        });
                                    }
                                });
                            }
                        });
                    });
                ui.separator();
                ui.monospace("GRAND");
                let before = self.grand;
                let response = ui.add(
                    egui::Slider::new(&mut self.grand, 0.0..=100.0)
                        .text("grand master")
                        .show_value(true),
                );
                if response.changed() {
                    pending = Some((0, self.grand / 100.0));
                }
                if response.has_focus() {
                    let step = step_from_keys(ui);
                    if step != 0.0 {
                        self.grand = step_percent(before, step);
                        pending = Some((0, self.grand / 100.0));
                    }
                }
                if right_clicked(ui, response.rect) {
                    open_fader = Some(0);
                }
                let _ = response
                    .on_hover_text("Drag or use the arrow keys; right-click to type a value");
                ui.add_space(4.0);
                let running = self.snapshot.playing.len();
                ui.monospace(format!("{running} playback(s) running"));
            });
        if pending.is_some() {
            self.pending_fader = pending;
        }
        if let Some(executor) = open_fader {
            self.open_playback_input(executor);
        }
        if let Some(action) = flash_action {
            self.token(&action);
        }
    }

    fn masters(&mut self, ui: &mut Ui) {
        let mut action = None;
        ScrollArea::both()
            .id_salt("masters")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Page Prev").clicked() {
                        action = Some("Page Prev".to_string());
                    }
                    if ui.button("Page Next").clicked() {
                        action = Some("Page Next".to_string());
                    }
                });
                ui.separator();
                ui.monospace(format!(
                    "Page      {}  {}",
                    self.snapshot.desk.page, self.snapshot.desk.page_name
                ));
                ui.monospace(format!(
                    "Grand     {:.0}%",
                    self.snapshot.desk.grand * 100.0
                ));
                ui.monospace(format!("Rate      {:.0}%", self.snapshot.desk.rate * 100.0));
                ui.monospace(format!("Tempo     {:.1} BPM", self.snapshot.desk.tempo));
                ui.monospace(format!("Selected  {}", self.snapshot.desk.selection.len()));
                ui.monospace(format!("Blind     {}", yes_no(self.snapshot.desk.blind)));
                ui.monospace(format!("Blackout  {}", yes_no(self.snapshot.desk.blackout)));
            });
        if let Some(action) = action {
            self.token(&action);
        }
    }

    fn running_playbacks(&mut self, ui: &mut Ui) {
        if self.snapshot.playing.is_empty() {
            ui.label("No playback is running.");
            return;
        }
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for playback in &self.snapshot.playing {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(format!("{:<18}", playback.target));
                        ui.monospace(format!("{:<10}", playback.cue));
                        ui.monospace(format!("{:>4.0}%", playback.progress * 100.0));
                        let label = if playback.done {
                            "complete".to_string()
                        } else if playback.paused {
                            "paused".to_string()
                        } else {
                            "running".to_string()
                        };
                        ui.label(if playback.done || playback.paused {
                            RichText::new(label).color(MUTED)
                        } else {
                            RichText::new(label).color(OK)
                        });
                    });
                }
            });
    }

    fn dmx_sheet(&mut self, ui: &mut Ui) {
        let universes: Vec<(u16, Vec<u8>)> = self
            .snapshot
            .frame
            .universes()
            .map(|(number, slots)| (number, slots.to_vec()))
            .collect();
        if universes.is_empty() {
            ui.label("No rendered universes yet.");
            return;
        }
        ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (universe, slots) in universes {
                    ui.monospace(
                        RichText::new(format!("Universe {universe}"))
                            .strong()
                            .color(ACCENT),
                    );
                    egui::Grid::new(format!("dmx-{universe}"))
                        .num_columns(16)
                        .striped(true)
                        .spacing([5.0, 1.0])
                        .show(ui, |ui| {
                            for address in 1..=slots.len() {
                                let value = slots[address - 1];
                                ui.monospace(
                                    RichText::new(format!("{address:03}:{value:03}"))
                                        .small()
                                        .color(if value == 0 {
                                            MUTED
                                        } else {
                                            Color32::from_gray(220)
                                        }),
                                );
                                if address % 16 == 0 {
                                    ui.end_row();
                                }
                            }
                        });
                    ui.add_space(6.0);
                }
            });
    }

    /// A command prompt and the last result, for the Command Line window.
    fn command_line(&mut self, ui: &mut Ui) {
        self.command_prompt(ui);
        ScrollArea::vertical()
            .id_salt("command-line-output")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(echo) = self.model.last_echo() {
                    ui.monospace(RichText::new(format!("> {echo}")).color(Color32::from_gray(140)));
                }
                let colour = if self.model.error { DANGER } else { MUTED };
                ui.monospace(RichText::new(&self.model.message).color(colour));
                ui.label(
                    RichText::new("Please or Enter runs the line · Escape clears it")
                        .small()
                        .color(MUTED),
                );
            });
    }

    fn command_history(&mut self, ui: &mut Ui) {
        self.command_prompt(ui);
        let colour = if self.model.error { DANGER } else { MUTED };
        ui.monospace(RichText::new(&self.model.message).color(colour));
        ui.separator();
        if self.model.history.is_empty() {
            ui.label("No commands run yet.");
            return;
        }
        let history = self.model.history.clone();
        let mut recall = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for entry in &history {
                    let command = ui.add(
                        Label::new(
                            RichText::new(format!("> {}", entry.command))
                                .monospace()
                                .color(if entry.error {
                                    DANGER
                                } else {
                                    Color32::from_gray(220)
                                }),
                        )
                        .sense(Sense::click()),
                    );
                    if command.clicked() {
                        recall = Some(entry.command.clone());
                    }
                    command.on_hover_text("Click to recall this command");
                    ui.label(RichText::new(&entry.message).small().color(if entry.error {
                        DANGER
                    } else {
                        MUTED
                    }));
                    ui.separator();
                }
            });
        if let Some(command) = recall {
            self.model.input = command;
            self.focus_command = true;
        }
    }

    fn status(&mut self, ui: &mut Ui) {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for line in &self.snapshot.listings.status {
                    ui.monospace(line);
                }
            });
    }

    /// The one prompt both command windows use: Please or Enter submits
    /// through `Model::submit`, so its echo and history match the terminal's.
    /// In a narrow tile the prefix is dropped and the button shrinks so the
    /// input and Please still fit side by side.
    fn command_prompt(&mut self, ui: &mut Ui) {
        let mut submit = false;
        let compact = ui.available_width() < 240.0;
        ui.horizontal(|ui| {
            if !compact {
                ui.monospace(RichText::new("openlight>").color(ACCENT));
            }
            // Leave room for the key that runs the line.
            let reserve = if compact { 56.0 } else { 76.0 };
            let width = (ui.available_width() - reserve).max(24.0);
            let response = ui.add(
                TextEdit::singleline(&mut self.model.input)
                    .desired_width(width)
                    .font(TextStyle::Monospace)
                    .hint_text("command"),
            );
            if self.focus_command {
                response.request_focus();
                self.focus_command = false;
            }
            submit = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            let clicked = if compact {
                ui.small_button("Please")
                    .on_hover_text("Run the line")
                    .clicked()
            } else {
                ui.button("Please").on_hover_text("Run the line").clicked()
            };
            if clicked {
                submit = true;
            }
        });
        if submit {
            let _ = self.model.submit(&self.app);
            self.focus_command = true;
        }
    }
}

fn pool_matches(kind: &str, filter: Option<&str>) -> bool {
    filter.is_none_or(|wanted| kind == wanted)
}

/// The width of one piece of sheet text at the cell font.
fn sheet_text_width(ui: &Ui, text: &str) -> f32 {
    ui.fonts(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), FontId::monospace(12.0), SHEET_HEADER)
            .size()
            .x
    })
}

/// Draw one sheet cell, clipped to its column so a long name or value cannot
/// run into its neighbour. Values and parameter headers are right-aligned;
/// identifiers and their headers are left-aligned.
fn paint_sheet_text(
    painter: &Painter,
    rect: Rect,
    text: &str,
    right_aligned: bool,
    colour: Color32,
) {
    let painter = painter.with_clip_rect(rect);
    let (position, anchor) = if right_aligned {
        (
            pos2(rect.right() - 2.0, rect.center().y),
            Align2::RIGHT_CENTER,
        )
    } else {
        (
            pos2(rect.left() + 2.0, rect.center().y),
            Align2::LEFT_CENTER,
        )
    };
    painter.text(position, anchor, text, FontId::monospace(12.0), colour);
}

/// A 5% keyboard nudge while a fader has focus.
fn step_from_keys(ui: &Ui) -> f64 {
    ui.input(|input| {
        if input.key_pressed(Key::ArrowUp) || input.key_pressed(Key::ArrowRight) {
            5.0
        } else if input.key_pressed(Key::ArrowDown) || input.key_pressed(Key::ArrowLeft) {
            -5.0
        } else {
            0.0
        }
    })
}

fn yes_no(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_columns_end_where_the_parameters_start() {
        let layout = SheetLayout::new(&[SHEET_PARAM_WIDTH, 80.0], SHEET_NAME_WIDTH);
        assert_eq!(layout.frozen_width, 314.0);
        assert_eq!(layout.param_x, [314.0, 400.0]);
        assert_eq!(layout.total_width, 480.0);
    }

    #[test]
    fn an_empty_sheet_keeps_the_frozen_columns_wide_enough() {
        let layout = SheetLayout::new(&[], SHEET_NAME_WIDTH);
        assert_eq!(layout.total_width, layout.frozen_width);
        assert!(layout.param_x.is_empty());
    }

    #[test]
    fn a_narrow_sheet_shrinks_the_name_column_to_show_a_parameter() {
        assert_eq!(sheet_name_width(440.0), SHEET_NAME_WIDTH);
        assert_eq!(sheet_name_width(308.0), 98.0);
        assert_eq!(sheet_name_width(100.0), SHEET_NAME_MIN_WIDTH);
        let layout = SheetLayout::new(&[SHEET_PARAM_WIDTH], sheet_name_width(308.0));
        assert_eq!(layout.frozen_width, 232.0);
        assert!(
            layout.param_x[0] + SHEET_PARAM_WIDTH <= 308.0,
            "one parameter column fits beside the frozen columns"
        );
    }

    #[test]
    fn visible_rows_follow_the_scroll_offset() {
        let view = Rect::from_min_size(pos2(0.0, 20.0), Vec2::new(200.0, 100.0));
        assert_eq!(visible_rows(view, 40.0, 100), 0..5);
        assert_eq!(
            visible_rows(view, -60.0, 100),
            4..11,
            "a partly visible row at the top is painted"
        );
        assert_eq!(visible_rows(view, 40.0, 2), 0..2);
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
    fn the_sequence_sheet_paints_the_active_row_and_opens_the_editor_on_right_click() {
        use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput};
        use openlight_app::{App, AppOptions, JournalChoice};
        use openlight_desktop::input::InputTarget;
        use std::path::Path;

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
        app.execute("Fixture 1 At 0").unwrap();
        app.execute("Store Cue 2 Fade 1").unwrap();
        app.execute("Clear Values").unwrap();
        app.execute("Go Cue 2").unwrap();

        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let ctx = Context::default();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1280.0, 800.0));
        let pane = Rect::from_min_size(pos2(100.0, 100.0), Vec2::new(900.0, 300.0));
        let run = |events: Vec<Event>, desktop: &mut Desktop| {
            let input = RawInput {
                screen_rect: Some(screen),
                events,
                ..RawInput::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        ui.scope_builder(egui::UiBuilder::new().max_rect(pane), |ui| {
                            desktop.sequence_sheet(ui);
                        });
                    });
            })
        };
        let output = run(Vec::new(), &mut desktop);
        let mut fills = Vec::new();
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect_fill_rects(&clipped.shape, SEQ_ACTIVE_ROW, &mut fills);
            collect_texts(&clipped.shape, &mut texts);
        }
        assert!(texts.iter().any(|text| text == "Sequence 1"), "{texts:?}");
        assert!(texts.iter().any(|text| text == "main"), "{texts:?}");
        let active_row = fills
            .iter()
            .copied()
            .filter(|rect| rect.width() > pane.width() * 0.75)
            .max_by(|a, b| a.width().total_cmp(&b.width()))
            .expect("the running cue row is filled blue");
        assert!((active_row.height() - SHEET_ROW_HEIGHT).abs() < 0.01);
        assert!(
            fills
                .iter()
                .any(|rect| (rect.height() - SHEET_ROW_HEIGHT).abs() < 0.01
                    && rect.width() <= SEQ_NO_WIDTH + SHEET_COLUMN_GAP + 0.01),
            "the frozen No strip repeats the blue fill: {fills:?}"
        );

        // Right-click the Fade cell of the active second row.
        let layout = sequence_layout(pane.width());
        let cell = pos2(
            active_row.left() + layout.fade_x + SEQ_FADE_WIDTH / 2.0,
            active_row.center().y,
        );
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::default(),
        };
        let _ = run(vec![Event::PointerMoved(cell)], &mut desktop);
        let _ = run(vec![button(cell, true)], &mut desktop);
        let _ = run(vec![button(cell, false)], &mut desktop);

        let dialog = desktop
            .input
            .as_ref()
            .expect("right-click opens the dialog");
        assert_eq!(
            dialog.target(),
            InputTarget::CueField {
                sequence: 1,
                cue: 2.0,
                field: CueField::Fade
            }
        );
        assert_eq!(dialog.text(), "1");
    }

    fn collect_text_places(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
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

    #[test]
    fn right_click_on_the_grand_master_opens_the_shared_input() {
        use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
        use openlight_app::{App, AppOptions, JournalChoice};
        use openlight_desktop::input::InputTarget;
        use std::path::Path;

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
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let ctx = Context::default();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1280.0, 800.0));
        let pane = Rect::from_min_size(pos2(100.0, 100.0), Vec2::new(600.0, 400.0));
        let run = |events: Vec<Event>, desktop: &mut Desktop| {
            let input = RawInput {
                screen_rect: Some(screen),
                events,
                ..RawInput::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        ui.scope_builder(egui::UiBuilder::new().max_rect(pane), |ui| {
                            desktop.playbacks(ui);
                        });
                    });
            })
        };
        let output = run(Vec::new(), &mut desktop);
        let mut places = Vec::new();
        for clipped in &output.shapes {
            collect_text_places(&clipped.shape, &mut places);
        }
        let (_, at) = places
            .iter()
            .find(|(text, _)| text == "grand master")
            .expect("the grand master slider is painted");
        let click: Pos2 = pos2(at.x - 100.0, at.y + 6.0);
        let secondary = |pos: Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::default(),
        };
        let _ = run(vec![Event::PointerMoved(click)], &mut desktop);
        let _ = run(vec![secondary(click, true)], &mut desktop);
        let _ = run(vec![secondary(click, false)], &mut desktop);

        let dialog = desktop
            .input
            .as_ref()
            .expect("right-clicking the grand master opens the dialog");
        assert_eq!(dialog.target(), InputTarget::Playback { executor: 0 });
        assert_eq!(
            dialog.value.title,
            "[Absolute] Edit 'Grand Master' [0 .. 100]"
        );
        assert_eq!(dialog.value.text, "100");
    }

    #[test]
    fn right_click_on_an_executor_fader_opens_the_shared_input() {
        use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
        use openlight_app::{App, AppOptions, JournalChoice};
        use openlight_desktop::input::InputTarget;
        use std::path::Path;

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
        app.execute("Store Cue 1 Fade 0").unwrap();
        app.execute("Clear Values").unwrap();
        app.execute("Assign Executor 1 Sequence 1").unwrap();
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let ctx = Context::default();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1280.0, 800.0));
        let pane = Rect::from_min_size(pos2(100.0, 100.0), Vec2::new(600.0, 400.0));
        let run = |events: Vec<Event>, desktop: &mut Desktop| {
            let input = RawInput {
                screen_rect: Some(screen),
                events,
                ..RawInput::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        ui.scope_builder(egui::UiBuilder::new().max_rect(pane), |ui| {
                            desktop.playbacks(ui);
                        });
                    });
            })
        };
        let output = run(Vec::new(), &mut desktop);
        let mut places = Vec::new();
        for clipped in &output.shapes {
            collect_text_places(&clipped.shape, &mut places);
        }
        let (_, at) = places
            .iter()
            .find(|(text, _)| text == "1")
            .expect("the first executor fader is painted");
        let click: Pos2 = pos2(at.x + 24.0, at.y + 45.0);
        let secondary = |pos: Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::default(),
        };
        let _ = run(vec![Event::PointerMoved(click)], &mut desktop);
        let _ = run(vec![secondary(click, true)], &mut desktop);
        let _ = run(vec![secondary(click, false)], &mut desktop);

        let dialog = desktop
            .input
            .as_ref()
            .expect("right-clicking the executor fader opens the dialog");
        assert_eq!(dialog.target(), InputTarget::Playback { executor: 1 });
        assert_eq!(
            dialog.value.title,
            "[Absolute] Edit 'Executor 1' [0 .. 100]"
        );
        assert_eq!(dialog.value.text, "100");
    }

    #[test]
    fn right_click_on_a_patch_address_opens_the_shared_input() {
        use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput};
        use openlight_app::{App, AppOptions, JournalChoice};
        use openlight_desktop::input::InputTarget;
        use std::path::Path;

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
        let mut desktop = Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let ctx = Context::default();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1280.0, 800.0));
        let pane = Rect::from_min_size(pos2(100.0, 100.0), Vec2::new(900.0, 400.0));
        let run = |events: Vec<Event>, desktop: &mut Desktop| {
            let input = RawInput {
                screen_rect: Some(screen),
                events,
                ..RawInput::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        ui.scope_builder(egui::UiBuilder::new().max_rect(pane), |ui| {
                            desktop.patch(ui);
                        });
                    });
            })
        };
        let output = run(Vec::new(), &mut desktop);
        let mut places = Vec::new();
        for clipped in &output.shapes {
            collect_text_places(&clipped.shape, &mut places);
        }
        let (_, at) = places
            .iter()
            .find(|(text, _)| text == "1.001")
            .expect("the patch address is painted");
        let click = pos2(at.x + 6.0, at.y + 6.0);
        let secondary = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::default(),
        };
        let _ = run(vec![Event::PointerMoved(click)], &mut desktop);
        let _ = run(vec![secondary(click, true)], &mut desktop);
        let _ = run(vec![secondary(click, false)], &mut desktop);

        let dialog = desktop
            .input
            .as_ref()
            .expect("right-clicking the address opens the dialog");
        assert_eq!(
            dialog.target(),
            InputTarget::PatchAddress {
                fixture: 1,
                type_key: "OpenLight Demo Wash".into(),
                mode: "4ch".into(),
                name: "Demo Wash".into(),
            }
        );
        assert_eq!(dialog.value.title, "[Absolute] Edit 'Fixture 1 Patch'");
        assert_eq!(dialog.text(), "1.001");
    }

    #[test]
    fn sequence_columns_keep_every_field_visible_and_never_overlap() {
        let layout = sequence_layout(600.0);
        assert!(layout.name_width > SEQ_NAME_MIN_WIDTH);
        assert!(layout.name_width < SEQ_NAME_MAX_WIDTH);
        assert_eq!(layout.frozen_width, SEQ_NO_WIDTH + SHEET_COLUMN_GAP);
        assert_eq!(layout.name_x, layout.frozen_width);
        assert!(layout.name_x + layout.name_width < layout.trig_x);
        assert!(layout.trig_x + SEQ_TRIG_WIDTH < layout.fade_x);
        assert!(layout.fade_x + SEQ_FADE_WIDTH < layout.delay_x);
        assert!(layout.delay_x + SEQ_DELAY_WIDTH < layout.mib_x);
        assert_eq!(layout.mib_x + SEQ_MIB_WIDTH, layout.total_width);
        assert_eq!(layout.total_width, 600.0);
    }

    #[test]
    fn a_narrow_sequence_sheet_scrolls_instead_of_squeezing_columns() {
        let layout = sequence_layout(320.0);
        assert_eq!(layout.name_width, SEQ_NAME_MIN_WIDTH);
        assert!(layout.total_width > 320.0);
        let wide = sequence_layout(2000.0);
        assert_eq!(wide.name_width, SEQ_NAME_MAX_WIDTH);
        assert!(wide.total_width < 2000.0);
    }
}
