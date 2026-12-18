//! Stage maths for the 3D Viewer: a Z-up camera, perspective projection and
//! the beam geometry the painter draws.
//!
//! Stage axes follow grandMA3: +X is stage left, +Y is upstage and +Z is
//! height, with the floor at z = 0. Every distance is a metre. This module is
//! pure and headless: it knows nothing about egui or the engine, so projection,
//! camera gestures and beam intersections can be tested without a display.

pub mod light;

use std::ops::{Add, Mul, Sub};

/// Camera field of view, full vertical angle.
pub const FOV_DEGREES: f64 = 45.0;
/// Anything closer than this is clipped away.
pub const NEAR_PLANE: f64 = 0.05;
/// Clipping happens just in front of the near plane: a vertex clipped to
/// exactly [`NEAR_PLANE`] would be rejected by [`Camera::project`] and the
/// visible piece would vanish.
const CLIP_PLANE: f64 = NEAR_PLANE + 1e-6;
/// The camera a new viewer opens with: downstage centre, high enough to keep a
/// rig at trim height in frame, looking upstage and slightly down.
pub const DEFAULT_POSITION: Vec3 = Vec3::new(0.0, -12.0, 5.0);
pub const DEFAULT_YAW_DEGREES: f64 = 0.0;
pub const DEFAULT_PITCH_DEGREES: f64 = -8.0;
/// One point of pointer movement turns the camera this far.
pub const ORBIT_DEGREES_PER_POINT: f64 = 0.3;
/// One point of wheel scroll dollies this far along the line of sight. Egui
/// reports one notch as 40 points at its default line-scroll speed, so a notch
/// is one metre.
pub const DOLLY_METERS_PER_SCROLL_POINT: f64 = 0.025;
/// Pitch stops just short of straight up or down, where the view basis would
/// collapse.
pub const MAX_PITCH_DEGREES: f64 = 89.0;
/// The stage floor.
pub const FLOOR_Z: f64 = 0.0;
/// A beam with no floor to land on stops here, so it still reads as a cone.
pub const BEAM_REACH: f64 = 30.0;
/// Smallest edge softness, used as pixel anti-aliasing for a focused beam.
/// Defocus grows on top of this with distance from the focus plane.
pub const SHARP_EDGE_SOFTNESS: f64 = 0.02;
/// Largest normalised edge softness and gobo blur after focus clamping.
pub const MAX_SOFTNESS: f64 = 0.9;
/// Beam angle where the zoom focus coupling is one.
pub const FOCUS_REFERENCE_BEAM_DEGREES: f64 = 20.0;
/// A narrow zoom extends the focus plane and a wide zoom pulls it closer.
pub const ZOOM_FOCUS_COUPLING: f64 = 0.35;
/// The gobo gate sits behind the beam's focal plane, so the gobo image
/// focuses at a farther throw distance than the cone edge.
pub const GOBO_FOCUS_SHIFT: f64 = 0.18;

/// A point or direction in stage space.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const X: Self = Self::new(1.0, 0.0, 0.0);
    pub const Z: Self = Self::new(0.0, 0.0, 1.0);

    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// The unit vector, or `None` for a zero or non-finite vector.
    pub fn normalized(self) -> Option<Self> {
        let length = self.length();
        if !length.is_finite() || length <= f64::EPSILON {
            return None;
        }
        Some(self * (1.0 / length))
    }

    pub fn horizontal(self) -> Self {
        Self::new(self.x, self.y, 0.0)
    }

    pub fn lerp(self, other: Self, t: f64) -> Self {
        self + (other - self) * t
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, scalar: f64) -> Self {
        Self::new(self.x * scalar, self.y * scalar, self.z * scalar)
    }
}

/// A pane's rectangle on screen, in points: where its top-left corner sits and
/// how large it is. Projection is relative to this rectangle, so a small tile
/// shows the same picture as a large window, scaled down and centred in the
/// tile. Gestures use the same rectangle: the orbit centre and the pan scale
/// follow the tile, not the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    /// Screen x of the pane's left edge.
    pub x: f32,
    /// Screen y of the pane's top edge.
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Viewport {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn aspect(self) -> f64 {
        let width = f64::from(self.width.max(1.0));
        let height = f64::from(self.height.max(1.0));
        (width / height).max(0.01)
    }

    fn safe_height(self) -> f64 {
        f64::from(self.height.max(1.0))
    }
}

/// A projected point, in screen points: the pane rectangle's space, origin
/// included. `depth` is the camera-space distance along the line of sight; it
/// is used to sort primitives and scale markers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenPoint {
    pub x: f32,
    pub y: f32,
    pub depth: f64,
}

/// A camera with no roll. Yaw turns towards +X, pitch lifts towards +Z; both
/// are in degrees so display code reads the same numbers the plan does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub position: Vec3,
    pub yaw_degrees: f64,
    pub pitch_degrees: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: DEFAULT_POSITION,
            yaw_degrees: DEFAULT_YAW_DEGREES,
            pitch_degrees: DEFAULT_PITCH_DEGREES,
        }
    }
}

