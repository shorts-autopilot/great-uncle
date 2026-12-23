//! The eframe window: a user-defined screen of movable windows.
//!
//! The screen, its 12 × 8 dotted cell grid and any placed window are drawn. A
//! click on empty canvas opens the Add Window picker at that point; choosing a
//! catalogue tile places that window at the clicked cell and closes the picker.
//!
//! Three pieces share the work. This file owns the canvas, the window frame and
//! the eframe loop; `panes` draws what each window kind shows; `picker` draws
//! the catalogue. Every control still becomes command text through [`Model`],
//! so no pane can mutate the show directly.

mod encoder;
mod input;
mod panes;
mod patch;
mod picker;
mod pools;
mod view3d;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use eframe::egui;
use openlight_app::{App, Snapshot};
use openlight_desktop::encoder::EncoderTab;
use openlight_desktop::pools::is_pool_grid_window;
use openlight_desktop::view3d::Camera;
use openlight_desktop::workspace::{
    GridRect, Window, WindowId, WindowKind, WindowTab, COLUMNS, ROWS,
};
use openlight_desktop::Model;

use encoder::EncoderBarState;
use input::InputDialog;
use patch::PatchUi;
use pools::{is_pool_window, PoolUi};

use eframe::egui::{
    Align, Align2, Color32, FontId, Key, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke,
    TextStyle, Ui, UiBuilder, Vec2,
};

const SCREEN: Color32 = Color32::from_rgb(9, 11, 15);
const WINDOW: Color32 = Color32::from_rgb(24, 28, 35);
const WINDOW_HEADER: Color32 = Color32::from_rgb(32, 37, 46);
/// The pane body sits a shade darker than the frame, so the area a window
/// fills reads at a glance without competing with its content.
const PANE_FILL: Color32 = Color32::from_rgb(20, 24, 30);
const GRID_LINE: Color32 = Color32::from_rgb(38, 43, 52);
/// One thin line on the grid cells a window claims, so its footprint is
/// visible even when its pane is empty.
const WINDOW_OUTLINE: Color32 = Color32::from_rgb(74, 84, 98);
const ACCENT: Color32 = Color32::from_rgb(225, 165, 72);
const MUTED: Color32 = Color32::from_rgb(150, 157, 168);
const DANGER: Color32 = Color32::from_rgb(229, 94, 94);
const OK: Color32 = Color32::from_rgb(111, 190, 139);

/// A snapshot at least every 250 ms even when nothing changed, so the rendered
/// frame and the status counters stay live.
const SNAPSHOT_FLOOR: Duration = Duration::from_millis(250);
/// While a 3D Viewer is open the rig is refreshed this often, so beams follow a
/// running cue instead of stepping four times a second. A small rig can afford
/// a full snapshot at that rate; a large one refreshes only its rig between
/// the normal full snapshots.
const VIEW3D_SNAPSHOT_FLOOR: Duration = Duration::from_millis(50);
/// Above this many fixtures a full listing costs too much for 20 fps; only the
/// rig is rebuilt between full snapshots.
const VIEW3D_FULL_RIG_LIMIT: usize = 64;
/// The rig read is O(fixtures): 500 fixtures cost about 5 ms in release and
/// 4 096 cost about 44 ms. Each block of this many fixtures therefore stretches
/// both viewer floors, so a huge rig cannot spend the whole UI thread on
/// snapshots.
const VIEW3D_LARGE_RIG: usize = 512;
/// One executor command at most every 33 ms while a fader is dragged.
const FADER_INTERVAL: Duration = Duration::from_millis(33);

/// A dim backdrop over the workspace under a modal dialog: it blocks clicks
/// on every window, so nothing behind the dialog can change while it is open.
fn modal_backdrop(ctx: &egui::Context, id: &'static str) {
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(96));
        });
}

