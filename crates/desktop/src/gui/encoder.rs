//! The Encoder Bar pane: feature tabs over four encoder display boxes.
//!
//! The bar is drawn only inside its own pane. `encoder_layout` turns the pane
//! rectangle into eight tab rectangles and four box rectangles every frame, so
//! a resize or a move reflows the whole bar with no cached pixel position.
//! Each active box turns a wheel scroll or a drag into one existing
//! `At <attribute> <percent>` command through the model; unused boxes stay
//! greyed.

use eframe::egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, PointerButton, Rect,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};
use openlight_desktop::encoder::{
    encoder_slots, step_command, EncoderParameter, EncoderTab, ENCODER_COUNT,
};
use openlight_desktop::workspace::WindowId;

use super::{Desktop, ACCENT, PANE_FILL, WINDOW_HEADER};

const BOX_BG: Color32 = Color32::from_rgb(29, 34, 42);
const BOX_BG_HOVER: Color32 = Color32::from_rgb(33, 39, 49);
const BOX_BG_OFF: Color32 = Color32::from_rgb(21, 24, 30);
const BOX_BORDER: Color32 = Color32::from_rgb(64, 73, 87);
const BOX_BORDER_OFF: Color32 = Color32::from_rgb(38, 43, 52);
const LABEL_TEXT: Color32 = Color32::from_rgb(194, 202, 214);
const VALUE_TEXT: Color32 = Color32::from_rgb(238, 240, 244);
const OFF_TEXT: Color32 = Color32::from_rgb(68, 75, 87);
const HINT_TEXT: Color32 = Color32::from_rgb(122, 130, 144);
const TAB_ACTIVE_BG: Color32 = Color32::from_rgb(18, 22, 28);
const TAB_HOVER_BG: Color32 = Color32::from_rgb(40, 46, 56);
const TAB_TEXT: Color32 = Color32::from_gray(186);
const TAB_HOVER_TEXT: Color32 = Color32::from_gray(225);

/// One mouse-wheel notch in egui points. Fractional trackpad deltas accumulate
/// in `EncoderScroll` until they make a whole step.
const SCROLL_POINTS_PER_STEP: f32 = 50.0;
/// Pixels of drag that turn one wheel step.
const DRAG_POINTS_PER_STEP: f32 = 18.0;

/// Gesture state for one Encoder Bar window. The selected tab is desk state
/// shared with the Dynamic preset pool; this holds only the wheel gesture
/// state. Session-only, like a 3D Viewer camera: closing the window discards
/// it.
#[derive(Debug, Default)]
pub(super) struct EncoderBarState {
    drag: Option<EncoderDrag>,
    scroll: EncoderScroll,
}