impl Camera {
    pub fn new(position: Vec3, yaw_degrees: f64, pitch_degrees: f64) -> Self {
        Self {
            position,
            yaw_degrees,
            pitch_degrees,
        }
    }

    fn yaw_radians(self) -> f64 {
        self.yaw_degrees.to_radians()
    }

    fn pitch_radians(self) -> f64 {
        self.pitch_degrees.to_radians()
    }

    /// The unit vector the camera looks along.
    pub fn forward(self) -> Vec3 {
        let yaw = self.yaw_radians();
        let pitch = self.pitch_radians();
        let horizontal = pitch.cos();
        Vec3::new(yaw.sin() * horizontal, yaw.cos() * horizontal, pitch.sin())
    }

    /// Screen right in world space.
    pub fn right(self) -> Vec3 {
        self.forward()
            .cross(Vec3::Z)
            .normalized()
            .unwrap_or(Vec3::X)
    }

    /// Screen up in world space.
    pub fn up(self) -> Vec3 {
        self.right().cross(self.forward())
    }

    /// Camera-space depth: positive in front of the camera.
    pub fn depth(self, point: Vec3) -> f64 {
        (point - self.position).dot(self.forward())
    }

    /// Move along the line of sight. Positive scroll moves forward; nothing
    /// else changes.
    pub fn dolly(&mut self, scroll_points: f64) {
        if !scroll_points.is_finite() || scroll_points == 0.0 {
            return;
        }
        self.position =
            self.position + self.forward() * (scroll_points * DOLLY_METERS_PER_SCROLL_POINT);
    }

    /// Turn the camera. Drag right turns right, drag up looks up, and the
    /// position never moves.
    pub fn orbit(&mut self, dx: f64, dy: f64) {
        if dx.is_finite() {
            self.yaw_degrees += dx * ORBIT_DEGREES_PER_POINT;
        }
        if dy.is_finite() {
            self.pitch_degrees = (self.pitch_degrees - dy * ORBIT_DEGREES_PER_POINT)
                .clamp(-MAX_PITCH_DEGREES, MAX_PITCH_DEGREES);
        }
    }

    /// Slide the camera so the stage content follows the pointer. The scale is
    /// world units per point at the stage origin's distance from the camera, so
    /// a drag moves what is under the pointer by the same screen distance
    /// everywhere at that depth — and keeps that scale when the camera turns
    /// away from the stage. Nothing turns and nothing dollies.
    pub fn pan(&mut self, dx: f64, dy: f64, viewport: Viewport) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let distance = (Vec3::ZERO - self.position).length().max(0.5);
        let units_per_point =
            2.0 * distance * (FOV_DEGREES.to_radians() / 2.0).tan() / viewport.safe_height();
        self.position = self.position - self.right() * (dx * units_per_point)
            + self.up() * (dy * units_per_point);
    }

    /// Project one point. Points at or behind the near plane are invisible.
    pub fn project(self, point: Vec3, viewport: Viewport) -> Option<ScreenPoint> {
        let relative = point - self.position;
        let depth = relative.dot(self.forward());
        if !depth.is_finite() || depth <= NEAR_PLANE {
            return None;
        }
        let tan = (FOV_DEGREES.to_radians() / 2.0).tan();
        let x = relative.dot(self.right()) / (depth * tan * viewport.aspect());
        let y = relative.dot(self.up()) / (depth * tan);
        // The centre of the pane, in screen points, then the projected offset.
        let centre_x = f64::from(viewport.x) + f64::from(viewport.width) * 0.5;
        let centre_y = f64::from(viewport.y) + f64::from(viewport.height) * 0.5;
        Some(ScreenPoint {
            x: (centre_x + x * 0.5 * f64::from(viewport.width)) as f32,
            y: (centre_y - y * 0.5 * f64::from(viewport.height)) as f32,
            depth,
        })
    }

    /// Project a segment, clipping it at the near plane. Either point may be
    /// behind the camera; the visible piece is returned.
    pub fn project_segment(
        self,
        a: Vec3,
        b: Vec3,
        viewport: Viewport,
    ) -> Option<(ScreenPoint, ScreenPoint)> {
        let (a, b) = self.clip_segment(a, b)?;
        Some((self.project(a, viewport)?, self.project(b, viewport)?))
    }

    /// Clip one segment against the near plane.
    pub fn clip_segment(self, a: Vec3, b: Vec3) -> Option<(Vec3, Vec3)> {
        let da = self.depth(a);
        let db = self.depth(b);
        if da <= NEAR_PLANE && db <= NEAR_PLANE {
            return None;
        }
        let a = if da <= NEAR_PLANE {
            let t = (CLIP_PLANE - da) / (db - da);
            a.lerp(b, t)
        } else {
            a
        };
        let b = if db <= NEAR_PLANE {
            let t = (CLIP_PLANE - db) / (da - db);
            b.lerp(a, t)
        } else {
            b
        };
        Some((a, b))
    }

    /// Project a convex polygon, clipping it against the near plane. The
    /// result is the visible polygon, in order.
    pub fn project_polygon(self, points: &[Vec3], viewport: Viewport) -> Vec<ScreenPoint> {
        let clipped = self.clip_polygon(points);
        clipped
            .into_iter()
            .filter_map(|point| self.project(point, viewport))
            .collect()
    }

    fn clip_polygon(self, points: &[Vec3]) -> Vec<Vec3> {
        if points.len() < 3 {
            return Vec::new();
        }
        let mut output = Vec::with_capacity(points.len() + 1);
        for index in 0..points.len() {
            let current = points[index];
            let previous = points[(index + points.len() - 1) % points.len()];
            let current_depth = self.depth(current);
            let previous_depth = self.depth(previous);
            let current_inside = current_depth > NEAR_PLANE;
            let previous_inside = previous_depth > NEAR_PLANE;
            if current_inside != previous_inside {
                let t = (CLIP_PLANE - previous_depth) / (current_depth - previous_depth);
                output.push(previous.lerp(current, t.clamp(0.0, 1.0)));
            }
            if current_inside {
                output.push(current);
            }
        }
        output
    }
}