/// The top-left corner that centres a dialog of this size on the screen and
/// keeps it fully on screen.
fn modal_pos(screen: Rect, width: f32, height: f32) -> Pos2 {
    Pos2::new(
        (screen.center().x - width / 2.0).clamp(
            screen.left() + 8.0,
            (screen.right() - width - 8.0).max(screen.left() + 8.0),
        ),
        (screen.center().y - height / 2.0).max(screen.top() + 8.0),
    )
}

/// Whether Enter pressed this frame belongs to the modal dialog: the keyboard
/// focus must sit inside the dialog window, or be dropped by a single-line
/// field's Enter, so a background prompt cannot apply the dialog.
fn enter_in_dialog(ctx: &egui::Context, dialog_rect: Option<Rect>) -> bool {
    match (dialog_rect, ctx.memory(|memory| memory.focused())) {
        (Some(rect), Some(id)) => ctx
            .read_response(id)
            .is_some_and(|response| rect.contains_rect(response.rect)),
        (Some(_), None) => true,
        (None, _) => false,
    }
}

pub fn run(app: App) -> Result<(), String> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenLight")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "OpenLight",
        native_options,
        Box::new(|cc| Ok(Box::new(Desktop::new(app, cc)))),
    )
    .map_err(|error| error.to_string())
}

#[derive(Clone, Copy)]
struct DragState {
    id: WindowId,
    start_pointer: Pos2,
    start: GridRect,
}

#[derive(Clone, Copy)]
struct ResizeState {
    id: WindowId,
    start_pointer: Pos2,
    start: GridRect,
}

struct Desktop {
    app: App,
    model: Model,
    /// One owned copy per repaint; drawing never holds the engine lock.
    snapshot: Snapshot,
    last_snapshot: Instant,
    last_rig_snapshot: Instant,
    last_fader_send: Instant,
    /// `(executor, 0..=1)`, latest value wins while a drag is throttled.
    pending_fader: Option<(u16, f64)>,
    /// Fader positions as the operator left them, 0..=100.
    faders: [f64; 9],
    grand: f64,
    /// Position the timecode `Locate` and `Add` buttons send.
    timecode_at: String,
    /// Event text for the timecode `Add` button, e.g. `Sequence 1 Cue 1`.
    timecode_event: String,
    /// One camera per open 3D Viewer. Session state, like the layout: it is
    /// never saved and never sent to the engine.
    cameras: BTreeMap<WindowId, Camera>,
    /// One cached stage texture per open 3D Viewer.
    viewer_renders: BTreeMap<WindowId, view3d::ViewerRenderCache>,
    /// Active tab and wheel gesture state per open Encoder Bar. Session state,
    /// like the cameras: never saved and never sent to the engine.
    encoders: BTreeMap<WindowId, EncoderBarState>,
    /// The Encoder Bar tab every bar shows and the Dynamic preset pool follows.
    /// Session state; starts on Dimmer.
    encoder_tab: EncoderTab,
    /// Focus a command prompt on the next frame.
    focus_command: bool,
    show_add_picker: bool,
    picker_pos: Pos2,
    picker_cell: Option<(u16, u16)>,
    picker_tab: WindowTab,
    /// The library and insert form, which cover the screen while open.
    patch: PatchUi,
    /// The shared value input dialog, opened by a right-click on an editable
    /// value. Session state; nothing is saved until Please runs its command.
    input: Option<InputDialog>,
    /// The pool windows' session state: the modal tile dialog. Opened by a
    /// tile click while the command line has `Store` in it; cleared on Escape,
    /// Cancel or when a pool window closes.
    pool_ui: PoolUi,
    drag: Option<DragState>,
    resize: Option<ResizeState>,
}

impl Desktop {
    fn new(app: App, cc: &eframe::CreationContext<'_>) -> Self {
        apply_theme(&cc.egui_ctx);
        Self::build(app)
    }

    /// Build the desktop without an eframe context, for headless GUI tests.
    #[cfg(test)]
    fn for_test(app: App) -> Self {
        Self::build(app)
    }