impl EncoderBarState {
    fn reset_wheel(&mut self) {
        self.drag = None;
        self.scroll = EncoderScroll::default();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragAxis {
    Horizontal,
    Vertical,
}

impl DragAxis {
    /// Lock to the dominant direction of the drag once it is clear, so a
    /// slightly diagonal gesture cannot flip between increasing and decreasing.
    fn lock(delta: Vec2) -> Option<Self> {
        if delta.length_sq() < 1e-6 {
            None
        } else if delta.x.abs() >= delta.y.abs() {
            Some(Self::Horizontal)
        } else {
            Some(Self::Vertical)
        }
    }

    /// Right or up turns the wheel up; left or down turns it down.
    fn turn(self, delta: Vec2) -> f32 {
        match self {
            Self::Horizontal => delta.x,
            Self::Vertical => -delta.y,
        }
    }
}

#[derive(Debug)]
struct EncoderDrag {
    slot: usize,
    key: String,
    tab: EncoderTab,
    last: eframe::egui::Pos2,
    accum: f32,
    axis: Option<DragAxis>,
    pending: Vec2,
}

/// Fractional scroll remainder for the wheel under the pointer. It resets when
/// the pointer leaves, the tab changes, or the parameter changes.
#[derive(Debug, Default)]
struct EncoderScroll {
    slot: Option<usize>,
    key: String,
    tab: EncoderTab,
    accum: f32,
}

impl EncoderScroll {
    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Rectangles of one Encoder Bar frame, in screen points inside the pane.
#[derive(Debug, Clone, PartialEq)]
struct EncoderLayout {
    tabs: [Rect; 8],
    boxes: [Rect; ENCODER_COUNT],
}

/// Reflow the tab strip and the four display boxes to fill `body` exactly.
fn encoder_layout(body: Rect) -> EncoderLayout {
    let pad = (body.width().min(body.height()) * 0.015).clamp(1.0, 4.0);
    let shrunk = body.shrink(pad);
    let area = if shrunk.width() <= 0.0 || shrunk.height() <= 0.0 {
        Rect::from_min_size(body.min, Vec2::ZERO)
    } else {
        shrunk
    };

    let tab_height = (area.height() * 0.20)
        .clamp(16.0, 28.0)
        .min(area.height() * 0.45);
    let tab_gap = 2.0_f32.min(area.width() * 0.01);
    let tab_count = EncoderTab::ALL.len();
    let tab_width = ((area.width() - tab_gap * (tab_count - 1) as f32) / tab_count as f32).max(0.0);
    let tabs = std::array::from_fn(|index| {
        let x = area.left() + index as f32 * (tab_width + tab_gap);
        let width = if index + 1 == tab_count {
            (area.right() - x).max(0.0)
        } else {
            tab_width
        };
        Rect::from_min_size(pos2(x, area.top()), vec2(width, tab_height))
    });

    let tab_to_box_gap = (area.height() * 0.035).clamp(2.0, 8.0);
    let boxes_top = (area.top() + tab_height + tab_to_box_gap).min(area.bottom());
    let boxes_height = (area.bottom() - boxes_top).max(0.0);
    let box_gap = (area.width() * 0.008)
        .clamp(2.0, 8.0)
        .min(area.width() * 0.05);
    let box_width =
        ((area.width() - box_gap * (ENCODER_COUNT - 1) as f32) / ENCODER_COUNT as f32).max(0.0);
    let boxes = std::array::from_fn(|index| {
        let x = area.left() + index as f32 * (box_width + box_gap);
        let width = if index + 1 == ENCODER_COUNT {
            (area.right() - x).max(0.0)
        } else {
            box_width
        };
        Rect::from_min_size(pos2(x, boxes_top), vec2(width, boxes_height))
    });

    EncoderLayout { tabs, boxes }
}

/// Split one display box into its label, wheel and value areas. Returns `None`
/// when the box is too small to draw anything readable.
struct BoxParts {
    label: Rect,
    wheel: Rect,
    value: Rect,
}

fn box_parts(rect: Rect) -> Option<BoxParts> {
    if rect.width() < 12.0 || rect.height() < 12.0 {
        return None;
    }
    let pad = (rect.width().min(rect.height()) * 0.07).clamp(3.0, 10.0);
    let inner = rect.shrink(pad);
    if inner.width() <= 4.0 || inner.height() <= 4.0 {
        return None;
    }
    let label_height = (inner.height() * 0.23)
        .clamp(11.0, 22.0)
        .min(inner.height() * 0.35);
    let label = Rect::from_min_size(inner.min, vec2(inner.width(), label_height));
    let body_top = label.bottom() + (inner.height() * 0.02).clamp(1.0, 4.0);
    let body = Rect::from_min_max(pos2(inner.left(), body_top), inner.max);
    if body.width() <= 4.0 || body.height() <= 4.0 {
        return None;
    }
    let wheel_column = inner.width() * 0.46;
    let wheel_size = (inner.width() * 0.42).min(body.height() * 0.92).max(4.0);
    let wheel = Rect::from_center_size(
        pos2(inner.left() + wheel_column * 0.5, body.center().y),
        Vec2::splat(wheel_size),
    );
    let value_left = inner.left() + wheel_column + (inner.width() * 0.02).clamp(2.0, 6.0);
    let value = Rect::from_min_max(
        pos2(value_left, body.top()),
        pos2(inner.right(), body.bottom()),
    );
    if value.width() <= 2.0 {
        return None;
    }
    Some(BoxParts {
        label,
        wheel,
        value,
    })
}

/// Turn a wheel delta into whole steps and a fractional remainder.
fn scroll_steps(accum: f32, delta: f32) -> (i32, f32) {
    let total = accum + delta;
    let steps = (total / SCROLL_POINTS_PER_STEP).trunc() as i32;
    (steps, total - steps as f32 * SCROLL_POINTS_PER_STEP)
}

impl Desktop {
    /// Draw one Encoder Bar tile and apply any gesture it receives.
    pub(super) fn encoder_bar_pane(&mut self, id: WindowId, ui: &mut Ui) {
        let rect = ui.available_rect_before_wrap();
        if rect.width() < 2.0 || rect.height() < 2.0 {
            return;
        }
        let layout = encoder_layout(rect);
        let mut pending_command: Option<String> = None;
        let mut open_input: Option<(EncoderParameter, &'static str)> = None;

        let mut new_tab = None;
        {
            let state = self.encoders.entry(id).or_default();
            let mut tab = self.encoder_tab;

            let mut hovered_tab = None;
            let mut clicked_tab = None;
            for (index, tab) in EncoderTab::ALL.iter().enumerate() {
                let tab_rect = layout.tabs[index];
                if tab_rect.width() < 1.0 || tab_rect.height() < 1.0 {
                    continue;
                }
                let response = ui.interact(
                    tab_rect,
                    ui.id().with(("encoder-tab", index)),
                    Sense::click(),
                );
                if response.hovered() {
                    hovered_tab = Some(index);
                }
                if response.clicked() {
                    clicked_tab = Some(*tab);
                }
                let _ = response.on_hover_cursor(CursorIcon::PointingHand);
            }
            if let Some(clicked) = clicked_tab {
                if tab != clicked {
                    tab = clicked;
                    new_tab = Some(clicked);
                    state.reset_wheel();
                }
            }

            let slots = encoder_slots(
                &self.snapshot.listings.sheet_table,
                &self.snapshot.desk.selection,
                tab,
            );
            if state.drag.as_ref().is_some_and(|drag| {
                drag.tab != tab
                    || slots
                        .get(drag.slot)
                        .and_then(Option::as_ref)
                        .is_none_or(|param| param.key != drag.key)
            }) {
                state.drag = None;
            }

            let primary_down = ui.input(|input| input.pointer.primary_down());
            let pointer = ui.input(|input| input.pointer.interact_pos());
            let scroll_y = ui.input(|input| input.raw_scroll_delta.y);
            let selection_empty = self.snapshot.desk.selection.is_empty();

            let mut hovered_slot = None;
            let mut dragging_slot = None;
            for index in 0..ENCODER_COUNT {
                let box_rect = layout.boxes[index];
                if box_rect.width() < 2.0 || box_rect.height() < 2.0 {
                    continue;
                }
                let response = ui.interact(
                    box_rect,
                    ui.id().with(("encoder-box", index)),
                    Sense::click_and_drag(),
                );
                let Some(param) = slots[index].as_ref() else {
                    if response.hovered() {
                        let hint = empty_hint(tab, selection_empty);
                        let _ = response.on_hover_text(hint);
                    }
                    continue;
                };
                if response.hovered() {
                    hovered_slot = Some(index);
                }
                if response.secondary_clicked() {
                    open_input = Some((param.clone(), tab.pool()));
                }

                if response.drag_started() && primary_down {
                    if let Some(origin) = pointer {
                        state.drag = Some(EncoderDrag {
                            slot: index,
                            key: param.key.clone(),
                            tab,
                            last: origin,
                            accum: 0.0,
                            axis: None,
                            pending: Vec2::ZERO,
                        });
                        state.scroll.reset();
                    }
                }
                if response.dragged_by(PointerButton::Primary) {
                    if let Some(drag) = state.drag.as_mut().filter(|drag| {
                        drag.slot == index && drag.key == param.key && drag.tab == tab
                    }) {
                        dragging_slot = Some(index);
                        if let Some(current) = pointer {
                            let delta = current - drag.last;
                            drag.last = current;
                            if let Some(axis) = drag.axis {
                                drag.accum += axis.turn(delta);
                            } else {
                                // Wait for a couple of pixels of movement, then
                                // lock the axis for the rest of this drag.
                                drag.pending += delta;
                                if drag.pending.length() >= 2.0 {
                                    let axis = DragAxis::lock(drag.pending)
                                        .expect("pending movement is non-zero");
                                    drag.axis = Some(axis);
                                    drag.accum += axis.turn(drag.pending);
                                    drag.pending = Vec2::ZERO;
                                }
                            }
                            let steps = (drag.accum / DRAG_POINTS_PER_STEP).trunc() as i32;
                            if steps != 0 {
                                drag.accum -= steps as f32 * DRAG_POINTS_PER_STEP;
                                if let Some(command) = step_command(param, steps) {
                                    pending_command = Some(command);
                                }
                            }
                        }
                    }
                }
                if dragging_slot == Some(index) {
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                } else if response.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::Grab);
                }
                let _ = response.on_hover_text(format!(
                    "{} - scroll or drag to adjust; right-click to type a value",
                    param.label
                ));
            }
            if !primary_down {
                state.drag = None;
            }

            // The mouse wheel turns the active box under the pointer. A drag
            // owns the wheel while it lasts, and a leftover fraction resets
            // when the pointer moves on.
            let scroll_target =
                hovered_slot.filter(|index| state.drag.is_none() && slots[*index].is_some());
            match scroll_target {
                Some(index) => {
                    let param = slots[index].as_ref().expect("an active slot");
                    if state.scroll.slot != Some(index)
                        || state.scroll.key != param.key
                        || state.scroll.tab != tab
                    {
                        state.scroll.slot = Some(index);
                        state.scroll.key = param.key.clone();
                        state.scroll.tab = tab;
                        state.scroll.accum = 0.0;
                    }
                    if scroll_y != 0.0 {
                        let (steps, remainder) = scroll_steps(state.scroll.accum, scroll_y);
                        state.scroll.accum = remainder;
                        if steps != 0 {
                            if let Some(command) = step_command(param, steps) {
                                pending_command = Some(command);
                            }
                        }
                    }
                }
                None => {
                    if state.scroll.slot.is_some() || state.scroll.accum != 0.0 {
                        state.scroll.reset();
                    }
                }
            }

            let painter = ui.painter().with_clip_rect(rect);
            paint_encoder_bar(
                &painter,
                rect,
                &layout,
                tab,
                &slots,
                hovered_tab,
                hovered_slot,
                dragging_slot,
                selection_empty,
            );
        }

        if let Some(tab) = new_tab {
            self.encoder_tab = tab;
        }
        if let Some(command) = pending_command {
            let _ = self.model.run(&self.app, &command);
        }
        if let Some((param, pool)) = open_input {
            self.open_attribute_input(&param, pool);
        }
    }
}

/// The message a greyed bar shows when no slot can be adjusted.
fn empty_hint(tab: EncoderTab, selection_empty: bool) -> String {
    if selection_empty {
        "Select fixtures to adjust".to_string()
    } else {
        format!("No {} parameter on the selection", tab.title())
    }
}

/// Paint the whole bar inside `body`: tabs on top, four encoder boxes below.
#[allow(clippy::too_many_arguments)]
fn paint_encoder_bar(
    painter: &Painter,
    body: Rect,
    layout: &EncoderLayout,
    tab: EncoderTab,
    slots: &[Option<EncoderParameter>; ENCODER_COUNT],
    hovered_tab: Option<usize>,
    hovered_slot: Option<usize>,
    dragging_slot: Option<usize>,
    selection_empty: bool,
) {
    painter.rect_filled(body, 0.0, PANE_FILL);
    paint_tabs(painter, layout, tab, hovered_tab);

    for (index, box_rect) in layout.boxes.iter().enumerate() {
        paint_encoder_box(
            painter,
            *box_rect,
            slots[index].as_ref(),
            hovered_slot == Some(index),
            dragging_slot == Some(index),
        );
    }

    if slots.iter().all(Option::is_none) && layout.boxes[0].width() > 4.0 {
        let all = Rect::from_min_max(layout.boxes[0].min, layout.boxes[ENCODER_COUNT - 1].max);
        let hint = empty_hint(tab, selection_empty);
        let font_size = (all.height() * 0.13).clamp(8.0, 12.5);
        let clipped = painter.with_clip_rect(all);
        clipped.text(
            all.center(),
            Align2::CENTER_CENTER,
            hint,
            FontId::monospace(font_size),
            HINT_TEXT,
        );
    }
}

fn paint_tabs(
    painter: &Painter,
    layout: &EncoderLayout,
    active: EncoderTab,
    hovered: Option<usize>,
) {
    let longest = EncoderTab::ALL
        .iter()
        .map(|tab| tab.title().chars().count())
        .max()
        .unwrap_or(1) as f32;
    for (index, tab) in EncoderTab::ALL.iter().enumerate() {
        let rect = layout.tabs[index];
        if rect.width() < 1.0 || rect.height() < 1.0 {
            continue;
        }
        let selected = *tab == active;
        let is_hovered = hovered == Some(index);
        let fill = if selected {
            TAB_ACTIVE_BG
        } else if is_hovered {
            TAB_HOVER_BG
        } else {
            WINDOW_HEADER
        };
        painter.rect_filled(rect, CornerRadius::same(2), fill);
        if selected {
            painter.rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(1.0_f32, Color32::from_rgb(88, 76, 52)),
                StrokeKind::Inside,
            );
        }
        let font_size = (rect.width() / (longest * 0.68))
            .min(rect.height() * 0.54)
            .clamp(6.5, 12.0);
        let colour = if selected {
            ACCENT
        } else if is_hovered {
            TAB_HOVER_TEXT
        } else {
            TAB_TEXT
        };
        let text_rect = Rect::from_min_max(
            pos2(rect.left() + 1.0, rect.top()),
            pos2((rect.right() - 1.0).max(rect.left() + 1.0), rect.bottom()),
        );
        painter.with_clip_rect(text_rect).text(
            rect.center(),
            Align2::CENTER_CENTER,
            tab.title(),
            FontId::monospace(font_size),
            colour,
        );
        if selected {
            let inset = (rect.width() * 0.06).clamp(1.0, 5.0);
            let bar = Rect::from_min_size(
                pos2(rect.left() + inset, rect.bottom() - 2.0),
                vec2((rect.width() - inset * 2.0).max(0.0), 2.0),
            );
            painter.rect_filled(bar, 0.0, ACCENT);
        }
    }
}

fn paint_encoder_box(
    painter: &Painter,
    rect: Rect,
    slot: Option<&EncoderParameter>,
    hovered: bool,
    dragging: bool,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let active = slot.is_some();
    let clipped = painter.with_clip_rect(rect);
    let fill = if !active {
        BOX_BG_OFF
    } else if hovered || dragging {
        BOX_BG_HOVER
    } else {
        BOX_BG
    };
    let border = if !active {
        BOX_BORDER_OFF
    } else if hovered || dragging {
        ACCENT
    } else {
        BOX_BORDER
    };
    let corner = CornerRadius::same(3);
    clipped.rect_filled(rect, corner, fill);
    clipped.rect_stroke(
        rect,
        corner,
        Stroke::new(
            if active && (hovered || dragging) {
                1.5_f32
            } else {
                1.0_f32
            },
            border,
        ),
        StrokeKind::Inside,
    );

    let Some(parts) = box_parts(rect) else {
        return;
    };
    match slot {
        Some(param) => {
            let label_chars = param.label.chars().count().max(1) as f32;
            let label_size = (parts.label.height() * 0.68)
                .min(parts.label.width() / (label_chars * 0.68))
                .clamp(7.0, 12.5);
            clipped.with_clip_rect(parts.label).text(
                pos2(parts.label.left(), parts.label.center().y),
                Align2::LEFT_CENTER,
                &param.label,
                FontId::monospace(label_size),
                LABEL_TEXT,
            );

            paint_wheel(
                &clipped,
                parts.wheel,
                param.knob_fraction(),
                true,
                hovered || dragging,
            );

            let value_chars = param.value.chars().count().max(1) as f32;
            let value_size = (parts.value.height() * 0.55)
                .min(parts.value.width() / (value_chars * 0.68))
                .clamp(7.0, 26.0);
            clipped.with_clip_rect(parts.value).text(
                parts.value.center(),
                Align2::CENTER_CENTER,
                &param.value,
                FontId::monospace(value_size),
                VALUE_TEXT,
            );
        }
        None => {
            paint_wheel(&clipped, parts.wheel, 0.5, false, false);
            let value_size = (parts.value.height() * 0.45)
                .min(parts.value.width() / (0.68 * 2.0))
                .clamp(7.0, 18.0);
            clipped.with_clip_rect(parts.value).text(
                parts.value.center(),
                Align2::CENTER_CENTER,
                "-",
                FontId::monospace(value_size),
                OFF_TEXT,
            );
        }
    }
}

/// Paint one virtual wheel. `fraction` runs 0..=1 from the lower-left to the
/// lower-right of the dial, with 0.5 straight up.
fn paint_wheel(painter: &Painter, rect: Rect, fraction: f32, active: bool, hovered: bool) {
    let radius = rect.width().min(rect.height()) / 2.0;
    if radius < 3.0 {
        return;
    }
    let center = rect.center();
    let (face, rim, tick, pointer, hub) = if active {
        (
            Color32::from_rgb(35, 41, 51),
            if hovered {
                ACCENT
            } else {
                Color32::from_rgb(108, 119, 136)
            },
            Color32::from_rgb(83, 94, 110),
            Color32::from_rgb(238, 240, 244),
            Color32::from_rgb(59, 68, 82),
        )
    } else {
        (
            Color32::from_rgb(24, 28, 35),
            Color32::from_rgb(46, 52, 62),
            Color32::from_rgb(39, 44, 53),
            Color32::from_rgb(62, 69, 81),
            Color32::from_rgb(34, 39, 47),
        )
    };

    painter.circle_filled(center, radius, face);
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(if active && hovered { 1.6_f32 } else { 1.0_f32 }, rim),
    );

