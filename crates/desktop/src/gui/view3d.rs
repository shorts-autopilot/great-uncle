//! The 3D Viewer pane: a dark stage, a one-metre grid and the patched rig.
//!
//! All maths lives in [`openlight_desktop::view3d`]; this file only turns the
//! projected points into egui shapes. The camera is copied out of the window
//! map for the frame, so nothing borrows the desktop while painting and the
//! engine lock is never touched: every value comes from the owned snapshot.

use eframe::egui::{
    pos2, vec2, Align2, Color32, FontId, Painter, PointerButton, Rect, Sense, Shape, Stroke, Ui,
};
use openlight_app::{Rgb, RigFixture, RigPosition};
use openlight_desktop::view3d::{
    beam_geometry, Camera, ScreenPoint, Vec3, Viewport, FLOOR_Z, NEAR_PLANE,
};
use openlight_desktop::workspace::WindowId;

use super::Desktop;

const STAGE_BACKGROUND: Color32 = Color32::from_rgb(5, 6, 9);
const GROUND: Color32 = Color32::from_rgb(11, 13, 17);
const GRID: Color32 = Color32::from_rgb(30, 35, 43);
const GRID_CENTRE: Color32 = Color32::from_rgb(48, 118, 76);
const ORIGIN_X: Color32 = Color32::from_rgb(142, 68, 68);
const ORIGIN_Y: Color32 = Color32::from_rgb(72, 132, 84);
const ORIGIN_Z: Color32 = Color32::from_rgb(78, 98, 152);
const BODY_TOP: Color32 = Color32::from_rgb(82, 88, 98);
const BODY_SIDE: Color32 = Color32::from_rgb(54, 59, 68);
const BODY_DARK: Color32 = Color32::from_rgb(35, 39, 46);
const BODY_EDGE: Color32 = Color32::from_rgb(108, 116, 128);
const LABEL: Color32 = Color32::from_rgb(224, 228, 234);
const MUTED: Color32 = Color32::from_rgb(150, 157, 168);
const FIXTURE_MARKER: Color32 = Color32::from_rgb(196, 202, 212);

/// Ground is a square stage, twelve metres either side of the origin.
const GROUND_MIN: f64 = -12.0;
const GROUND_MAX: f64 = 12.0;
const GRID_STEP: f64 = 1.0;
/// Beams stop being drawn past this many of the nearest fixtures; the rest
/// stay as markers so a 4 096-fixture rig cannot stall the repaint.
const MAX_BEAMS: usize = 64;
/// Full boxes for the nearest fixtures; farther ones are dots.
const MAX_BODIES: usize = 128;
/// Numbers stay readable only for the nearest fixtures.
const MAX_LABELS: usize = 64;

struct BeamDraw {
    depth: f64,
    apex: Vec3,
    ring: Vec<Vec3>,
    color: Rgb,
    dimmer: f64,
    pool: Option<Vec<Vec3>>,
}

impl Desktop {
    pub(super) fn view3d_pane(&mut self, id: WindowId, ui: &mut Ui) {
        let rect = ui.available_rect_before_wrap();
        if rect.width() < 2.0 || rect.height() < 2.0 {
            return;
        }
        let viewport = viewport_for(rect);
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        let mut camera = *self.cameras.entry(id).or_default();

        if response.hovered() {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            camera.dolly(f64::from(scroll));
        }
        if response.dragged_by(PointerButton::Primary) {
            let delta = response.drag_delta();
            camera.orbit(f64::from(delta.x), f64::from(delta.y));
        } else {
            // A right drag pans. Reading the secondary button directly keeps
            // the gesture working even where egui reserves the drag for a
            // context menu. The press has to have begun on this pane, so a
            // right drag that started on another window never pans the stage
            // as it passes over. Once the drag has started here it keeps
            // panning while the pointer leaves, so a small tile does not stop
            // halfway through a drag at its own edge.
            let (secondary, delta, press_origin) = ui.input(|input| {
                (
                    input.pointer.secondary_down(),
                    input.pointer.delta(),
                    input.pointer.press_origin(),
                )
            });
            // The press also has to reach this pane's own layer: a floating
            // picker over the tile is another layer, so a right drag on it
            // does not pan the stage behind it.
            let owns_press = press_origin.is_some_and(|origin| {
                rect.contains(origin) && ui.ctx().layer_id_at(origin) == Some(ui.layer_id())
            });
            if secondary && owns_press && (delta.x != 0.0 || delta.y != 0.0) {
                camera.pan(f64::from(delta.x), f64::from(delta.y), viewport);
            }
        }
        self.cameras.insert(id, camera);

        let painter = ui.painter().with_clip_rect(rect);
        paint_stage(&painter, rect, &self.snapshot.listings.rig, camera);
    }
}