/// The direction a fixture points: straight down at pan 0, tilt 0. Pan turns
/// towards +X (stage left); tilt lifts the beam towards the horizon.
pub fn beam_direction(pan_degrees: f64, tilt_degrees: f64) -> Vec3 {
    let pan = pan_degrees.to_radians();
    let tilt = tilt_degrees.to_radians();
    let horizontal = tilt.sin();
    Vec3::new(horizontal * pan.sin(), horizontal * pan.cos(), -tilt.cos())
}

/// Lens limits used by the shared beam model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeamOptics {
    pub focus_near_m: f64,
    pub focus_far_m: f64,
    pub aperture_m: f64,
}

impl Default for BeamOptics {
    fn default() -> Self {
        Self {
            focus_near_m: 2.0,
            focus_far_m: 30.0,
            aperture_m: 0.08,
        }
    }
}

impl BeamOptics {
    pub fn focus_distance(self, focus: f64) -> f64 {
        let focus = focus.clamp(0.0, 1.0);
        self.focus_near_m * (self.focus_far_m / self.focus_near_m).powf(focus)
    }

    /// Focus level whose beam plane lands on a distance with this beam angle.
    /// Surface distance and zoom both move the focused point.
    pub fn focus_level_for_distance(self, distance: f64, beam_degrees: f64) -> f64 {
        let scaled = distance / zoom_focus_scale(beam_degrees);
        let target = scaled.clamp(self.focus_near_m, self.focus_far_m);
        if self.focus_far_m <= self.focus_near_m {
            return 0.5;
        }
        (target / self.focus_near_m).ln() / (self.focus_far_m / self.focus_near_m).ln()
    }
}

/// Narrower beams focus farther away; wider beams focus closer. This is the
/// focus breathing of the zoom lens, and it makes the focused point move when
/// the operator changes Zoom.
pub fn zoom_focus_scale(beam_degrees: f64) -> f64 {
    (FOCUS_REFERENCE_BEAM_DEGREES / beam_degrees.clamp(1.0, 179.0)).powf(ZOOM_FOCUS_COUPLING)
}

/// One beam model shared by the volumetric light, the floor image and tests.
/// Every boundary point comes from an edge ray of this cone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeamModel {
    pub apex: Vec3,
    pub direction: Vec3,
    pub tangent: Vec3,
    pub bitangent: Vec3,
    pub half_angle: f64,
    pub tan_half_angle: f64,
    /// Where the cone axis meets z = 0, within the reach limit.
    pub floor_hit: Option<Vec3>,
    /// Throw distance where the beam edge is sharpest.
    pub focus_distance: f64,
    /// Throw distance where the gobo image is sharpest. The gobo gate sits
    /// behind the beam focal plane, so this differs from `focus_distance`.
    pub gobo_focus_distance: f64,
    pub aperture_m: f64,
}

impl BeamModel {
    /// Unit direction of one cone edge ray.
    pub fn edge_direction(self, angle: f64) -> Vec3 {
        let (sin_a, cos_a) = angle.sin_cos();
        let half = self.half_angle;
        (self.direction * half.cos() + (self.tangent * cos_a + self.bitangent * sin_a) * half.sin())
            .normalized()
            .unwrap_or(self.direction)
    }

    /// Where one edge ray meets the floor, if it reaches it within the limit.
    pub fn edge_floor_hit(self, angle: f64) -> Option<Vec3> {
        if self.apex.z <= 0.0 {
            return None;
        }
        let ray = self.edge_direction(angle);
        if ray.z >= -1e-6 {
            return None;
        }
        let distance = self.apex.z / -ray.z;
        if (0.0..=BEAM_REACH).contains(&distance) {
            Some(self.apex + ray * distance)
        } else {
            None
        }
    }

    /// The floor footprint boundary. It is the conic section made by the same
    /// edge rays that bound the cone, not a separately chosen ellipse.
    pub fn floor_footprint(self, segments: usize) -> Vec<Vec3> {
        let segments = segments.max(3);
        (0..segments)
            .filter_map(|index| {
                self.edge_floor_hit(std::f64::consts::TAU * index as f64 / segments as f64)
            })
            .collect()
    }