    fn build(app: App) -> Self {
        let snapshot = app.snapshot();
        let mut desktop = Self {
            app,
            model: Model::new(),
            snapshot,
            last_snapshot: Instant::now(),
            last_rig_snapshot: Instant::now(),
            last_fader_send: Instant::now(),
            pending_fader: None,
            faders: [100.0; 9],
            grand: 100.0,
            timecode_at: "00:00:00:00".into(),
            timecode_event: String::new(),
            cameras: BTreeMap::new(),
            viewer_renders: BTreeMap::new(),
            encoders: BTreeMap::new(),
            encoder_tab: EncoderTab::default(),
            focus_command: false,
            show_add_picker: false,
            picker_pos: Pos2::ZERO,
            picker_cell: None,
            picker_tab: WindowTab::Common,
            patch: PatchUi::default(),
            input: None,
            pool_ui: PoolUi::default(),
            drag: None,
            resize: None,
        };
        desktop.sync_faders();
        desktop
    }

    /// Append a board key's text to the command line. Nothing runs until the
    /// operator presses Please or Enter.
    fn token(&mut self, token: &str) {
        self.model.push_token(token);
        self.focus_command = true;
    }

    /// Copy the engine's master and executor positions back into the widgets.
    fn sync_faders(&mut self) {
        self.grand = self.snapshot.desk.grand * 100.0;
        for view in &self.snapshot.desk.executors {
            if let Some(slot) = self
                .faders
                .get_mut(usize::from(view.number.saturating_sub(1)))
            {
                *slot = view.fader * 100.0;
            }
        }
    }