/// Paint one viewer tile: the floor, the rig and the beams, all inside `rect`.
/// The pane's rectangle is the only size and place input, so a tile of any size
/// draws the same stage into itself. Free of egui state and of the desktop, so
/// a test can run it against a plain context.
fn paint_stage(painter: &Painter, rect: Rect, rig: &[RigFixture], camera: Camera) {
    let viewport = viewport_for(rect);
    painter.rect_filled(rect, 0.0, STAGE_BACKGROUND);
    paint_ground(painter, camera, viewport);
    paint_origin(painter, camera, viewport);

    if rig.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No fixtures patched.",
            FontId::monospace(13.0),
            MUTED,
        );
        return;
    }

    // Nearest first: the caps below need that order. Bodies paint far to
    // near, then beams, then the floor pools, then markers and numbers.
    let mut ordered: Vec<(f64, &RigFixture)> = rig
        .iter()
        .filter_map(|fixture| {
            let depth = camera.depth(stage_point(fixture.position));
            (depth > NEAR_PLANE).then_some((depth, fixture))
        })
        .collect();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0));

    let bodies = ordered.len().min(MAX_BODIES);
    for (_, fixture) in ordered[..bodies].iter().rev() {
        paint_fixture_body(painter, camera, viewport, fixture);
    }

    let mut beams: Vec<BeamDraw> = beam_candidates(&ordered, MAX_BEAMS)
        .into_iter()
        .filter_map(|(depth, fixture)| {
            let apex = stage_point(fixture.position);
            let geometry = beam_geometry(
                apex,
                fixture.pan_degrees,
                fixture.tilt_degrees,
                fixture.beam_degrees,
            )?;
            let segments = if rig.len() > MAX_BEAMS { 8 } else { 16 };
            Some(BeamDraw {
                depth,
                apex,
                ring: geometry.ring(apex, segments),
                color: fixture.color,
                dimmer: fixture.dimmer,
                pool: geometry.floor_pool(24),
            })
        })
        .collect();
    beams.sort_by(|a, b| b.depth.total_cmp(&a.depth));

    for beam in &beams {
        paint_beam(
            painter,
            camera,
            viewport,
            beam.apex,
            &beam.ring,
            beam.color,
            beam.dimmer,
        );
    }

    // Pools sit under the beams and are painted after them so the floor
    // footprint stays readable where a cone overlaps it.
    for beam in &beams {
        if let Some(pool) = &beam.pool {
            paint_polygon(
                painter,
                &camera.project_polygon(pool, viewport),
                beam_colour(beam.color, beam.dimmer, 128),
                Stroke::NONE,
            );
        }
    }

    for (index, (_, fixture)) in ordered.iter().enumerate() {
        let Some(point) = camera.project(stage_point(fixture.position), viewport) else {
            continue;
        };
        let marker = if fixture.error.is_some() {
            MUTED
        } else {
            fixture_colour(fixture.color)
        };
        if index >= bodies {
            painter.circle_filled(pos2(point.x, point.y), 2.5, marker);
        } else {
            painter.circle_filled(pos2(point.x, point.y), 3.0, FIXTURE_MARKER);
        }
        if index < MAX_LABELS {
            paint_label(painter, point, fixture.number);
        }
    }
}