    /// How far the beam runs along its axis before the floor or the reach cap.
    pub fn end_distance(self) -> f64 {
        self.floor_hit
            .map(|hit| (hit - self.apex).length())
            .filter(|distance| *distance <= BEAM_REACH)
            .unwrap_or(BEAM_REACH)
    }

    fn radius_at(self, distance: f64) -> f64 {
        (distance.max(0.05) * self.tan_half_angle).max(0.05)
    }

    /// Relative blur at a distance for one focal plane. It is zero at the
    /// plane, grows with aperture, and is symmetric in the distance ratio
    /// on either side of focus. A wider beam has a deeper depth of field.
    fn relative_defocus_at(self, distance: f64, focus: f64) -> f64 {
        let distance = distance.max(0.05);
        let focus = focus.max(0.05);
        let delta = (distance - focus).abs();
        let slope = self.tan_half_angle.max(1e-4);
        (4.0 * self.aperture_m / slope) * delta / (distance + focus)
    }

    fn defocus_at(self, distance: f64, focus: f64) -> f64 {
        let radius = self.radius_at(distance);
        (self.relative_defocus_at(distance, focus) * radius).min(radius * 0.9)
    }

    /// Blur radius in metres at a given distance from the lens. It is zero at
    /// the beam focus plane and grows as the point moves away from it.
    pub fn defocus_metres(self, distance: f64) -> f64 {
        self.defocus_at(distance, self.focus_distance)
    }

    /// Blur radius in metres of the gobo image at a given distance from the
    /// lens. It uses the gobo focal plane, not the beam focal plane.
    pub fn gobo_defocus_metres(self, distance: f64) -> f64 {
        self.defocus_at(distance, self.gobo_focus_distance)
    }

    /// Normalised radial softness at a distance. A sharp edge is 2% of the
    /// beam radius; a defocused edge widens toward the clamp.
    pub fn radial_softness(self, distance: f64) -> f64 {
        self.radial_softness_and_slope(distance).0
    }

    /// Radial edge softness and its derivative with respect to axial distance.
    /// The renderer uses the same function to solve the exact soft support of
    /// each shaft ray, so floor pools and shafts cannot diverge.
    pub(crate) fn radial_softness_and_slope(self, distance: f64) -> (f64, f64) {
        let distance = distance.max(0.05);
        let focus = self.focus_distance.max(0.05);
        let base = 4.0 * self.aperture_m / self.tan_half_angle.max(1e-4);
        let denominator = distance + focus;
        let raw = base * (distance - focus).abs() / denominator;
        let softness = SHARP_EDGE_SOFTNESS + raw;
        if softness >= MAX_SOFTNESS {
            (MAX_SOFTNESS, 0.0)
        } else if raw <= 0.0 {
            (SHARP_EDGE_SOFTNESS, 0.0)
        } else {
            let sign = if distance >= focus { 1.0 } else { -1.0 };
            let slope = sign * base * 2.0 * focus / (denominator * denominator);
            (softness, slope)
        }
    }

    /// Relative gobo blur at a distance, using the gobo focal plane.
    pub fn gobo_softness(self, distance: f64) -> f64 {
        self.relative_defocus_at(distance, self.gobo_focus_distance)
            .clamp(0.0, MAX_SOFTNESS)
    }

    /// Test a point against the cone. Returns axial distance, normalised
    /// radius (0 on the axis, 1 at the geometric edge) and Euclidean distance.
    pub fn cone_coordinates(self, point: Vec3) -> Option<(f64, f64, f64)> {
        let offset = point - self.apex;
        let axial = offset.dot(self.direction);
        if !axial.is_finite() || axial <= 0.0 || axial > BEAM_REACH {
            return None;
        }
        let perpendicular = offset - self.direction * axial;
        let radius = axial * self.tan_half_angle;
        if !radius.is_finite() || radius <= 1e-9 {
            return Some((axial, 0.0, axial));
        }
        Some((axial, perpendicular.length() / radius, axial))
    }
}

