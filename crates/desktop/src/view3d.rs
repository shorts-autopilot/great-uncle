//! Stage maths for the 3D Viewer: a Z-up camera, perspective projection and
//! the beam geometry the painter draws.
//!
//! Stage axes follow grandMA3: +X is stage left, +Y is upstage and +Z is
//! height, with the floor at z = 0. Every distance is a metre. This module is
//! pure and headless: it knows nothing about egui or the engine, so projection,
//! camera gestures and beam intersections can be tested without a display.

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

/// A beam's direction, length and floor footprint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeamGeometry {
    pub direction: Vec3,
    pub length: f64,
    /// Where the cone's centre would meet z = 0, if it points downward.
    pub floor_center: Option<Vec3>,
    /// Radius of the cone at its end, in metres.
    pub radius: f64,
}

impl BeamGeometry {
    /// The ring at the end of the cone, in stage space.
    pub fn ring(self, apex: Vec3, segments: usize) -> Vec<Vec3> {
        ring_points(
            apex + self.direction * self.length,
            self.direction,
            self.radius,
            segments,
        )
    }

    /// The pool on the floor. A beam that lands at a shallow angle spreads
    /// into an ellipse, longer along the beam than across it.
    pub fn floor_pool(self, segments: usize) -> Option<Vec<Vec3>> {
        let center = self.floor_center?;
        let horizontal = self.direction.horizontal().normalized().unwrap_or(Vec3::X);
        let side = Vec3::Z.cross(horizontal);
        let incidence = (-self.direction.z).clamp(0.2, 1.0);
        let mut points = Vec::with_capacity(segments.max(3));
        for index in 0..segments.max(3) {
            let angle = std::f64::consts::TAU * index as f64 / segments.max(3) as f64;
            let along = angle.cos() * self.radius / incidence;
            let across = angle.sin() * self.radius;
            points.push(center + horizontal * along + side * across);
        }
        Some(points)
    }
}

/// Build the beam for one fixture. A fixture on or below the floor casts no
/// beam; an upward beam ends at [`BEAM_REACH`] with no floor pool.
pub fn beam_geometry(
    position: Vec3,
    pan_degrees: f64,
    tilt_degrees: f64,
    beam_degrees: f64,
) -> Option<BeamGeometry> {
    if !position.z.is_finite() || position.z <= 0.0 {
        return None;
    }
    let direction = beam_direction(pan_degrees, tilt_degrees).normalized()?;
    let length = if direction.z < -1e-6 {
        (position.z / -direction.z).min(BEAM_REACH)
    } else {
        BEAM_REACH
    };
    if !length.is_finite() || length <= 0.0 {
        return None;
    }
    let floor_center = (direction.z < -1e-6)
        .then(|| position + direction * (position.z / -direction.z))
        .filter(|center| center.z.abs() < 1e-6 && (position.z / -direction.z) <= BEAM_REACH);
    let half_angle = (beam_degrees.clamp(1.0, 179.0) / 2.0)
        .to_radians()
        .clamp(0.5_f64.to_radians(), 60.0_f64.to_radians());
    Some(BeamGeometry {
        direction,
        length,
        floor_center,
        radius: length * half_angle.tan(),
    })
}

/// A circle of `segments` points around `center` on the plane perpendicular to
/// `normal`.
fn ring_points(center: Vec3, normal: Vec3, radius: f64, segments: usize) -> Vec<Vec3> {
    let normal = normal.normalized().unwrap_or(Vec3::Z);
    let mut tangent = normal.cross(Vec3::Z);
    if tangent.length() < 1e-6 {
        tangent = normal.cross(Vec3::X);
    }
    let tangent = tangent.normalized().unwrap_or(Vec3::X);
    let bitangent = normal.cross(tangent);
    let segments = segments.max(3);
    (0..segments)
        .map(|index| {
            let angle = std::f64::consts::TAU * index as f64 / segments as f64;
            center + tangent * (angle.cos() * radius) + bitangent * (angle.sin() * radius)
        })
        .collect()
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
    fn a_beam_lands_on_the_floor_at_the_right_distance() {
        let beam = beam_geometry(Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0, 20.0).unwrap();
        close(beam.length, 5.0);
        let center = beam.floor_center.unwrap();
        close(center.x, 0.0);
        close(center.y, 0.0);
        close(center.z, 0.0);
        close(beam.radius, 5.0 * (10.0_f64).to_radians().tan());
        assert_eq!(beam.ring(Vec3::new(0.0, 0.0, 5.0), 16).len(), 16);
        assert_eq!(beam.floor_pool(24).unwrap().len(), 24);
    }

    #[test]
    fn a_fixture_on_the_floor_has_no_beam_and_an_upward_beam_no_pool() {
        assert!(beam_geometry(Vec3::new(0.0, 0.0, 0.0), 0.0, 0.0, 20.0).is_none());
        let upward = beam_geometry(Vec3::new(0.0, 0.0, 5.0), 0.0, -90.0, 20.0).unwrap();
        assert!(upward.floor_center.is_none());
        assert_eq!(upward.length, BEAM_REACH);
        assert!(upward.floor_pool(24).is_none());
    }

    #[test]
    fn a_shallow_beam_has_an_elliptical_pool() {
        let beam = beam_geometry(Vec3::new(0.0, 0.0, 5.0), 0.0, 75.0, 20.0).unwrap();
        let pool = beam.floor_pool(32).unwrap();
        let center = beam.floor_center.unwrap();
        let long = pool
            .iter()
            .map(|point| (*point - center).length())
            .fold(0.0, f64::max);
        let short = pool
            .iter()
            .map(|point| (*point - center).length())
            .fold(f64::INFINITY, f64::min);
        assert!(long > short * 2.0, "the pool stretches along the beam");
    }

    #[test]
    fn a_beam_at_or_below_the_floor_is_not_drawn() {
        assert!(beam_geometry(Vec3::new(0.0, 0.0, -1.0), 0.0, 0.0, 20.0).is_none());
        let beam = beam_geometry(Vec3::new(3.0, 2.0, 4.0), 180.0, 30.0, 20.0).unwrap();
        assert!(beam.floor_center.is_some());
        close(beam.direction.length(), 1.0);
    }
}