/// The projection rectangle of a pane: the same place and size egui gives the
/// painting, so the stage fills the tile from its own top-left corner.
fn viewport_for(rect: Rect) -> Viewport {
    Viewport {
        x: rect.min.x,
        y: rect.min.y,
        width: rect.width(),
        height: rect.height(),
    }
}

fn paint_ground(painter: &Painter, camera: Camera, viewport: Viewport) {
    let corners = [
        Vec3::new(GROUND_MIN, GROUND_MIN, FLOOR_Z),
        Vec3::new(GROUND_MAX, GROUND_MIN, FLOOR_Z),
        Vec3::new(GROUND_MAX, GROUND_MAX, FLOOR_Z),
        Vec3::new(GROUND_MIN, GROUND_MAX, FLOOR_Z),
    ];
    paint_polygon(
        painter,
        &camera.project_polygon(&corners, viewport),
        GROUND,
        Stroke::NONE,
    );

    let mut step = GROUND_MIN;
    while step <= GROUND_MAX + 1e-9 {
        let major = step.abs() < 1e-9;
        let color = if major { GRID_CENTRE } else { GRID };
        paint_segment(
            painter,
            camera,
            viewport,
            Vec3::new(step, GROUND_MIN, FLOOR_Z),
            Vec3::new(step, GROUND_MAX, FLOOR_Z),
            color,
        );
        paint_segment(
            painter,
            camera,
            viewport,
            Vec3::new(GROUND_MIN, step, FLOOR_Z),
            Vec3::new(GROUND_MAX, step, FLOOR_Z),
            color,
        );
        step += GRID_STEP;
    }
}

fn paint_origin(painter: &Painter, camera: Camera, viewport: Viewport) {
    let origin = Vec3::new(0.0, 0.0, FLOOR_Z);
    for (end, color) in [
        (Vec3::new(1.5, 0.0, 0.0), ORIGIN_X),
        (Vec3::new(0.0, 1.5, 0.0), ORIGIN_Y),
        (Vec3::new(0.0, 0.0, 1.5), ORIGIN_Z),
    ] {
        paint_segment(painter, camera, viewport, origin, end, color);
    }
}

fn paint_segment(
    painter: &Painter,
    camera: Camera,
    viewport: Viewport,
    from: Vec3,
    to: Vec3,
    color: Color32,
) {
    if let Some((from, to)) = camera.project_segment(from, to, viewport) {
        painter.line_segment(
            [pos2(from.x, from.y), pos2(to.x, to.y)],
            Stroke::new(1.0_f32, color),
        );
    }
}

fn paint_polygon(painter: &Painter, points: &[ScreenPoint], fill: Color32, stroke: Stroke) {
    if points.len() < 3 {
        return;
    }
    let points: Vec<_> = points.iter().map(|point| pos2(point.x, point.y)).collect();
    painter.add(Shape::convex_polygon(points, fill, stroke));
}

fn paint_fixture_body(painter: &Painter, camera: Camera, viewport: Viewport, fixture: &RigFixture) {
    let centre = stage_point(fixture.position);
    let half = Vec3::new(0.14, 0.14, 0.11);
    let corners = body_corners(centre, half);
    let faces = [
        ([0, 3, 2, 1], BODY_DARK),
        ([4, 5, 6, 7], BODY_TOP),
        ([0, 1, 5, 4], BODY_SIDE),
        ([1, 2, 6, 5], BODY_SIDE),
        ([2, 3, 7, 6], BODY_SIDE),
        ([3, 0, 4, 7], BODY_SIDE),
    ];
    let mut sorted = faces.map(|(indices, color)| {
        let points = indices.map(|index| corners[index]);
        let depth = points
            .iter()
            .map(|point| camera.depth(*point))
            .fold(0.0, f64::max);
        (depth, points, color)
    });
    sorted.sort_by(|a, b| b.0.total_cmp(&a.0));

    for (_, points, color) in sorted {
        let projected = camera.project_polygon(&points, viewport);
        if projected.len() >= 3 {
            let outline = if color == BODY_TOP {
                Stroke::new(0.5_f32, BODY_EDGE)
            } else {
                Stroke::NONE
            };
            paint_polygon(painter, &projected, color, outline);
        }
    }
}