    fn flush_fader(&mut self, ctx: &egui::Context) {
        let Some((executor, value)) = self.pending_fader else {
            return;
        };
        if self.last_fader_send.elapsed() < FADER_INTERVAL {
            ctx.request_repaint_after(FADER_INTERVAL);
            return;
        }
        let _ = self.model.drag_fader(&self.app, executor, value);
        self.last_fader_send = Instant::now();
        self.pending_fader = None;
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.key_pressed(Key::Escape)) {
            if self.pool_ui.escape() {
                // Escape cancels the open pool dialog and any Store in the
                // command line with it.
                self.clear_store_command();
            } else if self.input.is_some() {
                self.input = None;
            } else if self.patch.is_open() {
                let _ = self.patch.back();
            } else if self.show_add_picker {
                self.show_add_picker = false;
            } else {
                self.model.input.clear();
            }
        }
    }

    fn workspace_panel(&mut self, ctx: &egui::Context) {
        let mut open_picker_at = None;
        // No panel margin: the grid reaches the window edge and a click in the
        // corner is still a click on the canvas.
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ctx, |ui| {
                let screen = ui.max_rect();
                let cell = cell_size(screen);
                ui.painter().rect_filled(screen, 0.0, SCREEN);
                paint_grid(ui, screen, cell);

                // The insert flow is modal: it replaces the workspace while it
                // is open, so no window or the picker can be clicked through.
                if self.patch.is_open() {
                    self.patch_modal(ui, screen);
                    return;
                }

                if self.model.workspace.is_empty() {
                    paint_empty_screen(ui, screen);
                }

                let windows = self.model.workspace.windows().to_vec();

                // The click is tested before anything is drawn, while every
                // placed window is still in the workspace. The close button
                // removes its window during the frame, so testing afterwards
                // reads the cell as empty and opens the picker under the
                // pointer that just closed a pane.
                let clicked = ui.input(|input| input.pointer.primary_clicked());
                if clicked && !self.show_add_picker {
                    if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
                        if screen.contains(pointer) {
                            if let Some((x, y)) = grid_cell(screen, cell, pointer) {
                                if self.model.workspace.window_at(x, y).is_none() {
                                    open_picker_at = Some((pointer, (x, y)));
                                }
                            }
                        }
                    }
                }

                for window in windows {
                    self.draw_window(ui, &window, screen, cell);
                }
                self.apply_layout_gestures(ctx, cell);
            });
        if let Some((pos, cell)) = open_picker_at {
            self.show_add_picker = true;
            self.picker_pos = pos;
            self.picker_cell = Some(cell);
            self.picker_tab = WindowTab::Common;
        }
        self.add_picker(ctx);
    }

    /// The title bar text of a window. The Dynamic preset pool names the
    /// Encoder Bar tab it follows.
    fn window_title(&self, kind: WindowKind) -> Cow<'static, str> {
        match kind {
            WindowKind::Dynamic => Cow::Owned(format!("Dynamic · {}", self.encoder_tab.title())),
            _ => Cow::Borrowed(kind.title()),
        }
    }

    fn draw_window(&mut self, ui: &mut Ui, window: &Window, screen: Rect, cell: Vec2) {
        let title = self.window_title(window.kind);
        let footprint = Rect::from_min_size(
            screen.min
                + Vec2::new(
                    f32::from(window.rect.x) * cell.x,
                    f32::from(window.rect.y) * cell.y,
                ),
            Vec2::new(
                f32::from(window.rect.width) * cell.x,
                f32::from(window.rect.height) * cell.y,
            ),
        );
        let window_rect = footprint.shrink(2.0);
        if window_rect.width() < 8.0 || window_rect.height() < 8.0 {
            return;
        }

        let mut close = false;
        let mut drag_start = None;
        let mut resize_start = None;

        if is_pool_grid_window(window.kind) {
            let (grid_close, grid_drag, grid_resize) =
                self.draw_pool_grid_frame(ui, window, title.as_ref(), footprint);
            close = grid_close;
            drag_start = grid_drag;
            resize_start = grid_resize;
        } else {
            // The outline shows exactly which grid cells the window occupies; the
            // frame is inset inside it, so the claimed space stays readable.
            ui.painter().rect_stroke(
                footprint.shrink(1.0),
                egui::CornerRadius::same(3),
                Stroke::new(1.0_f32, WINDOW_OUTLINE),
                egui::StrokeKind::Inside,
            );

            let mut child = ui.new_child(UiBuilder::new().max_rect(window_rect));
            child.set_clip_rect(window_rect);

            egui::Frame::new()
                .fill(WINDOW)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(52, 59, 70)))
                .corner_radius(egui::CornerRadius::same(4))
                .inner_margin(Margin::same(4))
                .show(&mut child, |ui| {
                    ui.set_clip_rect(window_rect);
                    // The whole title bar is the drag handle; the close button is
                    // created afterwards, so it wins the corner hit test.
                    let header_rect =
                        Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 20.0));
                    ui.painter().rect_filled(
                        header_rect,
                        egui::CornerRadius::same(2),
                        WINDOW_HEADER,
                    );
                    let header = ui.interact(
                        header_rect,
                        ui.id().with(("window-drag", window.id.0)),
                        Sense::click_and_drag(),
                    );
                    if header.drag_started() {
                        drag_start = header.interact_pointer_pos();
                    }
                    ui.horizontal(|ui| {
                        // Reserve room for the close button first; a narrow window
                        // truncates a long title instead of pushing the × away.
                        let title_width = (ui.available_width() - 24.0).max(0.0);
                        ui.add_sized(
                            [title_width, 18.0],
                            egui::Label::new(
                                RichText::new(title.as_ref())
                                    .strong()
                                    .color(Color32::from_rgb(222, 226, 233)),
                            )
                            .truncate(),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .small_button(RichText::new("×").color(DANGER))
                                .on_hover_text("Close window")
                                .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    ui.separator();
                    // A faint body fill makes the used area of the window obvious
                    // on the dark canvas.
                    let body = ui.available_rect_before_wrap();
                    ui.painter().rect_filled(body, 2, PANE_FILL);
                    ui.push_id(window.id, |ui| {
                        self.window_body(window.id, window.kind, ui);
                    });

                    // The grip is created after the body so it wins hit testing in
                    // the lower-right corner.
                    let grip =
                        Rect::from_min_size(window_rect.max - Vec2::splat(14.0), Vec2::splat(14.0));
                    let response = ui.interact(
                        grip,
                        ui.id().with(("window-resize", window.id.0)),
                        Sense::drag(),
                    );
                    ui.painter().line_segment(
                        [
                            grip.right_bottom() - Vec2::new(2.0, 10.0),
                            grip.right_bottom() - Vec2::new(10.0, 2.0),
                        ],
                        Stroke::new(1.0_f32, MUTED),
                    );
                    if response.drag_started() {
                        resize_start = response.interact_pointer_pos();
                    }
                    ui.painter().rect_stroke(
                        grip,
                        0.0,
                        Stroke::new(0.5_f32, Color32::from_rgb(70, 78, 90)),
                        egui::StrokeKind::Inside,
                    );
                });
        }

        if let Some(pointer) = drag_start {
            self.drag = Some(DragState {
                id: window.id,
                start_pointer: pointer,
                start: window.rect,
            });
            self.resize = None;
        }
        if let Some(pointer) = resize_start {
            self.resize = Some(ResizeState {
                id: window.id,
                start_pointer: pointer,
                start: window.rect,
            });
            self.drag = None;
        }
        if close {
            self.model.remove_window(window.id);
            self.cameras.remove(&window.id);
            self.viewer_renders.remove(&window.id);
            self.encoders.remove(&window.id);
            // A closed pool window takes any open pool dialog with it.
            if is_pool_window(window.kind) {
                self.pool_ui.close();
            }
            if self.drag.is_some_and(|drag| drag.id == window.id) {
                self.drag = None;
            }
            if self.resize.is_some_and(|resize| resize.id == window.id) {
                self.resize = None;
            }
        }
    }

    fn apply_layout_gestures(&mut self, ctx: &egui::Context, cell: Vec2) {
        let pointer = ctx.pointer_interact_pos();
        let down = ctx.input(|input| input.pointer.primary_down());

        if let Some(drag) = self.drag {
            if let Some(pointer) = pointer {
                let dx = ((pointer.x - drag.start_pointer.x) / cell.x).round() as i32;
                let dy = ((pointer.y - drag.start_pointer.y) / cell.y).round() as i32;
                let max_x = i32::from(COLUMNS).saturating_sub(i32::from(drag.start.width));
                let max_y = i32::from(ROWS).saturating_sub(i32::from(drag.start.height));
                let x = (i32::from(drag.start.x) + dx).clamp(0, max_x.max(0)) as u16;
                let y = (i32::from(drag.start.y) + dy).clamp(0, max_y.max(0)) as u16;
                let _ = self.model.workspace.move_to(drag.id, x, y);
            }
            if !down {
                self.drag = None;
            }
        }

        if let Some(resize) = self.resize {
            if let Some(pointer) = pointer {
                let dx = ((pointer.x - resize.start_pointer.x) / cell.x).round() as i32;
                let dy = ((pointer.y - resize.start_pointer.y) / cell.y).round() as i32;
                let width = (i32::from(resize.start.width) + dx).max(1) as u16;
                let height = (i32::from(resize.start.height) + dy).max(1) as u16;
                let _ = self.model.workspace.resize(resize.id, width, height);
            }
            if !down {
                self.resize = None;
            }
        }
    }
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.keys(ctx);
        // Rebuild when the show changed, and at least every 250 ms so the DMX
        // sheet and status counters stay live. An open 3D Viewer needs a much
        // shorter floor so its beams follow playback.
        let has_viewer = self
            .model
            .workspace
            .windows()
            .iter()
            .any(|window| window.kind == WindowKind::ThreeD);
        let (full_floor, rig_floor) = if has_viewer {
            viewer_snapshot_floors(self.snapshot.listings.rig.len())
        } else {
            (SNAPSHOT_FLOOR, VIEW3D_SNAPSHOT_FLOOR)
        };
        let dirty = self.model.take_dirty();
        if dirty
            || self.app.revision() != self.snapshot.revision
            || self.last_snapshot.elapsed() >= full_floor
        {
            self.snapshot = self.app.snapshot();
            self.last_snapshot = Instant::now();
            self.last_rig_snapshot = Instant::now();
            if self.pending_fader.is_none() {
                self.sync_faders();
            }
        } else if has_viewer && self.last_rig_snapshot.elapsed() >= rig_floor {
            // A large rig: keep the frame's other panes as they are and refresh
            // only the stage the viewer paints.
            self.snapshot.listings.rig = self.app.rig_snapshot();
            self.last_rig_snapshot = Instant::now();
        }
        self.workspace_panel(ctx);
        self.input_dialog(ctx);
        self.pool_dialog(ctx);
        self.flush_fader(ctx);
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.app.stop();
    }
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = SCREEN;
    visuals.window_fill = WINDOW;
    visuals.faint_bg_color = WINDOW_HEADER;
    visuals.selection.bg_fill = Color32::from_rgb(55, 79, 98);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style
        .text_styles
        .insert(TextStyle::Body, FontId::monospace(13.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(13.0));
    style.spacing.item_spacing = Vec2::new(6.0, 4.0);
    ctx.set_style(style);
}