    for index in 0..12 {
        let angle = std::f32::consts::TAU * index as f32 / 12.0;
        let direction = Vec2::new(angle.sin(), -angle.cos());
        painter.line_segment(
            [
                center + direction * (radius * 0.80),
                center + direction * (radius * 0.93),
            ],
            Stroke::new(1.0_f32, tick),
        );
    }

    let sweep = (-135.0 + fraction.clamp(0.0, 1.0) * 270.0).to_radians();
    let direction = Vec2::new(sweep.sin(), -sweep.cos());
    painter.line_segment(
        [
            center + direction * (radius * 0.28),
            center + direction * (radius * 0.64),
        ],
        Stroke::new((radius * 0.11).clamp(1.5, 3.0), pointer),
    );
    painter.circle_filled(center, (radius * 0.16).max(1.5), hub);
    painter.circle_filled(
        center + direction * (radius * 0.78),
        (radius * 0.10).clamp(1.5, 4.0),
        pointer,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{
        CentralPanel, Context, Event, Frame, LayerId, Modifiers, MouseWheelUnit, Pos2, RawInput,
        UiBuilder,
    };
    use openlight_app::{App, AppOptions, JournalChoice};
    use std::path::Path;

    fn sample_slot(key: &str, label: &str, value: &str, level: f64) -> EncoderParameter {
        EncoderParameter {
            key: key.into(),
            label: label.into(),
            value: value.into(),
            level,
            sets: Vec::new(),
            current_set: None,
        }
    }

    #[test]
    fn the_layout_fits_the_pane_at_any_place_and_size() {
        for (x, y, width, height) in [
            (0.0, 0.0, 308.0, 112.0),
            (640.0, 130.0, 468.0, 112.0),
            (100.0, 50.0, 640.0, 187.0),
            (12.0, 300.0, 940.0, 300.0),
        ] {
            let body = Rect::from_min_size(pos2(x, y), vec2(width, height));
            let layout = encoder_layout(body);
            for tab in &layout.tabs {
                assert!(body.contains_rect(*tab), "tab outside {body:?}: {tab:?}");
                assert!(tab.width() > 0.0 && tab.height() > 0.0);
            }
            for box_rect in &layout.boxes {
                assert!(
                    body.contains_rect(*box_rect),
                    "box outside {body:?}: {box_rect:?}"
                );
                assert!(box_rect.width() > 0.0 && box_rect.height() > 0.0);
            }
            for pair in layout.tabs.windows(2) {
                assert!(pair[0].right() <= pair[1].left(), "tabs overlap");
            }
            for pair in layout.boxes.windows(2) {
                assert!(pair[0].right() <= pair[1].left(), "boxes overlap");
            }
            for tab in &layout.tabs {
                for box_rect in &layout.boxes {
                    assert!(!tab.intersects(*box_rect), "tab overlaps a box");
                }
            }
            let first = layout.boxes[0].width();
            for box_rect in &layout.boxes {
                assert!(
                    (box_rect.width() - first).abs() < 0.01,
                    "boxes must share one width"
                );
            }
            assert_eq!(EncoderTab::default(), EncoderTab::Dimmer);
        }
    }

    #[test]
    fn scroll_and_drag_turn_into_whole_wheel_steps() {
        assert_eq!(scroll_steps(0.0, 50.0), (1, 0.0));
        assert_eq!(scroll_steps(0.0, 25.0), (0, 25.0));
        assert_eq!(scroll_steps(25.0, 25.0), (1, 0.0));
        assert_eq!(scroll_steps(0.0, -50.0), (-1, 0.0));
        assert_eq!(scroll_steps(0.0, -25.0), (0, -25.0));
        assert_eq!(scroll_steps(-25.0, -25.0), (-1, 0.0));

        assert_eq!(DragAxis::lock(vec2(0.0, 0.0)), None);
        let horizontal = DragAxis::lock(vec2(10.0, 2.0)).unwrap();
        assert_eq!(horizontal, DragAxis::Horizontal, "right locks horizontal");
        assert_eq!(horizontal.turn(vec2(10.0, 2.0)), 10.0, "right turns up");
        assert_eq!(horizontal.turn(vec2(-10.0, 2.0)), -10.0, "left turns down");
        assert_eq!(
            horizontal.turn(vec2(5.0, 40.0)),
            5.0,
            "a locked horizontal drag ignores vertical jitter"
        );
        let vertical = DragAxis::lock(vec2(1.0, -10.0)).unwrap();
        assert_eq!(vertical, DragAxis::Vertical, "up locks vertical");
        assert_eq!(vertical.turn(vec2(1.0, -10.0)), 10.0, "up turns up");
        assert_eq!(vertical.turn(vec2(-1.0, 10.0)), -10.0, "down turns down");
        assert_eq!(
            vertical.turn(vec2(40.0, 5.0)),
            -5.0,
            "a locked vertical drag ignores horizontal jitter"
        );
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
    fn tab_clicks_and_wheel_scroll_steer_the_real_pane() {
        let app = app_with_library();
        app.execute(r#"Patch Fixture 1 At 1.001 Type "Generic Moving Wash" Mode "12ch""#)
            .unwrap();
        app.execute("Fixture 1").unwrap();
        let mut desktop = super::super::Desktop::for_test(app);
        let ctx = Context::default();
        let id = WindowId(1);
        let pane = Rect::from_min_size(pos2(100.0, 100.0), vec2(640.0, 200.0));
        let layout = encoder_layout(pane);

        let run = |events: Vec<Event>, desktop: &mut Desktop| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.scope_builder(UiBuilder::new().max_rect(pane), |ui| {
                        desktop.encoder_bar_pane(id, ui);
                    });
                });
            });
        };
        let button = |pos: Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };

        // Hover, press and release the Position tab like a pointer would.
        let position = layout.tabs[1].center();
        run(vec![Event::PointerMoved(position)], &mut desktop);
        run(vec![button(position, true)], &mut desktop);
        run(vec![button(position, false)], &mut desktop);
        assert_eq!(
            desktop.encoder_tab,
            EncoderTab::Position,
            "the tab click selects Position for the desk"
        );

        // Hover the Pan box and scroll one notch up; the engine must receive
        // the existing At command and the next snapshot must show 51% (5.4°).
        let pan = layout.boxes[0].center();
        run(vec![Event::PointerMoved(pan)], &mut desktop);
        run(
            vec![Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 50.0),
                modifiers: Modifiers::default(),
            }],
            &mut desktop,
        );
        assert_eq!(desktop.model.last_echo(), Some("At Pan 51"));
        let snapshot = desktop.app.snapshot();
        let slots = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Position,
        );
        let pan = slots[0].as_ref().expect("Pan stays on the first encoder");
        assert_eq!(pan.value, "5.4°");
        assert!((pan.level - 0.51).abs() < 1e-9);

        // Drag the wheel right through two pointer moves; one 18 px step
        // sends the next command, and the release ends the gesture.
        desktop.snapshot = desktop.app.snapshot();
        let pan = layout.boxes[0].center();
        run(vec![Event::PointerMoved(pan)], &mut desktop);
        run(vec![button(pan, true)], &mut desktop);
        run(
            vec![Event::PointerMoved(pan + vec2(20.0, 0.0))],
            &mut desktop,
        );
        run(
            vec![Event::PointerMoved(pan + vec2(40.0, 0.0))],
            &mut desktop,
        );
        run(vec![button(pan + vec2(40.0, 0.0), false)], &mut desktop);
        assert_eq!(desktop.model.last_echo(), Some("At Pan 52"));
        let snapshot = desktop.app.snapshot();
        let slots = encoder_slots(
            &snapshot.listings.sheet_table,
            &snapshot.desk.selection,
            EncoderTab::Position,
        );
        let pan = slots[0].as_ref().expect("Pan stays on the first encoder");
        assert_eq!(pan.value, "10.8°");
        assert!((pan.level - 0.52).abs() < 1e-9);
        assert!(
            desktop.encoders.get(&id).unwrap().drag.is_none(),
            "releasing the button ends the drag"
        );
    }

    #[test]
    fn right_click_on_an_encoder_box_opens_the_shared_input_with_the_pool_presets() {
        use openlight_desktop::input::{applicable_presets, InputEdit, InputTarget};

        let app = app_with_library();
        app.execute(r#"Patch Fixture 1 At 1.001 Type "Generic Moving Wash" Mode "12ch""#)
            .unwrap();
        app.execute("Fixture 1").unwrap();
        app.execute("Fixture 1 At Pan 50").unwrap();
        app.execute(r#"Store Preset Position 1 "Center""#).unwrap();
        app.execute("Fixture 1 At Pan 60").unwrap();
        let mut desktop = super::super::Desktop::for_test(app);
        desktop.snapshot = desktop.app.snapshot();
        let ctx = Context::default();
        let id = WindowId(1);
        let pane = Rect::from_min_size(pos2(100.0, 100.0), vec2(640.0, 200.0));
        let layout = encoder_layout(pane);
        let run = |events: Vec<Event>, desktop: &mut Desktop| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.scope_builder(UiBuilder::new().max_rect(pane), |ui| {
                        desktop.encoder_bar_pane(id, ui);
                    });
                });
            });
        };
        let primary = |pos: Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        let secondary = |pos: Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::default(),
        };

        // Switch to the Position tab, then right-click the Pan box.
        let position = layout.tabs[1].center();
        run(vec![Event::PointerMoved(position)], &mut desktop);
        run(vec![primary(position, true)], &mut desktop);
        run(vec![primary(position, false)], &mut desktop);
        let pan = layout.boxes[0].center();
        run(vec![Event::PointerMoved(pan)], &mut desktop);
        run(vec![secondary(pan, true)], &mut desktop);
        run(vec![secondary(pan, false)], &mut desktop);

        let dialog = desktop
            .input
            .as_ref()
            .expect("right-clicking an encoder box opens the dialog");
        assert_eq!(
            dialog.target(),
            InputTarget::Attribute {
                key: "Pan".into(),
                pool: "Position".into()
            }
        );
        assert_eq!(dialog.text(), "60");
        assert_eq!(dialog.value.title, "[Absolute] Edit 'Pan' [0 .. 100]");
        assert_eq!(dialog.value.pool.as_deref(), Some("Position"));
        let presets: Vec<u16> = applicable_presets(
            &desktop.snapshot.listings.pools,
            dialog.value.pool.as_deref(),
        )
        .iter()
        .map(|row| row.number)
        .collect();
        assert_eq!(presets, vec![1]);

        desktop
            .input
            .as_mut()
            .unwrap()
            .value
            .apply(InputEdit::Preset(1));
        let command = desktop.input.as_ref().unwrap().value.command().unwrap();
        assert_eq!(command, "At Preset Position 1");
        desktop.model.run(&desktop.app, &command).unwrap();
        let snapshot = desktop.app.snapshot();
        let pan = snapshot.listings.sheet[0]
            .cells
            .iter()
            .find(|cell| cell.key == "Pan")
            .expect("the wash has a pan cell");
        assert!(
            (pan.value.base_level - 0.5).abs() < 1e-9,
            "the Position preset puts Pan back to 50%: {}",
            pan.value.base_text
        );
        assert_eq!(pan.value.base_text, "0°", "50% of the pan range is 0°");
    }

    #[test]
    fn a_tile_paints_its_encoders_inside_itself() {
        let rect = Rect::from_min_size(pos2(640.0, 130.0), vec2(640.0, 190.0));
        let slots = [
            Some(sample_slot("Pan", "Pan", "0°", 0.5)),
            Some(sample_slot("Tilt", "Tilt", "0°", 0.5)),
            Some(sample_slot("Zoom", "Zoom", "10°", 0.0)),
            None,
        ];
        let ctx = Context::default();
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ctx| {
                let painter = ctx.layer_painter(LayerId::background());
                let layout = encoder_layout(rect);
                paint_encoder_bar(
                    &painter,
                    rect,
                    &layout,
                    EncoderTab::Position,
                    &slots,
                    None,
                    None,
                    None,
                    false,
                );
            },
        );

        let fill = output
            .shapes
            .first()
            .expect("the bar must paint its background first");
        assert_eq!(
            fill.shape.visual_bounding_rect(),
            rect,
            "the background is the tile, not the screen"
        );
        let inside = output
            .shapes
            .iter()
            .filter(|clipped| {
                let bounds = clipped.shape.visual_bounding_rect();
                bounds.area() < rect.area() * 0.5 && rect.contains_rect(bounds)
            })
            .count();
        assert!(
            inside >= 30,
            "the tabs, boxes and wheel marks must land inside the tile ({inside} shapes)"
        );
    }
}