fn body_corners(centre: Vec3, half: Vec3) -> [Vec3; 8] {
    [
        Vec3::new(centre.x - half.x, centre.y - half.y, centre.z - half.z),
        Vec3::new(centre.x + half.x, centre.y - half.y, centre.z - half.z),
        Vec3::new(centre.x + half.x, centre.y + half.y, centre.z - half.z),
        Vec3::new(centre.x - half.x, centre.y + half.y, centre.z - half.z),
        Vec3::new(centre.x - half.x, centre.y - half.y, centre.z + half.z),
        Vec3::new(centre.x + half.x, centre.y - half.y, centre.z + half.z),
        Vec3::new(centre.x + half.x, centre.y + half.y, centre.z + half.z),
        Vec3::new(centre.x - half.x, centre.y + half.y, centre.z + half.z),
    ]
}

/// A cone from the fixture to its ring. Each triangle is clipped at the near
/// plane and added as a translucent convex polygon; the whole beam is one
/// colour so overlapping triangles do not darken their shared edges.
fn paint_beam(
    painter: &Painter,
    camera: Camera,
    viewport: Viewport,
    apex: Vec3,
    ring: &[Vec3],
    color: Rgb,
    dimmer: f64,
) {
    let fill = beam_colour(color, dimmer, (dimmer * 80.0).clamp(8.0, 80.0) as u8);
    for index in 0..ring.len() {
        let triangle = [apex, ring[index], ring[(index + 1) % ring.len()]];
        let projected = camera.project_polygon(&triangle, viewport);
        paint_polygon(painter, &projected, fill, Stroke::NONE);
    }
}

fn paint_label(painter: &Painter, point: ScreenPoint, number: u16) {
    let text = number.to_string();
    let position = pos2(point.x, point.y - 7.0);
    let font = FontId::monospace(10.0);
    painter.text(
        position + vec2(1.0, 1.0),
        Align2::CENTER_BOTTOM,
        &text,
        font.clone(),
        Color32::from_black_alpha(190),
    );
    painter.text(position, Align2::CENTER_BOTTOM, text, font, LABEL);
}

/// A fixture's colour and dimmer as an sRGB colour with the given alpha.
fn beam_colour(color: Rgb, dimmer: f64, alpha: u8) -> Color32 {
    let scale = dimmer.clamp(0.0, 1.0);
    let base = fixture_colour(color);
    Color32::from_rgba_unmultiplied(
        (f64::from(base.r()) * scale) as u8,
        (f64::from(base.g()) * scale) as u8,
        (f64::from(base.b()) * scale) as u8,
        alpha,
    )
}

/// The fixtures whose beams are drawn: the nearest ones that can actually cast
/// a beam, capped at `limit`. Filtering before the cap keeps a dark fixture
/// near the camera from using a slot a lit fixture farther away should have.
fn beam_candidates<'a>(
    ordered: &'a [(f64, &'a RigFixture)],
    limit: usize,
) -> Vec<(f64, &'a RigFixture)> {
    ordered
        .iter()
        .filter(|(_, fixture)| {
            fixture.error.is_none() && fixture.dimmer > 0.001 && fixture.position.z > 0.0
        })
        .take(limit)
        .map(|(depth, fixture)| (*depth, *fixture))
        .collect()
}

fn stage_point(position: RigPosition) -> Vec3 {
    Vec3::new(position.x, position.y, position.z)
}