/// One grid cell's size in pixels.
fn cell_size(screen: Rect) -> Vec2 {
    Vec2::new(
        (screen.width() / f32::from(COLUMNS)).max(1.0),
        (screen.height() / f32::from(ROWS)).max(1.0),
    )
}

fn paint_empty_screen(ui: &Ui, screen: Rect) {
    ui.painter().text(
        screen.center() - Vec2::new(0.0, 12.0),
        Align2::CENTER_CENTER,
        "SCREEN 1 IS EMPTY",
        FontId::monospace(22.0),
        MUTED,
    );
    ui.painter().text(
        screen.center() + Vec2::new(0.0, 18.0),
        Align2::CENTER_CENTER,
        "Add windows to build a workspace",
        FontId::monospace(13.0),
        Color32::from_gray(110),
    );
}

/// Paint the cell edges as dots, so the lines show exactly where a window can
/// sit.
fn paint_grid(ui: &Ui, screen: Rect, cell: Vec2) {
    for column in 0..=COLUMNS {
        let x = screen.left() + f32::from(column) * cell.x;
        dotted_line(
            ui,
            Pos2::new(x, screen.top()),
            Pos2::new(x, screen.bottom()),
        );
    }
    for row in 0..=ROWS {
        let y = screen.top() + f32::from(row) * cell.y;
        dotted_line(
            ui,
            Pos2::new(screen.left(), y),
            Pos2::new(screen.right(), y),
        );
    }
}