/// Build one beam model for a fixture. A fixture on or below the floor casts
/// no beam. Without a Focus channel the beam is sharp at its surface hit.
pub fn beam_model(
    position: Vec3,
    pan_degrees: f64,
    tilt_degrees: f64,
    beam_degrees: f64,
    focus: Option<f64>,
    optics: BeamOptics,
) -> Option<BeamModel> {
    if !position.z.is_finite() || position.z <= 0.0 {
        return None;
    }
    let direction = beam_direction(pan_degrees, tilt_degrees).normalized()?;
    let mut tangent = direction.cross(Vec3::Z);
    if tangent.length() < 1e-6 {
        tangent = direction.cross(Vec3::X);
    }
    let tangent = tangent.normalized().unwrap_or(Vec3::X);
    let bitangent = direction.cross(tangent).normalized().unwrap_or(Vec3::X);
    let half_angle = (beam_degrees.clamp(1.0, 179.0) / 2.0)
        .to_radians()
        .clamp(0.5_f64.to_radians(), 60.0_f64.to_radians());
    let floor_hit = if direction.z < -1e-6 {
        let distance = position.z / -direction.z;
        (distance.is_finite() && distance > 0.0 && distance <= BEAM_REACH)
            .then_some(position + direction * distance)
    } else {
        None
    };
    let surface_distance = floor_hit
        .map(|hit| (hit - position).length())
        .filter(|distance| *distance <= BEAM_REACH)
        .unwrap_or(BEAM_REACH);
    let zoom_scale = zoom_focus_scale(beam_degrees);
    let focus_distance = focus
        .map(|level| optics.focus_distance(level) * zoom_scale)
        .unwrap_or(surface_distance);
    let gobo_focus_distance = if focus.is_some() {
        focus_distance * (1.0 + GOBO_FOCUS_SHIFT)
    } else {
        // A profile with no Focus channel keeps its surface and gobo sharp.
        surface_distance
    };
    Some(BeamModel {
        apex: position,
        direction,
        tangent,
        bitangent,
        half_angle,
        tan_half_angle: half_angle.tan(),
        floor_hit,
        focus_distance,
        gobo_focus_distance,
        aperture_m: optics.aperture_m,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
    }

    fn viewport() -> Viewport {
        Viewport::new(0.0, 0.0, 1000.0, 800.0)
    }

    #[test]
    fn the_default_camera_looks_upstage_and_slightly_down() {
        let camera = Camera::default();
        let forward = camera.forward();
        close(forward.x, 0.0);
        assert!(forward.y > 0.9);
        assert!(forward.z < 0.0);
        let right = camera.right();
        close(right.x, 1.0);
        close(right.y, 0.0);
        assert!(camera.up().z > 0.9);
        close(camera.forward().length(), 1.0);
    }

    #[test]
    fn projection_puts_the_focus_at_the_centre_and_keeps_the_stage_axes() {
        let camera = Camera::new(Vec3::new(0.0, -10.0, 0.0), 0.0, 0.0);
        let viewport = viewport();
        let centre = camera.project(Vec3::new(0.0, 0.0, 0.0), viewport).unwrap();
        close(f64::from(centre.x), 500.0);
        close(f64::from(centre.y), 400.0);
        close(centre.depth, 10.0);

        let left = camera.project(Vec3::new(1.0, 0.0, 0.0), viewport).unwrap();
        assert!(left.x > centre.x, "+X is screen right");
        let up = camera.project(Vec3::new(0.0, 0.0, 1.0), viewport).unwrap();
        assert!(up.y < centre.y, "+Z is screen up");

        let near = camera.project(Vec3::new(0.0, -5.0, 0.0), viewport).unwrap();
        let far = camera.project(Vec3::new(0.0, 5.0, 0.0), viewport).unwrap();
        assert!(near.depth < far.depth);
        let near_edge = camera.project(Vec3::new(1.0, -5.0, 0.0), viewport).unwrap();
        assert!(
            (near_edge.x - centre.x).abs() > (left.x - centre.x).abs(),
            "a nearer object projects larger"
        );
    }

    #[test]
    fn points_behind_the_camera_are_invisible_and_segments_clip() {
        let camera = Camera::new(Vec3::new(0.0, -10.0, 0.0), 0.0, 0.0);
        assert!(camera
            .project(Vec3::new(0.0, -11.0, 0.0), viewport())
            .is_none());
        let (a, b) = camera
            .project_segment(
                Vec3::new(0.0, -11.0, 0.0),
                Vec3::new(0.0, 0.0, 0.0),
                viewport(),
            )
            .unwrap();
        assert!(a.depth >= NEAR_PLANE);
        assert!(b.depth > a.depth);
        assert!(camera
            .project_segment(
                Vec3::new(0.0, -20.0, 0.0),
                Vec3::new(0.0, -11.0, 0.0),
                viewport(),
            )
            .is_none());
    }

    #[test]
    fn a_segment_clipped_at_the_near_plane_still_draws() {
        let camera = Camera::new(Vec3::ZERO, 0.0, 0.0);
        let segment = camera.project_segment(
            Vec3::new(-2.0, 0.1, 0.0),
            Vec3::new(-2.0, -0.001, 0.0),
            viewport(),
        );
        let (a, b) = segment.expect("the visible part of a crossing segment must draw");
        assert!(a.depth >= NEAR_PLANE);
        assert!(b.depth >= NEAR_PLANE);
    }

    #[test]
    fn a_triangle_clipped_at_the_near_plane_keeps_its_visible_part() {
        let camera = Camera::new(Vec3::ZERO, 0.0, 0.0);
        let triangle = [
            Vec3::new(-1.0, 0.2, -1.0),
            Vec3::new(1.0, 0.2, -1.0),
            Vec3::new(0.0, -1.0, 1.0),
        ];
        let projected = camera.project_polygon(&triangle, viewport());
        assert!(
            projected.len() >= 3,
            "a clipping triangle must keep a polygon, got {}",
            projected.len()
        );
    }

    #[test]
    fn polygons_are_clipped_to_the_near_plane() {
        let camera = Camera::new(Vec3::new(0.0, -10.0, 0.0), 0.0, 0.0);
        let points = [
            Vec3::new(-1.0, -11.0, -1.0),
            Vec3::new(1.0, -11.0, -1.0),
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(-1.0, 0.0, 1.0),
        ];
        let projected = camera.project_polygon(&points, viewport());
        assert!(projected.len() >= 3);
        assert!(projected.iter().all(|point| point.depth >= NEAR_PLANE));
    }

    #[test]
    fn dolly_moves_only_along_the_line_of_sight() {
        let mut camera = Camera::default();
        let start = camera.position;
        let forward = camera.forward();
        camera.dolly(40.0);
        let moved = camera.position - start;
        close(moved.length(), 1.0);
        close(moved.dot(forward), 1.0);
        close(moved.dot(camera.right()), 0.0);
        close(moved.dot(camera.up()), 0.0);
        close(camera.yaw_degrees, DEFAULT_YAW_DEGREES);
        close(camera.pitch_degrees, DEFAULT_PITCH_DEGREES);

        camera.dolly(-40.0);
        close(camera.position.x, start.x);
        close(camera.position.y, start.y);
        close(camera.position.z, start.z);
    }

    #[test]
    fn orbit_turns_right_and_up_without_moving() {
        let mut camera = Camera::default();
        let start = camera.position;
        camera.orbit(10.0, 0.0);
        close(camera.yaw_degrees, 3.0);
        let start_pitch = camera.pitch_degrees;
        camera.orbit(0.0, -10.0);
        close(camera.pitch_degrees, start_pitch + 3.0);
        close(camera.position.x, start.x);
        close(camera.position.y, start.y);
        close(camera.position.z, start.z);

        camera.orbit(0.0, -100_000.0);
        close(camera.pitch_degrees, MAX_PITCH_DEGREES);
        camera.orbit(0.0, 100_000.0);
        close(camera.pitch_degrees, -MAX_PITCH_DEGREES);
    }

    #[test]
    fn pan_follows_the_pointer_and_never_turns() {
        let mut camera = Camera::new(Vec3::new(0.0, -10.0, 0.0), 0.0, 0.0);
        let right = camera.right();
        let up = camera.up();
        let start = camera.position;
        camera.pan(10.0, 0.0, viewport());
        let moved = camera.position - start;
        assert!(moved.dot(right) < 0.0, "content follows a rightward drag");
        close(moved.dot(up), 0.0);
        close(camera.yaw_degrees, 0.0);
        close(camera.pitch_degrees, 0.0);

        let start = camera.position;
        camera.pan(0.0, 10.0, viewport());
        let moved = camera.position - start;
        assert!(moved.dot(up) > 0.0, "content follows a downward drag");
        let distance = (Vec3::ZERO - start).length();
        let units = 2.0 * distance * (FOV_DEGREES.to_radians() / 2.0).tan() / 800.0;
        close(moved.dot(up), 10.0 * units);
    }

    #[test]
    fn the_default_camera_frames_a_rig_at_trim_height() {
        let camera = Camera::default();
        let viewport = Viewport::new(0.0, 0.0, 960.0, 675.0);
        for height in [0.0, 2.5, 5.0, 7.0] {
            let point = camera
                .project(Vec3::new(0.0, 0.0, height), viewport)
                .unwrap_or_else(|| {
                    panic!("a fixture at {height} m must be in front of the camera")
                });
            assert!(
                point.y > 0.0 && point.y < viewport.height,
                "a fixture at {height} m is off screen vertically: y {}",
                point.y
            );
            assert!(point.x > 0.0 && point.x < viewport.width);
        }
    }

    #[test]
    fn projection_is_relative_to_the_pane_and_not_the_screen() {
        let camera = Camera::new(Vec3::new(0.0, -10.0, 0.0), 0.0, 0.0);
        let local = Viewport::new(0.0, 0.0, 400.0, 300.0);
        let tile = Viewport::new(640.0, 130.0, 400.0, 300.0);

        let centre = camera.project(Vec3::ZERO, local).unwrap();
        close(f64::from(centre.x), 200.0);
        close(f64::from(centre.y), 150.0);

        // The tile centre is its centre on screen, not the screen's centre.
        let tile_centre = camera.project(Vec3::ZERO, tile).unwrap();
        close(f64::from(tile_centre.x), 840.0);
        close(f64::from(tile_centre.y), 280.0);

        // Moving the pane moves every point by the same offset and changes
        // nothing else, so the picture is the same, only placed elsewhere.
        let corner = Vec3::new(1.0, 0.0, 1.0);
        let local_corner = camera.project(corner, local).unwrap();
        let tile_corner = camera.project(corner, tile).unwrap();
        close(f64::from(tile_corner.x - local_corner.x), 640.0);
        close(f64::from(tile_corner.y - local_corner.y), 130.0);
        close(tile_corner.depth, local_corner.depth);
    }

    #[test]
    fn a_smaller_pane_shows_the_same_picture_scaled_down() {
        let camera = Camera::new(Vec3::new(0.0, -10.0, 0.0), 0.0, 0.0);
        let large = Viewport::new(0.0, 0.0, 800.0, 600.0);
        let small = Viewport::new(0.0, 0.0, 400.0, 300.0);
        let point = Vec3::new(1.0, 0.0, 1.0);

        let large_point = camera.project(point, large).unwrap();
        let small_point = camera.project(point, small).unwrap();
        close(
            f64::from(small_point.x - 200.0),
            f64::from(large_point.x - 400.0) * 0.5,
        );
        close(
            f64::from(small_point.y - 150.0),
            f64::from(large_point.y - 300.0) * 0.5,
        );
    }

    #[test]
    fn pan_scale_follows_the_pane_height() {
        let tall = Viewport::new(0.0, 0.0, 400.0, 800.0);
        let short = Viewport::new(0.0, 0.0, 400.0, 200.0);
        let mut tall_camera = Camera::new(Vec3::new(0.0, -10.0, 0.0), 0.0, 0.0);
        let mut short_camera = tall_camera;

        let start = tall_camera.position;
        tall_camera.pan(10.0, 0.0, tall);
        short_camera.pan(10.0, 0.0, short);
        let tall_moved = (tall_camera.position - start).length();
        let short_moved = (short_camera.position - start).length();
        assert!(tall_moved > 0.0);
        close(short_moved, tall_moved * 4.0);
    }

    #[test]
    fn a_turned_camera_keeps_its_screen_axes() {
        let camera = Camera::new(Vec3::new(2.0, -3.0, 1.5), 90.0, 30.0);
        let viewport = viewport();
        let forward = camera.forward();
        close(forward.x, 3.0_f64.sqrt() / 2.0);
        close(forward.y, 0.0);
        close(forward.z, 0.5);
        let centre = camera
            .project(camera.position + forward * 5.0, viewport)
            .unwrap();
        close(f64::from(centre.x), 500.0);
        close(f64::from(centre.y), 400.0);

        // Screen right is forward x +Z, so at yaw 90 it is -Y.
        let right = camera.right();
        close(right.x, 0.0);
        close(right.y, -1.0);
        close(right.z, 0.0);
        let right_of_centre = camera
            .project(camera.position + forward * 5.0 + right, viewport)
            .unwrap();
        assert!(right_of_centre.x > centre.x);

        let up = camera.up();
        assert!(up.z > 0.0, "screen up leans towards +Z");
        let above_centre = camera
            .project(camera.position + forward * 5.0 + up, viewport)
            .unwrap();
        assert!(above_centre.y < centre.y);

        let mut panning = camera;
        let start = panning.position;
        panning.pan(10.0, 0.0, viewport);
        let moved = panning.position - start;
        assert!(moved.dot(right) < 0.0, "content follows a rightward drag");
        close(moved.dot(up), 0.0);
        close(panning.yaw_degrees, 90.0);
        close(panning.pitch_degrees, 30.0);
    }

    #[test]
    fn pan_keeps_its_scale_when_the_stage_is_behind_the_camera() {
        let viewport = viewport();
        let mut facing = Camera::default();
        let mut away = Camera::new(DEFAULT_POSITION, 180.0, DEFAULT_PITCH_DEGREES);

        let before = facing.position;
        facing.pan(10.0, 0.0, viewport);
        let facing_moved = (facing.position - before).length();

        let before = away.position;
        away.pan(10.0, 0.0, viewport);
        let away_moved = (away.position - before).length();

        assert!(facing_moved > 0.1, "a pan must actually move the camera");
        close(facing_moved, away_moved);
    }

    #[test]
    fn two_cameras_keep_independent_positions_and_angles() {
        let mut first = Camera::default();
        let mut second = Camera::default();
        first.orbit(10.0, 0.0);
        second.dolly(-100.0);
        close(first.yaw_degrees, 3.0);
        close(second.yaw_degrees, DEFAULT_YAW_DEGREES);
        close(first.position.x, second.position.x);
        close(first.position.y, DEFAULT_POSITION.y);
        assert_ne!(second.position.y, DEFAULT_POSITION.y);
    }

    #[test]
    fn a_beam_points_down_at_centre_and_turns_stage_left() {
        let down = beam_direction(0.0, 0.0);
        close(down.x, 0.0);
        close(down.y, 0.0);
        close(down.z, -1.0);
        let left = beam_direction(90.0, 45.0);
        close(left.x, (45.0_f64).to_radians().sin());
        close(left.y, 0.0);
        close(left.z, -(45.0_f64).to_radians().cos());
        close(left.length(), 1.0);
    }

    #[test]
    fn beam_edges_and_floor_footprint_come_from_the_same_rays() {
        let beam = beam_model(
            Vec3::new(0.0, 0.0, 5.0),
            0.0,
            0.0,
            20.0,
            None,
            BeamOptics::default(),
        )
        .unwrap();
        close(beam.end_distance(), 5.0);
        let center = beam.floor_hit.unwrap();
        close(center.x, 0.0);
        close(center.y, 0.0);
        close(center.z, 0.0);
        let footprint = beam.floor_footprint(32);
        assert_eq!(footprint.len(), 32, "every downward edge reaches the floor");
        for (index, point) in footprint.iter().enumerate() {
            close(point.z, 0.0);
            let angle = std::f64::consts::TAU * index as f64 / 32.0;
            let ray_hit = beam.edge_floor_hit(angle).unwrap();
            close((*point - ray_hit).length(), 0.0);
            let (_, radius, _) = beam.cone_coordinates(*point).unwrap();
            close(radius, 1.0);
            close(
                (*point - center).length(),
                5.0 * (10.0_f64).to_radians().tan(),
            );
        }
    }

    #[test]
    fn a_fixture_on_the_floor_has_no_beam_and_an_upward_beam_no_pool() {
        assert!(beam_model(
            Vec3::new(0.0, 0.0, 0.0),
            0.0,
            0.0,
            20.0,
            None,
            BeamOptics::default()
        )
        .is_none());
        let upward = beam_model(
            Vec3::new(0.0, 0.0, 5.0),
            0.0,
            135.0,
            20.0,
            None,
            BeamOptics::default(),
        )
        .unwrap();
        assert!(upward.floor_hit.is_none());
        assert_eq!(upward.end_distance(), BEAM_REACH);
        assert!(upward.floor_footprint(32).is_empty());
    }

    #[test]
    fn a_shallow_beam_has_a_true_conic_footprint() {
        let beam = beam_model(
            Vec3::new(0.0, 0.0, 5.0),
            0.0,
            75.0,
            20.0,
            None,
            BeamOptics::default(),
        )
        .unwrap();
        let center = beam.floor_hit.unwrap();
        let footprint = beam.floor_footprint(64);
        assert!(footprint.len() >= 32, "downward edge rays reach the floor");
        let mut long = 0.0_f64;
        let mut short = f64::INFINITY;
        for point in &footprint {
            close(point.z, 0.0);
            let (_, radius, _) = beam.cone_coordinates(*point).unwrap();
            close(radius, 1.0);
            let distance = (*point - center).length();
            long = long.max(distance);
            short = short.min(distance);
        }
        assert!(long > short * 2.0, "the footprint stretches along the beam");
    }

    #[test]
    fn focus_is_sharp_at_its_plane_and_soft_away_from_it() {
        let optics = BeamOptics::default();
        let sharp = beam_model(Vec3::new(0.0, 0.0, 6.0), 0.0, 0.0, 20.0, None, optics).unwrap();
        close(sharp.focus_distance, 6.0);
        close(sharp.defocus_metres(6.0), 0.0);
        let focused =
            beam_model(Vec3::new(0.0, 0.0, 6.0), 0.0, 0.0, 20.0, Some(0.5), optics).unwrap();
        let plane = focused.focus_distance;
        close(focused.defocus_metres(plane), 0.0);
        assert!(focused.defocus_metres(plane * 0.5) > 0.0);
        assert!(focused.defocus_metres(plane * 2.0) > focused.defocus_metres(plane * 1.2));
        assert!(focused.radial_softness(plane * 2.0) > focused.radial_softness(plane));
        assert!(plane >= optics.focus_near_m && plane <= optics.focus_far_m);

        // Both ends of the Focus control soften a surface in the middle of
        // the range; the sharpest point changes with distance and Zoom.
        let near = beam_model(Vec3::new(0.0, 0.0, 6.0), 0.0, 0.0, 20.0, Some(0.0), optics)
            .unwrap()
            .radial_softness(6.0);
        let far = beam_model(Vec3::new(0.0, 0.0, 6.0), 0.0, 0.0, 20.0, Some(1.0), optics)
            .unwrap()
            .radial_softness(6.0);
        let best = optics.focus_level_for_distance(6.0, 20.0);
        assert!(best > 0.25 && best < 0.75, "best focus {best}");
        assert!(focused.radial_softness(6.0) < near && focused.radial_softness(6.0) < far);
        assert!(near > 0.5 && far > 0.5, "the ends are soft: {near} / {far}");

        let narrow = optics.focus_level_for_distance(6.0, 10.0);
        let wide = optics.focus_level_for_distance(6.0, 45.0);
        assert!(
            (narrow - wide).abs() > 0.05,
            "zoom moves the sharp Focus value: {narrow} vs {wide}"
        );
        let higher = optics.focus_level_for_distance(10.0, 20.0);
        assert!(higher > best, "a farther surface needs more Focus");

        // The gobo gate has its own focal plane, so its best Focus differs.
        let gobo_plane = focused.gobo_focus_distance;
        assert!(gobo_plane > plane);
        assert!(focused.gobo_softness(plane) > 0.0);
        assert!(focused.gobo_softness(gobo_plane) < 1e-9);
        assert!(focused.defocus_metres(gobo_plane) > 0.0);
        let gobo_best = (gobo_plane / zoom_focus_scale(20.0) / optics.focus_near_m).ln()
            / (optics.focus_far_m / optics.focus_near_m).ln();
        assert!(
            (gobo_best - best).abs() > 0.03,
            "gobo and beam focus differ: {gobo_best} vs {best}"
        );
    }

    #[test]
    fn a_beam_at_or_below_the_floor_is_not_drawn() {
        assert!(beam_model(
            Vec3::new(0.0, 0.0, -1.0),
            0.0,
            0.0,
            20.0,
            None,
            BeamOptics::default()
        )
        .is_none());
        let beam = beam_model(
            Vec3::new(3.0, 2.0, 4.0),
            180.0,
            30.0,
            20.0,
            None,
            BeamOptics::default(),
        )
        .unwrap();
        assert!(beam.floor_hit.is_some());
        close(beam.direction.length(), 1.0);
    }
}