fn fixture_colour(color: Rgb) -> Color32 {
    Color32::from_rgb(
        (color.r.clamp(0.0, 1.0) * 255.0) as u8,
        (color.g.clamp(0.0, 1.0) * 255.0) as u8,
        (color.b.clamp(0.0, 1.0) * 255.0) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(number: u16, z: f64, dimmer: f64) -> RigFixture {
        RigFixture {
            number,
            position: RigPosition::new(0.0, 0.0, z),
            pan_degrees: 0.0,
            tilt_degrees: 0.0,
            dimmer,
            color: Rgb::new(1.0, 1.0, 1.0),
            beam_degrees: 20.0,
            error: None,
        }
    }

    #[test]
    fn a_tile_paints_its_stage_inside_itself() {
        let rect = Rect::from_min_size(pos2(640.0, 130.0), vec2(400.0, 300.0));
        let rig = [fixture(1, 4.0, 1.0)];
        let ctx = eframe::egui::Context::default();
        let output = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ctx| {
                let painter = ctx.layer_painter(eframe::egui::LayerId::background());
                paint_stage(&painter, rect, &rig, Camera::default());
            },
        );

        let fill = output
            .shapes
            .first()
            .expect("the stage must paint at least its background");
        assert_eq!(
            fill.shape.visual_bounding_rect(),
            rect,
            "the background is the tile, not the screen"
        );

        // A body face or a label is small. One of them must land inside the
        // tile; the old screen-space projection put them all near (0, 0).
        let inside = output.shapes.iter().any(|clipped| {
            let bounds = clipped.shape.visual_bounding_rect();
            bounds.area() < rect.area() * 0.5 && rect.contains_rect(bounds)
        });
        assert!(inside, "no part of the rig landed inside the tile");
    }

    #[test]
    fn a_press_on_a_pane_reaches_the_panes_own_layer() {
        let ctx = eframe::egui::Context::default();
        let mut seen = None;
        let _ = ctx.run(eframe::egui::RawInput::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(300.0, 200.0));
                let _ = ui.allocate_rect(rect, Sense::hover());
                seen = Some((ui.layer_id(), ctx.layer_id_at(rect.center())));
            });
        });
        let (own, hit) = seen.expect("the panel must run");
        assert_eq!(
            hit,
            Some(own),
            "a right-drag gesture inside the pane must pass the layer check"
        );
    }

    #[test]
    fn the_viewport_is_the_pane_rect() {
        let rect = Rect::from_min_size(pos2(640.0, 130.0), vec2(400.0, 300.0));
        let viewport = viewport_for(rect);
        assert_eq!(viewport, Viewport::new(640.0, 130.0, 400.0, 300.0));

        let camera = Camera::new(Vec3::new(0.0, -10.0, 0.0), 0.0, 0.0);
        let centre = camera.project(Vec3::ZERO, viewport).unwrap();
        assert!((centre.x - rect.center().x).abs() < 1e-3);
        assert!((centre.y - rect.center().y).abs() < 1e-3);
    }

    #[test]
    fn beams_skip_a_dark_fixture_before_applying_the_cap() {
        let near_dark = fixture(1, 5.0, 0.0);
        let far_lit = fixture(2, 5.0, 1.0);
        let ordered = [(1.0, &near_dark), (2.0, &far_lit)];
        let chosen = beam_candidates(&ordered, 1);
        assert_eq!(chosen.len(), 1);
        assert_eq!(chosen[0].1.number, 2);
    }

    #[test]
    fn beams_stop_at_the_limit_and_skip_a_fixture_on_the_floor() {
        let on_floor = fixture(1, 0.0, 1.0);
        let first = fixture(2, 5.0, 1.0);
        let second = fixture(3, 5.0, 1.0);
        let third = fixture(4, 5.0, 1.0);
        let ordered = [
            (1.0, &on_floor),
            (2.0, &first),
            (3.0, &second),
            (4.0, &third),
        ];
        let chosen = beam_candidates(&ordered, 2);
        assert_eq!(chosen.len(), 2);
        assert_eq!(chosen[0].1.number, 2);
        assert_eq!(chosen[1].1.number, 3);
    }
}