/// A line of dots, spaced so it reads as a guide rather than a border.
fn dotted_line(ui: &Ui, from: Pos2, to: Pos2) {
    let delta = to - from;
    let length = delta.length();
    if length <= 0.0 {
        return;
    }
    let direction = delta / length;
    let mut distance = 0.0;
    while distance <= length {
        ui.painter()
            .circle_filled(from + direction * distance, 1.0, GRID_LINE);
        distance += 8.0;
    }
}

fn grid_cell(screen: Rect, cell: Vec2, pointer: Pos2) -> Option<(u16, u16)> {
    let x = ((pointer.x - screen.left()) / cell.x).floor();
    let y = ((pointer.y - screen.top()) / cell.y).floor();
    if x < 0.0 || y < 0.0 || x >= f32::from(COLUMNS) || y >= f32::from(ROWS) {
        return None;
    }
    Some((x as u16, y as u16))
}

/// How often a full snapshot and a rig-only snapshot are due while a 3D Viewer
/// is open. A small rig takes both at the viewer rate; from the large-rig limit
/// upward the full snapshot stays at the normal 250 ms and only the rig is
/// refreshed quickly; each further block of fixtures stretches both floors
/// because the rig read itself grows with the patch.
fn viewer_snapshot_floors(rig: usize) -> (Duration, Duration) {
    if rig <= VIEW3D_FULL_RIG_LIMIT {
        return (VIEW3D_SNAPSHOT_FLOOR, VIEW3D_SNAPSHOT_FLOOR);
    }
    let blocks = rig.div_ceil(VIEW3D_LARGE_RIG).max(1) as u32;
    (SNAPSHOT_FLOOR * blocks, VIEW3D_SNAPSHOT_FLOOR * blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn millis(duration: Duration) -> u128 {
        duration.as_millis()
    }

    #[test]
    fn the_viewer_refreshes_a_small_rig_at_the_viewer_rate() {
        assert_eq!(
            viewer_snapshot_floors(0),
            (VIEW3D_SNAPSHOT_FLOOR, VIEW3D_SNAPSHOT_FLOOR)
        );
        assert_eq!(
            viewer_snapshot_floors(64),
            (VIEW3D_SNAPSHOT_FLOOR, VIEW3D_SNAPSHOT_FLOOR)
        );
    }

    #[test]
    fn a_large_rig_keeps_the_full_snapshot_slow_and_stretches_with_the_patch() {
        assert_eq!(millis(viewer_snapshot_floors(65).0), 250);
        assert_eq!(millis(viewer_snapshot_floors(65).1), 50);
        assert_eq!(millis(viewer_snapshot_floors(500).0), 250);
        assert_eq!(millis(viewer_snapshot_floors(500).1), 50);
        assert_eq!(millis(viewer_snapshot_floors(1_024).0), 500);
        assert_eq!(millis(viewer_snapshot_floors(1_024).1), 100);
        assert_eq!(millis(viewer_snapshot_floors(4_096).0), 2_000);
        assert_eq!(millis(viewer_snapshot_floors(4_096).1), 400);
    }

    #[test]
    fn the_rig_floor_always_leaves_room_for_the_measured_build() {
        // 44 ms at 4 096 fixtures is the release measurement; the floor is 400.
        for rig in [64, 65, 500, 1_024, 2_048, 4_096] {
            let rig_ms = 5.2 / 500.0 * rig as f64;
            assert!(
                millis(viewer_snapshot_floors(rig).1) as f64 > rig_ms * 4.0,
                "{rig} fixtures: {rig_ms:.1} ms build against {:?}",
                viewer_snapshot_floors(rig).1
            );
        }
    }

    #[test]
    fn every_pane_draws_at_its_minimum_size() {
        use std::path::Path;

        use eframe::egui::{Context, RawInput};
        use openlight_app::{App, AppOptions, JournalChoice};

        let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/fixtures");
        let app = App::load(AppOptions {
            library: Some(library),
            start_runtime: false,
            journal: JournalChoice::Off,
            ..AppOptions::default()
        })
        .expect("the bundled library loads");
        let ctx = Context::default();
        let mut desktop = Desktop::for_test(app);
        for size in [Vec2::new(960.0, 600.0), Vec2::new(1440.0, 900.0)] {
            for kind in WindowKind::ALL {
                desktop.model.workspace.clear();
                let id = desktop
                    .model
                    .add_window_at(kind, Some((0, 0)))
                    .expect("the minimum window fits the screen");
                let (width, height) = kind.min_size();
                assert!(
                    desktop.model.workspace.resize(id, width, height),
                    "{kind:?} resizes to its minimum"
                );
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..RawInput::default()
                };
                let _ = ctx.run(input, |ctx| {
                    desktop.workspace_panel(ctx);
                });
            }
        }
    }
}
