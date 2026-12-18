//! Headless light renderer for the 3D Viewer.
//!
//! One tile is rendered into a linear-light buffer with a depth buffer. Solid
//! geometry, floor pools and fixture bodies render at the tile's true display
//! resolution, so grid lines, bodies and gobo images stay crisp. The soft
//! volumetric shafts render at an adaptive resolution and are added with
//! bilinear filtering. The finished image is tone-mapped to sRGB and drawn by
//! egui as a single clipped texture.

use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use openlight_app::RigFixture;

use super::{
    beam_model, BeamModel, BeamOptics, Camera, Vec3, BEAM_REACH, FOV_DEGREES, MAX_SOFTNESS,
    NEAR_PLANE,
};

const GROUND_MIN: f64 = -12.0;
const GROUND_MAX: f64 = 12.0;
const GRID_STEP: f64 = 1.0;
/// Half-width in metres of a floor grid line. At typical working distances the
/// anti-aliased line is about one pixel wide.
const GRID_HALF_WIDTH: f64 = 0.004;
const BODY_HALF: Vec3 = Vec3::new(0.14, 0.14, 0.11);
/// Normal tiles render at their true display pixel size. Very large tiles are
/// bounded here so a 4K maximised viewer cannot demand unbounded memory.
const MAX_TILE_PIXELS: f64 = 3_000_000.0;
const VOLUME_DENSITY: f64 = 0.55;
const EXPOSURE: f64 = 3.0;
const SURFACE_GAIN: f64 = 0.85;
const BODY_SURFACE_GAIN: f64 = 0.40;
const BODY_SURFACE_VIEW_LIMIT: usize = 256;
const GOBO_SIZE: usize = 256;
const GOBO_LEVELS: usize = 33;
const SRGB_LUT_SIZE: usize = 8192;
/// The soft support of a beam extends at most this far outside the geometric
/// cone: radius = axial * tan(half angle) * (1 + softness).
const OUTER_SUPPORT_FACTOR: f64 = 1.0 + MAX_SOFTNESS + 1e-6;
/// Safeguarded Newton-bisection limits for the soft support boundary.
const SUPPORT_TOLERANCE_REL: f64 = 1e-4;
const SUPPORT_MAX_STEPS: usize = 16;
/// Cached nine-tap disk: offsets are in units of the blur radius and weights
/// sum to 1. The blur levels per gobo are built once when first used.
const BLUR_TABLE: [(f64, f64, f64); 9] = [
    (0.0, 0.0, 0.20),
    (1.0, 0.0, 0.14),
    (-1.0, 0.0, 0.14),
    (0.0, 1.0, 0.14),
    (0.0, -1.0, 0.14),
    (
        std::f64::consts::FRAC_1_SQRT_2,
        std::f64::consts::FRAC_1_SQRT_2,
        0.06,
    ),
    (
        -std::f64::consts::FRAC_1_SQRT_2,
        std::f64::consts::FRAC_1_SQRT_2,
        0.06,
    ),
    (
        std::f64::consts::FRAC_1_SQRT_2,
        -std::f64::consts::FRAC_1_SQRT_2,
        0.06,
    ),
    (
        -std::f64::consts::FRAC_1_SQRT_2,
        -std::f64::consts::FRAC_1_SQRT_2,
        0.06,
    ),
];

/// Finished sRGB image for one viewer tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightImage {
    pub width: usize,
    pub height: usize,
    /// Tightly packed RGBA8 pixels, row-major.
    pub pixels: Vec<[u8; 4]>,
}

impl LightImage {
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        self.pixels[y * self.width + x]
    }
}

/// Choose the internal render size in pixels. A normal tile keeps every
/// display pixel; only extremely large tiles are bounded, and the short side
/// stays at least 12 pixels. The aspect ratio is always preserved.
pub fn render_size(width: f32, height: f32) -> (usize, usize) {
    let width = f64::from(width.max(1.0));
    let height = f64::from(height.max(1.0));
    let scale = (MAX_TILE_PIXELS / (width * height))
        .sqrt()
        .min(1.0)
        .max((12.0 / width.min(height).max(1.0)).min(1.0));
    (
        ((width * scale).round() as usize).max(12),
        ((height * scale).round() as usize).max(12),
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SceneKey {
    width: usize,
    height: usize,
    camera: Camera,
    body: u64,
}

/// Cached camera basis for one tile size. Rays are not normalised: their
/// forward component is one, so the ray parameter is camera depth. Avoiding a
/// square root per ray makes full-resolution rendering much faster.
struct Projection {
    camera: Camera,
    width: usize,
    height: usize,
    origin: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    tan_half: f64,
    aspect: f64,
    x_step: Vec3,
}

impl Projection {
    fn new(camera: Camera, width: usize, height: usize) -> Self {
        let tan_half = (FOV_DEGREES.to_radians() / 2.0).tan();
        let aspect = width as f64 / height as f64;
        Self::scaled(camera, width, height, tan_half, aspect)
    }

    fn scaled(camera: Camera, width: usize, height: usize, tan_half: f64, aspect: f64) -> Self {
        let right = camera.right();
        let up = camera.up();
        Self {
            camera,
            width,
            height,
            origin: camera.position,
            forward: camera.forward(),
            right,
            up,
            tan_half,
            aspect,
            x_step: right * (2.0 * tan_half * aspect / width as f64),
        }
    }

    fn row_ray(&self, px: usize, py: usize) -> Vec3 {
        let x = ((px as f64 + 0.5) / self.width as f64 * 2.0 - 1.0) * self.tan_half * self.aspect;
        let y = (1.0 - (py as f64 + 0.5) / self.height as f64 * 2.0) * self.tan_half;
        self.forward + self.right * x + self.up * y
    }

    /// Project one point into normalised tile coordinates using the cached
    /// camera basis. Hull building calls this many times per beam, so it must
    /// not rebuild the camera basis for every point.
    fn project_normalized(&self, point: Vec3) -> Option<(f64, f64)> {
        let relative = point - self.origin;
        let depth = relative.dot(self.forward);
        if !depth.is_finite() || depth <= NEAR_PLANE {
            return None;
        }
        let x = relative.dot(self.right) / (depth * self.tan_half * self.aspect);
        let y = relative.dot(self.up) / (depth * self.tan_half);
        Some((0.5 + 0.5 * x, 0.5 - 0.5 * y))
    }
}

#[derive(Clone, Copy)]
struct Palette {
    background: [f64; 3],
    ground: [f64; 3],
    grid: [f64; 3],
    centre: [f64; 3],
}

impl Palette {
    fn new() -> Self {
        Self {
            background: srgb(5, 6, 9),
            ground: srgb(11, 13, 17),
            grid: srgb(20, 24, 31),
            centre: srgb(20, 31, 26),
        }
    }
}

struct SolidScene {
    colour: Vec<[f64; 3]>,
    depth: Vec<f64>,
    normals: Vec<Vec3>,
    owner: Vec<usize>,
    body_pixels: Vec<(usize, usize)>,
}

#[derive(Clone, Copy)]
struct ScreenBody {
    fixture_index: usize,
    min: Vec3,
    max: Vec3,
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
}

/// Reusable renderer state. The solid floor and fixture bodies stay cached
/// while a rig only changes light levels, focus or gobos.
#[derive(Default)]
pub struct SceneRenderer {
    key: Option<SceneKey>,
    projection: Option<Projection>,
    solid: Option<SolidScene>,
}

impl SceneRenderer {
    /// Render one tile. `width` and `height` are display pixels; the camera's
    /// field of view and aspect match the on-screen tile.
    pub fn render(
        &mut self,
        rig: &[RigFixture],
        camera: Camera,
        width: usize,
        height: usize,
    ) -> LightImage {
        let width = width.max(1);
        let height = height.max(1);
        let key = SceneKey {
            width,
            height,
            camera,
            body: solid_fingerprint(rig),
        };
        if self.key != Some(key) || self.projection.is_none() || self.solid.is_none() {
            let projection = Projection::new(camera, width, height);
            let solid = render_solid(rig, &projection);
            self.key = Some(key);
            self.projection = Some(projection);
            self.solid = Some(solid);
        }
        let projection = self.projection.as_ref().expect("projection is cached");
        let solid = self.solid.as_ref().expect("solid scene is cached");
        render_light(rig, projection, solid)
    }
}

/// Convenience wrapper for one-off headless renders and tests.
pub fn render_scene(rig: &[RigFixture], camera: Camera, width: usize, height: usize) -> LightImage {
    SceneRenderer::default().render(rig, camera, width, height)
}

fn worker_count(height: usize, pixels: usize) -> usize {
    let cores = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .clamp(1, 8);
    if pixels >= 180_000 && height >= cores * 8 {
        cores.min(height)
    } else {
        1
    }
}

/// Run row-band work on a small dynamic pool directly into an output slice.
/// Workers claim the next band under a short lock, split its rows off, and do
/// the heavy work outside the lock. This avoids one allocation and copy per
/// band, and small bands keep the lower screen rows balanced across workers.
fn parallel_bands_mut<T, F>(
    out: &mut [T],
    row_width: usize,
    height: usize,
    threads: usize,
    band_rows: usize,
    render: F,
) where
    T: Send,
    F: Fn(&mut [T], usize, usize) + Sync,
{
    if height == 0 || row_width == 0 {
        return;
    }
    let total = row_width.saturating_mul(height).min(out.len());
    let out = &mut out[..total];
    let band_rows = band_rows.max(1);
    if threads <= 1 || height <= band_rows {
        render(out, 0, height);
        return;
    }
    let cursor: Mutex<(usize, &mut [T])> = Mutex::new((0, out));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let cursor = &cursor;
            let render = &render;
            scope.spawn(move || loop {
                let (y0, y1, band) = {
                    let mut guard = cursor
                        .lock()
                        .expect("band cursor lock must not be poisoned");
                    let next = guard.0;
                    if next >= height {
                        break;
                    }
                    let y1 = (next + band_rows).min(height);
                    let remaining: &mut [T] = std::mem::take(&mut guard.1);
                    let (band, rest) = remaining.split_at_mut((y1 - next) * row_width);
                    *guard = (y1, rest);
                    (next, y1, band)
                };
                render(band, y0, y1);
            });
        }
    });
}

fn solid_fingerprint(rig: &[RigFixture]) -> u64 {
    let mut hasher = DefaultHasher::new();
    rig.len().hash(&mut hasher);
    for fixture in rig {
        fixture.number.hash(&mut hasher);
        for value in [
            fixture.position.x,
            fixture.position.y,
            fixture.position.z,
            fixture.color_linear[0],
            fixture.color_linear[1],
            fixture.color_linear[2],
        ] {
            value.to_bits().hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn render_solid(rig: &[RigFixture], projection: &Projection) -> SolidScene {
    let width = projection.width;
    let height = projection.height;
    let pixels = width * height;
    let mut colour = vec![[0.0_f64; 3]; pixels];
    let mut depth = vec![f64::INFINITY; pixels];
    let mut normals = vec![Vec3::Z; pixels];
    let mut owner = vec![usize::MAX; pixels];
    let bodies = screen_bodies(rig, projection);
    let threads = worker_count(height, pixels);
    if threads <= 1 {
        render_solid_band(
            rig,
            projection,
            &bodies,
            0,
            height,
            &mut colour,
            &mut depth,
            &mut normals,
            &mut owner,
        );
    } else {
        struct SolidCursor<'a> {
            y: usize,
            colour: &'a mut [[f64; 3]],
            depth: &'a mut [f64],
            normals: &'a mut [Vec3],
            owner: &'a mut [usize],
        }
        let band_rows = (height / (threads * 8)).clamp(4, 10);
        let cursor = Mutex::new(SolidCursor {
            y: 0,
            colour: &mut colour,
            depth: &mut depth,
            normals: &mut normals,
            owner: &mut owner,
        });
        std::thread::scope(|scope| {
            for _ in 0..threads {
                let cursor = &cursor;
                let bodies = &bodies;
                scope.spawn(move || loop {
                    let (y0, y1, c, d, n, o) = {
                        let mut guard =
                            cursor.lock().expect("solid band lock must not be poisoned");
                        let y0 = guard.y;
                        if y0 >= height {
                            break;
                        }
                        let y1 = (y0 + band_rows).min(height);
                        let count = (y1 - y0) * width;
                        let c_all = std::mem::take(&mut guard.colour);
                        let (c, c_rest) = c_all.split_at_mut(count);
                        guard.colour = c_rest;
                        let d_all = std::mem::take(&mut guard.depth);
                        let (d, d_rest) = d_all.split_at_mut(count);
                        guard.depth = d_rest;
                        let n_all = std::mem::take(&mut guard.normals);
                        let (n, n_rest) = n_all.split_at_mut(count);
                        guard.normals = n_rest;
                        let o_all = std::mem::take(&mut guard.owner);
                        let (o, o_rest) = o_all.split_at_mut(count);
                        guard.owner = o_rest;
                        guard.y = y1;
                        (y0, y1, c, d, n, o)
                    };
                    render_solid_band(rig, projection, bodies, y0, y1, c, d, n, o);
                });
            }
        });
    }
    let mut body_pixels = Vec::new();
    for py in 0..height {
        for px in 0..width {
            if owner[py * width + px] != usize::MAX {
                body_pixels.push((px, py));
            }
        }
    }
    SolidScene {
        colour,
        depth,
        normals,
        owner,
        body_pixels,
    }
}

fn screen_bodies(rig: &[RigFixture], projection: &Projection) -> Vec<ScreenBody> {
    let width = projection.width;
    let height = projection.height;
    let mut bodies = Vec::new();
    for (fixture_index, fixture) in rig.iter().enumerate() {
        let centre = Vec3::new(fixture.position.x, fixture.position.y, fixture.position.z);
        let min = centre - BODY_HALF;
        let max = centre + BODY_HALF;
        let corners = box_corners(centre);
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut clipped = false;
        for corner in corners {
            match projection.project_normalized(corner) {
                Some((nx, ny)) => {
                    let sx = (nx * width as f64) as f32;
                    let sy = (ny * height as f64) as f32;
                    min_x = min_x.min(sx);
                    max_x = max_x.max(sx);
                    min_y = min_y.min(sy);
                    max_y = max_y.max(sy);
                }
                None => clipped = true,
            }
        }
        if clipped {
            bodies.push(ScreenBody {
                fixture_index,
                min,
                max,
                x0: 0,
                x1: width - 1,
                y0: 0,
                y1: height - 1,
            });
            continue;
        }
        if max_x < 0.0 || max_y < 0.0 || min_x > width as f32 || min_y > height as f32 {
            continue;
        }
        let x0 = (min_x.floor() as i64 - 1).clamp(0, width as i64 - 1) as usize;
        let x1 = (max_x.ceil() as i64 + 1).clamp(0, width as i64 - 1) as usize;
        let y0 = (min_y.floor() as i64 - 1).clamp(0, height as i64 - 1) as usize;
        let y1 = (max_y.ceil() as i64 + 1).clamp(0, height as i64 - 1) as usize;
        if x0 <= x1 && y0 <= y1 {
            bodies.push(ScreenBody {
                fixture_index,
                min,
                max,
                x0,
                x1,
                y0,
                y1,
            });
        }
    }
    bodies
}

#[allow(clippy::too_many_arguments)]
fn render_solid_band(
    rig: &[RigFixture],
    projection: &Projection,
    bodies: &[ScreenBody],
    band_y0: usize,
    band_y1: usize,
    colour: &mut [[f64; 3]],
    depth: &mut [f64],
    normals: &mut [Vec3],
    owner: &mut [usize],
) {
    let width = projection.width;
    let height = projection.height;
    let rows = band_y1 - band_y0;
    let palette = Palette::new();
    let origin = projection.origin;
    let forward = projection.forward;
    let tan_half = projection.tan_half;

    for local_y in 0..rows {
        let py = band_y0 + local_y;
        let mut ray = projection.row_ray(0, py);
        for px in 0..width {
            let index = local_y * width + px;
            colour[index] = palette.background;
            depth[index] = f64::INFINITY;
            normals[index] = Vec3::Z;
            owner[index] = usize::MAX;
            if ray.z < -1e-6 {
                let distance = -origin.z / ray.z;
                if distance > NEAR_PLANE && distance.is_finite() {
                    let point = origin + ray * distance;
                    let footprint =
                        (distance * 2.0 * tan_half / height as f64 / (-ray.z).max(0.15))
                            .clamp(0.0005, 0.35);
                    colour[index] = floor_colour(point, footprint, &palette);
                    depth[index] = distance;
                }
            }
            ray = ray + projection.x_step;
        }
    }

    for body in bodies {
        if body.y1 < band_y0 || body.y0 >= band_y1 {
            continue;
        }
        let fixture = &rig[body.fixture_index];
        let tint = fixture.color_linear;
        let rows_start = body.y0.max(band_y0);
        let rows_end = (body.y1 + 1).min(band_y1);
        for py in rows_start..rows_end {
            let local_y = py - band_y0;
            let mut ray = projection.row_ray(body.x0, py);
            for px in body.x0..=body.x1 {
                if let Some((distance, normal)) = intersect_box(origin, ray, body.min, body.max) {
                    let index = local_y * width + px;
                    if distance > NEAR_PLANE && distance < depth[index] {
                        depth[index] = distance;
                        normals[index] = normal;
                        owner[index] = body.fixture_index;
                        let shade = 0.65 + 0.35 * (-normal.dot(forward)).max(0.0);
                        colour[index] = [
                            (0.045 + tint[0] * 0.04) * shade,
                            (0.050 + tint[1] * 0.04) * shade,
                            (0.060 + tint[2] * 0.04) * shade,
                        ];
                    }
                }
                ray = ray + projection.x_step;
            }
        }
    }
}

/// Ground colour with thin, anti-aliased one-metre lines and a quiet origin
/// cross. `footprint` is the approximate world size of one pixel on the floor.
fn floor_colour(point: Vec3, footprint: f64, palette: &Palette) -> [f64; 3] {
    if point.x < GROUND_MIN || point.x > GROUND_MAX || point.y < GROUND_MIN || point.y > GROUND_MAX
    {
        return palette.ground;
    }
    let footprint = footprint.max(1e-4);
    let inv_footprint = 1.0 / footprint;
    let half_pixel = footprint * 0.5;
    let near_x = grid_distance(point.x);
    let near_y = grid_distance(point.y);
    let grid_limit = GRID_HALF_WIDTH + half_pixel;
    let line_x = if near_x < grid_limit {
        ((grid_limit - near_x) * inv_footprint).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let line_y = if near_y < grid_limit {
        ((grid_limit - near_y) * inv_footprint).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut colour = if line_x > 0.0 || line_y > 0.0 {
        mix(palette.ground, palette.grid, line_x.max(line_y))
    } else {
        palette.ground
    };

    let arm = 0.24;
    let cross_limit = GRID_HALF_WIDTH * 1.25 + half_pixel;
    let mut cross = 0.0_f64;
    if near_x < cross_limit && point.y.abs() < arm + half_pixel {
        let coverage = ((cross_limit - near_x) * inv_footprint).clamp(0.0, 1.0);
        let segment = ((arm + half_pixel - point.y.abs()) * inv_footprint).clamp(0.0, 1.0);
        cross = cross.max(coverage * segment);
    }
    if near_y < cross_limit && point.x.abs() < arm + half_pixel {
        let coverage = ((cross_limit - near_y) * inv_footprint).clamp(0.0, 1.0);
        let segment = ((arm + half_pixel - point.x.abs()) * inv_footprint).clamp(0.0, 1.0);
        cross = cross.max(coverage * segment);
    }
    if cross > 0.0 {
        colour = mix(colour, palette.centre, cross);
    }
    colour
}

fn grid_distance(value: f64) -> f64 {
    (value - (value / GRID_STEP).round() * GRID_STEP).abs()
}

#[cfg(test)]
fn line_coverage(distance: f64, half_width: f64, footprint: f64) -> f64 {
    ((half_width + footprint * 0.5 - distance) / footprint).clamp(0.0, 1.0)
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Convex screen polygon in normalised tile coordinates, from 0 to 1.
struct Hull2D {
    points: Vec<(f64, f64)>,
}

impl Hull2D {
    fn screen() -> Self {
        Self {
            points: vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
        }
    }

    fn bbox(&self) -> (f64, f64, f64, f64) {
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for (x, y) in &self.points {
            min_x = min_x.min(*x);
            max_x = max_x.max(*x);
            min_y = min_y.min(*y);
            max_y = max_y.max(*y);
        }
        (min_x, min_y, max_x, max_y)
    }
}

struct PreparedBeam {
    fixture_index: usize,
    model: BeamModel,
    colour_beam: Vec3,
    dimmer: f64,
    gobo: Option<&'static GoboMask>,
    shaft_hull: Hull2D,
    shaft_bbox: (f64, f64, f64, f64),
    surface_spans: Option<BeamSpans>,
    volume_spans: BeamSpans,
}

/// Per-row horizontal spans of a projected polygon in one pixel grid.
struct BeamSpans {
    y0: usize,
    spans: Vec<(usize, usize)>,
}

impl BeamSpans {
    fn empty() -> Self {
        Self {
            y0: 0,
            spans: Vec::new(),
        }
    }

    fn span(&self, py: usize) -> Option<(usize, usize)> {
        let index = py.checked_sub(self.y0)?;
        let (x0, x1) = *self.spans.get(index)?;
        (x0 <= x1).then_some((x0, x1))
    }
}

fn hull_spans(hull: &Hull2D, width: usize, height: usize) -> Option<BeamSpans> {
    if width == 0 || height == 0 || hull.points.len() < 3 {
        return None;
    }
    let (min_x, min_y, max_x, max_y) = hull.bbox();
    if max_x < 0.0 || min_x > 1.0 || max_y < 0.0 || min_y > 1.0 {
        return None;
    }
    let y_start = ((min_y * height as f64).floor() as i64 - 2).clamp(0, height as i64 - 1);
    let y_end = ((max_y * height as f64).ceil() as i64 + 2).clamp(0, height as i64 - 1);
    let y_start = y_start as usize;
    let y_end = y_end as usize;
    let mut spans = Vec::with_capacity(y_end - y_start + 1);
    let mut any = false;
    for py in y_start..=y_end {
        let yc = (py as f64 + 0.5) / height as f64;
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for index in 0..hull.points.len() {
            let a = hull.points[index];
            let b = hull.points[(index + 1) % hull.points.len()];
            let crosses = (a.1 <= yc && b.1 > yc) || (b.1 <= yc && a.1 > yc);
            if crosses {
                let t = (yc - a.1) / (b.1 - a.1);
                let x = a.0 + (b.0 - a.0) * t;
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        if lo.is_finite() && hi.is_finite() {
            let x0 = ((lo * width as f64 - 2.0).floor() as i64).clamp(0, width as i64 - 1);
            let x1 = ((hi * width as f64 + 2.0).ceil() as i64).clamp(0, width as i64 - 1);
            spans.push((x0 as usize, x1 as usize));
            any = true;
        } else {
            spans.push((usize::MAX, 0));
        }
    }
    any.then_some(BeamSpans { y0: y_start, spans })
}

fn convex_hull(points: &mut Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
    if points.len() <= 2 {
        return points.clone();
    }
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut lower: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for &point in points.iter() {
        while lower.len() >= 2
            && cross(lower[lower.len() - 2], lower[lower.len() - 1], point) <= 0.0
        {
            lower.pop();
        }
        lower.push(point);
    }
    let mut upper: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for &point in points.iter().rev() {
        while upper.len() >= 2
            && cross(upper[upper.len() - 2], upper[upper.len() - 1], point) <= 0.0
        {
            upper.pop();
        }
        upper.push(point);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

#[derive(Clone, Copy)]
struct HullQuality {
    rings: &'static [f64],
    shaft_segments: usize,
    floor_segments: usize,
}

const HULL_NORMAL: HullQuality = HullQuality {
    rings: &[
        0.03, 0.08, 0.15, 0.24, 0.34, 0.45, 0.56, 0.67, 0.78, 0.88, 0.95, 1.0,
    ],
    shaft_segments: 48,
    floor_segments: 48,
};
const HULL_MEDIUM: HullQuality = HullQuality {
    rings: &[0.035, 0.09, 0.17, 0.28, 0.41, 0.55, 0.69, 0.83, 0.93, 1.0],
    shaft_segments: 24,
    floor_segments: 24,
};
const HULL_COARSE: HullQuality = HullQuality {
    rings: &[0.05, 0.12, 0.24, 0.4, 0.58, 0.76, 0.9, 1.0],
    shaft_segments: 12,
    floor_segments: 12,
};

fn hull_quality(rig_len: usize) -> HullQuality {
    if rig_len > 1024 {
        HULL_COARSE
    } else if rig_len > 256 {
        HULL_MEDIUM
    } else {
        HULL_NORMAL
    }
}

fn circle_circumscribe(segments: usize) -> f64 {
    1.0 / (std::f64::consts::PI / segments.max(3) as f64).cos()
}

/// Cached unit circle samples for every supported hull quality. Building the
/// tables once avoids sin/cos work for every beam.
fn ring_samples(segments: usize) -> &'static [(f64, f64)] {
    static TABLES: OnceLock<BTreeMap<usize, Vec<(f64, f64)>>> = OnceLock::new();
    let tables = TABLES.get_or_init(|| {
        let mut map = BTreeMap::new();
        for count in [12usize, 24, 48] {
            let samples = (0..count)
                .map(|index| {
                    let (sin_a, cos_a) =
                        (std::f64::consts::TAU * index as f64 / count as f64).sin_cos();
                    (cos_a, sin_a)
                })
                .collect::<Vec<_>>();
            map.insert(count, samples);
        }
        map
    });
    tables
        .get(&segments)
        .expect("hull quality uses a cached ring size")
        .as_slice()
}

/// Axial length that safely contains the whole visible cone down to the floor.
/// A tilted cone reaches the floor farther on its upstage side than on its
/// axis, so stopping at the axis floor hit would cut off part of the shaft.
fn shaft_hull_end(model: BeamModel) -> f64 {
    if model.floor_hit.is_some() {
        let vertical = (1.0 - model.direction.z * model.direction.z)
            .max(0.0)
            .sqrt();
        let outer_k = model.tan_half_angle * OUTER_SUPPORT_FACTOR;
        // The upper edge of the cone stays above the floor longer than the
        // axis, so subtract its upward reach from the axis descent.
        let descent = -model.direction.z - outer_k * vertical;
        if descent <= 1e-9 {
            return BEAM_REACH;
        }
        let upper = (model.apex.z / descent).clamp(0.05, BEAM_REACH);
        let height = |axial: f64| -> f64 {
            let radius = axial * model.tan_half_angle * (1.0 + model.radial_softness(axial));
            model.apex.z + axial * model.direction.z + radius * vertical
        };
        if height(BEAM_REACH) >= 0.0 {
            return BEAM_REACH;
        }
        // Sample once, then bisect the last crossing of the floor. This keeps
        // the hull just large enough to contain the visible far side.
        let probes = 16;
        let mut last_above = 0.0_f64;
        let mut first_below = upper;
        for probe in 0..=probes {
            let axial = upper * probe as f64 / probes as f64;
            if height(axial) >= 0.0 {
                last_above = axial;
            } else {
                first_below = axial;
                break;
            }
        }
        for _ in 0..6 {
            let mid = 0.5 * (last_above + first_below);
            if height(mid) >= 0.0 {
                last_above = mid;
            } else {
                first_below = mid;
            }
        }
        return (last_above + 0.01 * upper).clamp(0.05, BEAM_REACH);
    }
    BEAM_REACH
}

fn shaft_hull(model: BeamModel, projection: &Projection, quality: HullQuality) -> Option<Hull2D> {
    let segments = quality.shaft_segments;
    let table = ring_samples(segments);
    let mut points = Vec::with_capacity(1 + quality.rings.len() * segments);
    let Some(apex) = projection.project_normalized(model.apex) else {
        return Some(Hull2D::screen());
    };
    points.push(apex);
    let end = shaft_hull_end(model);
    let circumscribe = circle_circumscribe(segments);
    for &fraction in quality.rings {
        let axial = end * fraction;
        let outer_radius = axial * model.tan_half_angle * (1.0 + model.radial_softness(axial));
        // The extra 2 % and 2 cm keep chords between sample rings and convex
        // hull vertices outside the curved outer envelope.
        let radius = outer_radius * circumscribe * 1.02 + 0.02;
        let centre = model.apex + model.direction * axial;
        for &(cos_a, sin_a) in table {
            let point =
                centre + model.tangent * (cos_a * radius) + model.bitangent * (sin_a * radius);
            let Some(screen) = projection.project_normalized(point) else {
                return Some(Hull2D::screen());
            };
            points.push(screen);
        }
    }
    let hull = convex_hull(&mut points);
    if hull.len() < 3 {
        return Some(Hull2D::screen());
    }
    let normalized = hull;
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (x, y) in &normalized {
        min_x = min_x.min(*x);
        max_x = max_x.max(*x);
        min_y = min_y.min(*y);
        max_y = max_y.max(*y);
    }
    if max_x < -0.02 || min_x > 1.02 || max_y < -0.02 || min_y > 1.02 {
        return None;
    }
    Some(Hull2D { points: normalized })
}

/// Screen hull of the floor pool, expanded to include the soft edge halo.
/// Open or very shallow floor conics fall back to the full shaft hull.
fn floor_pool_hull(
    model: BeamModel,
    projection: &Projection,
    quality: HullQuality,
) -> Option<Hull2D> {
    let segments = quality.floor_segments;
    let table = ring_samples(segments);
    // Softness is V-shaped around focus, so its maximum on an axial range is
    // at one endpoint. Scan the outer cone footprint to find the axial range,
    // then bound the whole soft floor boundary with that maximum softness.
    let scan_table = ring_samples(48);
    let tan_outer = model.tan_half_angle * OUTER_SUPPORT_FACTOR;
    let mut min_axial = f64::INFINITY;
    let mut max_axial = 0.0_f64;
    for &(cos_a, sin_a) in scan_table {
        let offset = model.tangent * (cos_a * tan_outer) + model.bitangent * (sin_a * tan_outer);
        let direction = (model.direction + offset).normalized()?;
        if direction.z >= -1e-6 {
            return None;
        }
        let distance = model.apex.z / -direction.z;
        if !distance.is_finite() || distance <= 0.0 {
            return None;
        }
        let point = model.apex + direction * distance;
        let axial = (point - model.apex).dot(model.direction);
        if axial <= 0.0 || axial > BEAM_REACH {
            return None;
        }
        min_axial = min_axial.min(axial);
        max_axial = max_axial.max(axial);
    }
    let max_softness = model
        .radial_softness(min_axial)
        .max(model.radial_softness(max_axial));
    let radial_scale = (1.0 + max_softness + 0.02).min(OUTER_SUPPORT_FACTOR);
    let tan_radius = model.tan_half_angle * radial_scale * circle_circumscribe(segments);
    let mut points = Vec::with_capacity(segments);
    for &(cos_a, sin_a) in table {
        let offset = model.tangent * (cos_a * tan_radius) + model.bitangent * (sin_a * tan_radius);
        let direction = (model.direction + offset).normalized()?;
        if direction.z >= -1e-6 {
            return None;
        }
        let distance = model.apex.z / -direction.z;
        if !distance.is_finite() || distance <= 0.0 {
            return None;
        }
        let point = model.apex + direction * distance;
        if (point - model.apex).dot(model.direction) > BEAM_REACH {
            return None;
        }
        let screen = projection.project_normalized(point)?;
        points.push(screen);
    }
    let hull = convex_hull(&mut points);
    if hull.len() < 3 {
        return None;
    }
    Some(Hull2D { points: hull })
}

fn volume_size(width: usize, height: usize, beams: usize) -> (usize, usize) {
    let scale = match beams {
        0..=4 => 1.0,
        5..=16 => 0.75,
        17..=64 => 0.32,
        65..=256 => 0.22,
        257..=1024 => 0.13,
        1025..=2048 => 0.09,
        _ => 0.05,
    };
    (
        ((width as f64 * scale).round() as usize).max(1),
        ((height as f64 * scale).round() as usize).max(1),
    )
}

/// Floor pools stay at full display resolution for normal rigs. Very large rigs
/// scale the surface-light buffer down so the viewer stays responsive.
fn surface_size(width: usize, height: usize, beams: usize) -> (usize, usize) {
    let scale = match beams {
        0..=256 => 1.0,
        257..=1024 => 0.34,
        1025..=2048 => 0.22,
        _ => 0.12,
    };
    (
        ((width as f64 * scale).round() as usize).max(1),
        ((height as f64 * scale).round() as usize).max(1),
    )
}

fn volume_samples(beams: usize) -> usize {
    if beams <= 4 {
        6
    } else if beams <= 16 {
        5
    } else if beams <= 64 {
        3
    } else if beams <= 256 {
        2
    } else {
        1
    }
}

fn prepare_beam(
    fixture: &RigFixture,
    index: usize,
    projection: &Projection,
    quality: HullQuality,
) -> Option<PreparedBeam> {
    if fixture.error.is_some()
        || fixture.dimmer <= 0.001
        || fixture.position.z <= 0.0
        || fixture
            .color_linear
            .iter()
            .all(|channel| *channel <= 0.0001)
    {
        return None;
    }
    let optics = BeamOptics {
        focus_near_m: fixture.optics.focus_near_m,
        focus_far_m: fixture.optics.focus_far_m,
        aperture_m: fixture.optics.aperture_m,
    };
    let model = beam_model(
        Vec3::new(fixture.position.x, fixture.position.y, fixture.position.z),
        fixture.pan_degrees,
        fixture.tilt_degrees,
        fixture.beam_degrees,
        fixture.focus,
        optics,
    )?;
    let hull = shaft_hull(model, projection, quality)?;
    let bbox = hull.bbox();
    Some(PreparedBeam {
        fixture_index: index,
        model,
        colour_beam: Vec3::new(
            fixture.color_linear[0],
            fixture.color_linear[1],
            fixture.color_linear[2],
        ),
        dimmer: fixture.dimmer.clamp(0.0, 1.0),
        gobo: fixture.gobo.as_deref().and_then(gobo_mask),
        shaft_hull: hull,
        shaft_bbox: bbox,
        surface_spans: None,
        volume_spans: BeamSpans::empty(),
    })
}

fn render_light(rig: &[RigFixture], projection: &Projection, solid: &SolidScene) -> LightImage {
    let width = projection.width;
    let height = projection.height;
    let pixels = width * height;
    let camera = projection.camera;
    let quality = hull_quality(rig.len());
    let threads = worker_count(height, pixels);
    let mut beams: Vec<PreparedBeam> = if threads <= 1 || rig.len() < 8 {
        rig.iter()
            .enumerate()
            .filter_map(|(index, fixture)| prepare_beam(fixture, index, projection, quality))
            .collect()
    } else {
        let next = AtomicUsize::new(0);
        let chunk_size = (rig.len() / (threads * 4)).clamp(1, 256);
        let mut parts: Vec<Vec<PreparedBeam>> = Vec::with_capacity(threads);
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                let next = &next;
                handles.push(scope.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let start = next.fetch_add(chunk_size, Ordering::Relaxed);
                        if start >= rig.len() {
                            break;
                        }
                        let end = (start + chunk_size).min(rig.len());
                        for (offset, fixture) in rig[start..end].iter().enumerate() {
                            if let Some(beam) =
                                prepare_beam(fixture, start + offset, projection, quality)
                            {
                                local.push(beam);
                            }
                        }
                    }
                    local
                }));
            }
            for handle in handles {
                parts.push(handle.join().expect("beam preparation must not panic"));
            }
        });
        let mut all: Vec<PreparedBeam> = parts.into_iter().flatten().collect();
        all.sort_by_key(|beam| beam.fixture_index);
        all
    };

    let (surface_width, surface_height) = surface_size(width, height, beams.len());
    let (volume_width, volume_height) = volume_size(width, height, beams.len());
    if !beams.is_empty() {
        let beam_count = beams.len();
        let span_bands = (beam_count / (threads * 8)).clamp(1, 32);
        parallel_bands_mut(
            &mut beams,
            1,
            beam_count,
            threads,
            span_bands,
            |band, _, _| {
                for beam in band {
                    beam.surface_spans = if beam.model.floor_hit.is_some() {
                        floor_pool_hull(beam.model, projection, quality)
                            .as_ref()
                            .and_then(|floor| hull_spans(floor, surface_width, surface_height))
                            .or_else(|| hull_spans(&beam.shaft_hull, surface_width, surface_height))
                    } else {
                        None
                    };
                    beam.volume_spans = hull_spans(&beam.shaft_hull, volume_width, volume_height)
                        .unwrap_or_else(BeamSpans::empty);
                }
            },
        );
    }

    let band_rows = (height / (threads * 3)).clamp(12, 48);
    let fine_rows = (surface_height / (threads * 4)).clamp(4, 12);
    let scaled_surface = surface_width != width || surface_height != height;
    let surface_light = if beams.is_empty() {
        vec![[0.0_f64; 3]; pixels]
    } else {
        let scaled_projection = scaled_surface.then(|| {
            Projection::scaled(
                camera,
                surface_width,
                surface_height,
                projection.tan_half,
                projection.aspect,
            )
        });
        let scaled_depth = scaled_surface
            .then(|| downsample_depth(&solid.depth, width, height, surface_width, surface_height));
        let scaled_owner = scaled_surface
            .then(|| downsample_owner(&solid.owner, width, height, surface_width, surface_height));
        let surface_projection = scaled_projection.as_ref().unwrap_or(projection);
        let surface_depth = scaled_depth.as_deref().unwrap_or(&solid.depth);
        let surface_owner = scaled_owner.as_deref().unwrap_or(&solid.owner);
        let render_body = !scaled_surface && beams.len() <= BODY_SURFACE_VIEW_LIMIT;
        let mut surface = vec![[0.0_f64; 3]; surface_width * surface_height];
        parallel_bands_mut(
            &mut surface,
            surface_width,
            surface_height,
            threads,
            fine_rows,
            |band, y0, y1| {
                render_surface_band_into(
                    surface_projection,
                    surface_depth,
                    surface_owner,
                    &beams,
                    band,
                    y0,
                    y1,
                );
                if render_body {
                    render_body_surface_into(projection, solid, &beams, band, y0, y1);
                }
            },
        );
        surface
    };

    let volume_light = if beams.is_empty() {
        Vec::new()
    } else {
        let volume_projection = Projection::scaled(
            camera,
            volume_width,
            volume_height,
            projection.tan_half,
            projection.aspect,
        );
        let volume_depth =
            downsample_depth(&solid.depth, width, height, volume_width, volume_height);
        let samples = volume_samples(beams.len());
        let vthreads = if volume_width * volume_height < 512 {
            1
        } else {
            threads.min(volume_height.max(1))
        };
        let vband_rows = (volume_height / (vthreads * 4)).clamp(4, 12);
        let mut volume = vec![[0.0_f64; 3]; volume_width * volume_height];
        parallel_bands_mut(
            &mut volume,
            volume_width,
            volume_height,
            vthreads,
            vband_rows,
            |band, y0, y1| {
                render_volume_band_into(
                    &volume_projection,
                    &volume_depth,
                    &beams,
                    samples,
                    band,
                    y0,
                    y1,
                );
            },
        );
        volume
    };

    let volume_spans: Vec<(usize, usize)> = if volume_light.is_empty() {
        Vec::new()
    } else {
        (0..volume_height)
            .map(|y| {
                let row = &volume_light[y * volume_width..(y + 1) * volume_width];
                let mut min_x = usize::MAX;
                let mut max_x = 0usize;
                for (x, pixel) in row.iter().enumerate() {
                    if pixel[0] > 1e-9 || pixel[1] > 1e-9 || pixel[2] > 1e-9 {
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                    }
                }
                (min_x, max_x)
            })
            .collect()
    };
    let mut image_pixels = vec![[0u8; 4]; pixels];
    parallel_bands_mut(
        &mut image_pixels,
        width,
        height,
        threads,
        band_rows,
        |band, y0, y1| {
            tone_map_band_into(
                projection,
                solid,
                &surface_light,
                surface_width,
                surface_height,
                &volume_light,
                volume_width,
                volume_height,
                &volume_spans,
                band,
                y0,
                y1,
            );
        },
    );
    LightImage {
        width,
        height,
        pixels: image_pixels,
    }
}

fn downsample_depth(
    depth: &[f64],
    width: usize,
    height: usize,
    target_width: usize,
    target_height: usize,
) -> Vec<f64> {
    let mut out = vec![f64::INFINITY; target_width * target_height];
    for y in 0..target_height {
        let source_y = (((y as f64 + 0.5) / target_height as f64) * height as f64) as usize;
        let source_y = source_y.min(height - 1);
        for x in 0..target_width {
            let source_x = (((x as f64 + 0.5) / target_width as f64) * width as f64) as usize;
            let source_x = source_x.min(width - 1);
            out[y * target_width + x] = depth[source_y * width + source_x];
        }
    }
    out
}

fn downsample_owner(
    owner: &[usize],
    width: usize,
    height: usize,
    target_width: usize,
    target_height: usize,
) -> Vec<usize> {
    let mut out = vec![usize::MAX; target_width * target_height];
    for y in 0..target_height {
        let source_y = (((y as f64 + 0.5) / target_height as f64) * height as f64) as usize;
        let source_y = source_y.min(height - 1);
        for x in 0..target_width {
            let source_x = (((x as f64 + 0.5) / target_width as f64) * width as f64) as usize;
            let source_x = source_x.min(width - 1);
            out[y * target_width + x] = owner[source_y * width + source_x];
        }
    }
    out
}

fn render_surface_band_into(
    projection: &Projection,
    depth: &[f64],
    owner: &[usize],
    beams: &[PreparedBeam],
    light: &mut [[f64; 3]],
    band_y0: usize,
    band_y1: usize,
) {
    let width = projection.width;
    let camera_origin = projection.origin;
    let x_step = projection.x_step;

    for beam in beams {
        let Some(spans) = &beam.surface_spans else {
            continue;
        };
        let row_start = spans.y0.max(band_y0);
        let row_end = (spans.y0 + spans.spans.len()).min(band_y1);
        if row_start >= row_end {
            continue;
        }
        let model = beam.model;
        let colour = beam.colour_beam;
        let dimmer = beam.dimmer;
        let gobo = beam.gobo;
        for py in row_start..row_end {
            let Some((sx0, sx1)) = spans.span(py) else {
                continue;
            };
            let mut ray = projection.row_ray(sx0, py);
            for px in sx0..=sx1 {
                let index = py * width + px;
                if depth[index].is_finite() && owner[index] == usize::MAX {
                    let local_index = (py - band_y0) * width + px;
                    let point = camera_origin + ray * depth[index];
                    let rel = point - model.apex;
                    let axial = rel.dot(model.direction);
                    let perpendicular = rel - model.direction * axial;
                    if let Some((_, edge_gobo)) =
                        beam_edge_and_gobo(model, gobo, perpendicular, axial)
                    {
                        let attenuation = 1.0 / (1.0 + 0.015 * axial * axial);
                        let gain = SURFACE_GAIN
                            * edge_gobo
                            * attenuation
                            * dimmer
                            * gain_for_distance(axial);
                        light[local_index][0] += colour.x * gain;
                        light[local_index][1] += colour.y * gain;
                        light[local_index][2] += colour.z * gain;
                    }
                }
                ray = ray + x_step;
            }
        }
    }
}

fn render_body_surface_into(
    projection: &Projection,
    solid: &SolidScene,
    beams: &[PreparedBeam],
    light: &mut [[f64; 3]],
    band_y0: usize,
    band_y1: usize,
) {
    if solid.body_pixels.is_empty() {
        return;
    }
    let width = projection.width;
    let height = projection.height;
    let start = solid.body_pixels.partition_point(|&(_, py)| py < band_y0);
    let end = solid.body_pixels.partition_point(|&(_, py)| py < band_y1);
    let body_pixels = &solid.body_pixels[start..end];
    if body_pixels.is_empty() {
        return;
    }
    let origin = projection.origin;
    for beam in beams {
        let (min_x, min_y, max_x, max_y) = beam.shaft_bbox;
        let model = beam.model;
        let colour = beam.colour_beam;
        let dimmer = beam.dimmer;
        let gobo = beam.gobo;
        for &(px, py) in body_pixels {
            let nx = (px as f64 + 0.5) / width as f64;
            let ny = (py as f64 + 0.5) / height as f64;
            if nx < min_x - 0.01 || nx > max_x + 0.01 || ny < min_y - 0.01 || ny > max_y + 0.01 {
                continue;
            }
            let index = py * width + px;
            if solid.owner[index] == beam.fixture_index {
                continue;
            }
            let depth = solid.depth[index];
            if !depth.is_finite() {
                continue;
            }
            let ray = projection.row_ray(px, py);
            let point = origin + ray * depth;
            let rel = point - model.apex;
            let axial = rel.dot(model.direction);
            let perpendicular = rel - model.direction * axial;
            let Some((_, edge_gobo)) = beam_edge_and_gobo(model, gobo, perpendicular, axial) else {
                continue;
            };
            let facing = surface_facing(solid.normals[index], model.direction);
            let attenuation = 1.0 / (1.0 + 0.015 * axial * axial);
            let gain = BODY_SURFACE_GAIN
                * facing
                * edge_gobo
                * attenuation
                * dimmer
                * gain_for_distance(axial);
            let local_index = (py - band_y0) * width + px;
            light[local_index][0] += colour.x * gain;
            light[local_index][1] += colour.y * gain;
            light[local_index][2] += colour.z * gain;
        }
    }
}

fn render_volume_band_into(
    projection: &Projection,
    depth: &[f64],
    beams: &[PreparedBeam],
    samples: usize,
    light: &mut [[f64; 3]],
    band_y0: usize,
    band_y1: usize,
) {
    let width = projection.width;
    let camera_origin = projection.origin;
    let x_step = projection.x_step;
    let quadrature = gauss_legendre(samples);

    for beam in beams {
        let spans = &beam.volume_spans;
        let row_start = spans.y0.max(band_y0);
        let row_end = (spans.y0 + spans.spans.len()).min(band_y1);
        if row_start >= row_end {
            continue;
        }
        let model = beam.model;
        let colour = beam.colour_beam;
        let dimmer = beam.dimmer;
        let gobo = beam.gobo;
        let w = camera_origin - model.apex;
        let w_ax = w.dot(model.direction);
        let w_perp = w - model.direction * w_ax;
        let w_perp2 = w_perp.dot(w_perp);
        let k2 = model.tan_half_angle * model.tan_half_angle;
        let outer_k2 = k2 * OUTER_SUPPORT_FACTOR * OUTER_SUPPORT_FACTOR;
        let qc_outer = w_perp2 - outer_k2 * w_ax * w_ax;
        for py in row_start..row_end {
            let Some((sx0, sx1)) = spans.span(py) else {
                continue;
            };
            let mut ray = projection.row_ray(sx0, py);
            for px in sx0..=sx1 {
                let index = py * width + px;
                let r_ax = ray.dot(model.direction);
                let r_perp = ray - model.direction * r_ax;
                let r_perp2 = r_perp.dot(r_perp);
                let w_dot_r = w_perp.dot(r_perp);
                let qa_outer = r_perp2 - outer_k2 * r_ax * r_ax;
                let qb_outer = 2.0 * (w_dot_r - outer_k2 * w_ax * r_ax);
                if let Some(outer) = cone_ray_interval(qa_outer, qb_outer, qc_outer, w_ax, r_ax) {
                    let support = RaySupport {
                        model,
                        w_ax,
                        r_ax,
                        w_perp2,
                        w_dot_r,
                        r_perp2,
                        k2,
                    };
                    if let Some((t0, t1)) = support.interval(outer) {
                        let t_start = t0.max(NEAR_PLANE);
                        let mut t_end = t1;
                        if depth[index].is_finite() {
                            t_end = t_end.min(depth[index] - 0.002);
                        }
                        if t_end > t_start {
                            let mid = 0.5 * (t_start + t_end);
                            let half = 0.5 * (t_end - t_start);
                            let mut sum = [0.0_f64; 3];
                            for &(node, quadrature_weight) in quadrature {
                                let t = mid + half * node;
                                let axial = w_ax + t * r_ax;
                                let perpendicular = w_perp + r_perp * t;
                                let Some((radial, edge_gobo)) =
                                    beam_edge_and_gobo(model, gobo, perpendicular, axial)
                                else {
                                    continue;
                                };
                                let falloff = 1.0 / (1.0 + 0.02 * axial * axial);
                                let profile = edge_gobo * (1.0 - 0.35 * radial.min(1.0).powi(2));
                                let weight = profile
                                    * falloff
                                    * half
                                    * quadrature_weight
                                    * VOLUME_DENSITY
                                    * dimmer;
                                sum[0] += colour.x * weight;
                                sum[1] += colour.y * weight;
                                sum[2] += colour.z * weight;
                            }
                            let local_index = (py - band_y0) * width + px;
                            light[local_index][0] += sum[0];
                            light[local_index][1] += sum[1];
                            light[local_index][2] += sum[2];
                        }
                    }
                }
                ray = ray + x_step;
            }
        }
    }
}

fn sample_bilinear_light(
    volume: &[[f64; 3]],
    width: usize,
    height: usize,
    fx: f64,
    fy: f64,
) -> [f64; 3] {
    if width == 0 || height == 0 || volume.is_empty() {
        return [0.0; 3];
    }
    let fx = fx.clamp(0.0, (width.saturating_sub(1)) as f64);
    let fy = fy.clamp(0.0, (height.saturating_sub(1)) as f64);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let tx = fx - x0 as f64;
    let ty = fy - y0 as f64;
    let top = volume[y0 * width + x0];
    let top_right = volume[y0 * width + x1];
    let bottom = volume[y1 * width + x0];
    let bottom_right = volume[y1 * width + x1];
    let mut out = [0.0; 3];
    for channel in 0..3 {
        let top_mix = top[channel] * (1.0 - tx) + top_right[channel] * tx;
        let bottom_mix = bottom[channel] * (1.0 - tx) + bottom_right[channel] * tx;
        out[channel] = top_mix * (1.0 - ty) + bottom_mix * ty;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn tone_map_band_into(
    projection: &Projection,
    solid: &SolidScene,
    surface_light: &[[f64; 3]],
    surface_width: usize,
    surface_height: usize,
    volume_light: &[[f64; 3]],
    volume_width: usize,
    volume_height: usize,
    volume_spans: &[(usize, usize)],
    pixels: &mut [[u8; 4]],
    band_y0: usize,
    band_y1: usize,
) {
    let width = projection.width;
    let height = projection.height;
    let has_volume = !volume_light.is_empty();
    let scaled_surface = surface_width != width || surface_height != height;
    let lut = srgb_lut();
    let lut_scale = (SRGB_LUT_SIZE - 1) as f64;
    let inv_width = 1.0 / width as f64;
    let inv_height = 1.0 / height as f64;
    let vx_scale = volume_width as f64 * inv_width;
    let vy_scale = volume_height as f64 * inv_height;
    let sx_scale = surface_width as f64 * inv_width;
    let sy_scale = surface_height as f64 * inv_height;
    let to_byte = |value: f64| -> u8 {
        let index = (fast_tone(value) * lut_scale + 0.5) as usize;
        lut[index & (SRGB_LUT_SIZE - 1)]
    };
    for py in band_y0..band_y1 {
        let sfy = ((py as f64 + 0.5) * sy_scale) - 0.5;
        let row = (py - band_y0) * width;
        let (vrow0, vrow1, vty, vx_min, vx_max) = if has_volume {
            let f = ((py as f64 + 0.5) * vy_scale - 0.5).clamp(0.0, (volume_height - 1) as f64);
            let y0 = f.floor() as usize;
            let y1 = (y0 + 1).min(volume_height - 1);
            let a = volume_spans.get(y0).copied().unwrap_or((usize::MAX, 0));
            let b = volume_spans.get(y1).copied().unwrap_or((usize::MAX, 0));
            (
                y0 * volume_width,
                y1 * volume_width,
                f - y0 as f64,
                a.0.min(b.0),
                a.1.max(b.1),
            )
        } else {
            (0, 0, 0.0, usize::MAX, 0)
        };
        let has_row_volume = vx_min != usize::MAX;
        if !has_row_volume && !scaled_surface {
            let start = py * width;
            if solid.depth[start..start + width]
                .iter()
                .all(|depth| !depth.is_finite())
            {
                pixels[row..row + width].fill(background_pixel());
                continue;
            }
        }
        for px in 0..width {
            let index = py * width + px;
            let base = solid.colour[index];
            let surface = if scaled_surface {
                let sfx = ((px as f64 + 0.5) * sx_scale) - 0.5;
                sample_bilinear_light(surface_light, surface_width, surface_height, sfx, sfy)
            } else {
                surface_light[index]
            };
            let volume = if has_row_volume {
                let fx = (px as f64 + 0.5) * vx_scale - 0.5;
                if fx < vx_min as f64 - 1.0 || fx > vx_max as f64 + 1.0 {
                    [0.0; 3]
                } else {
                    let fx = fx.clamp(0.0, (volume_width - 1) as f64);
                    let x0 = fx.floor() as usize;
                    let x1 = (x0 + 1).min(volume_width - 1);
                    let tx = fx - x0 as f64;
                    let top = volume_light[vrow0 + x0];
                    let top_right = volume_light[vrow0 + x1];
                    let bottom = volume_light[vrow1 + x0];
                    let bottom_right = volume_light[vrow1 + x1];
                    let mut out = [0.0; 3];
                    for channel in 0..3 {
                        let top_mix = top[channel] * (1.0 - tx) + top_right[channel] * tx;
                        let bottom_mix = bottom[channel] * (1.0 - tx) + bottom_right[channel] * tx;
                        out[channel] = top_mix * (1.0 - vty) + bottom_mix * vty;
                    }
                    out
                }
            } else {
                [0.0; 3]
            };
            pixels[row + px] = [
                to_byte(base[0] + surface[0] + volume[0]),
                to_byte(base[1] + surface[1] + volume[1]),
                to_byte(base[2] + surface[2] + volume[2]),
                255,
            ];
        }
    }
}

/// Ray data used to tighten a ray against the soft outer beam envelope.
#[derive(Clone, Copy)]
struct RaySupport {
    model: BeamModel,
    w_ax: f64,
    r_ax: f64,
    w_perp2: f64,
    w_dot_r: f64,
    r_perp2: f64,
    k2: f64,
}

impl RaySupport {
    fn margin_and_slope(self, t: f64) -> (f64, f64) {
        let axial = self.w_ax + t * self.r_ax;
        if !(axial > 0.0 && axial <= BEAM_REACH) {
            return (1.0, 0.0);
        }
        let perpendicular2 = self.w_perp2 + 2.0 * self.w_dot_r * t + self.r_perp2 * t * t;
        let (softness, softness_slope) = self.model.radial_softness_and_slope(axial);
        let factor = 1.0 + softness;
        let margin = perpendicular2 - self.k2 * axial * axial * factor * factor;
        let slope = 2.0 * (self.r_perp2 * t + self.w_dot_r)
            - self.k2
                * (2.0 * axial * self.r_ax * factor * factor
                    + 2.0 * axial * axial * factor * softness_slope * self.r_ax);
        (margin, slope)
    }

    fn margin(self, t: f64) -> f64 {
        let axial = self.w_ax + t * self.r_ax;
        if !(axial > 0.0 && axial <= BEAM_REACH) {
            return 1.0;
        }
        let perpendicular2 = self.w_perp2 + 2.0 * self.w_dot_r * t + self.r_perp2 * t * t;
        let factor = 1.0 + self.model.radial_softness(axial);
        perpendicular2 - self.k2 * axial * axial * factor * factor
    }

    /// Safeguarded Newton-bisection between one point outside the soft
    /// support (positive margin) and one inside it. The bracket always holds
    /// the true boundary; a Newton step that leaves it falls back to bisection.
    fn boundary_between(self, outside: f64, inside: f64, guess: f64) -> f64 {
        let mut out = outside;
        let mut inn = inside;
        // An outer-cone root is analytically outside the true soft support.
        // Only reach/axis clips can start inside it, so check just those cases.
        let axial_out = self.w_ax + out * self.r_ax;
        if (axial_out <= 1e-7 || axial_out >= BEAM_REACH - 1e-7) && self.margin(out) <= 0.0 {
            return out;
        }
        let low = out.min(inn);
        let high = out.max(inn);
        let mut t = if guess.is_finite() && guess > low && guess < high {
            guess
        } else {
            0.5 * (out + inn)
        };
        for _ in 0..SUPPORT_MAX_STEPS {
            let (margin, slope) = self.margin_and_slope(t);
            if margin > 0.0 {
                out = t;
            } else {
                inn = t;
            }
            let scale = 1.0 + out.abs().max(inn.abs());
            let tolerance = SUPPORT_TOLERANCE_REL * scale;
            if (inn - out).abs() <= tolerance {
                return 0.5 * (out + inn);
            }
            let low = out.min(inn);
            let high = out.max(inn);
            let step = if slope.abs() > 1e-12 {
                t - margin / slope
            } else {
                f64::NAN
            };
            let next = if step.is_finite() && step > low && step < high {
                step
            } else {
                0.5 * (out + inn)
            };
            if (next - t).abs() <= tolerance {
                return next;
            }
            t = next;
        }
        t
    }

    /// Find a point inside the soft support. The radial minimum is the common
    /// case; a probe grid and golden-section search find narrow or offset
    /// lobes when strong defocus changes the softness along a long ray.
    fn inside_seed(self, lo: f64, hi: f64, hint: f64) -> Option<f64> {
        let hint = hint.clamp(lo, hi);
        let mut best_margin = self.margin(hint);
        if best_margin <= 0.0 {
            return Some(hint);
        }
        let mut best_t = hint;
        const PROBES: usize = 8;
        for probe in 0..=PROBES {
            let t = lo + (hi - lo) * probe as f64 / PROBES as f64;
            let margin = self.margin(t);
            if margin <= 0.0 {
                return Some(t);
            }
            if margin < best_margin {
                best_margin = margin;
                best_t = t;
            }
        }
        // A narrow support dip can sit between probes when the softness
        // changes strongly along the ray. Do not pay for a search on obvious
        // misses in a nearly uniform cone.
        let best_axial = (self.w_ax + best_t * self.r_ax).max(0.05);
        let best_softness = self.model.radial_softness(best_axial);
        let best_limit = self.k2 * best_axial * best_axial * (1.0 + best_softness).powi(2);
        let relative = best_margin / best_limit.max(1e-9);
        let u0 = (self.w_ax + lo * self.r_ax).max(0.0);
        let u1 = (self.w_ax + hi * self.r_ax).max(0.0);
        let endpoint_softness = self
            .model
            .radial_softness(u0)
            .max(self.model.radial_softness(u1));
        if relative > 0.25 && endpoint_softness - best_softness < 0.2 {
            return None;
        }
        let step = (hi - lo) / PROBES as f64;
        let mut a = (best_t - step).max(lo);
        let mut b = (best_t + step).min(hi);
        const PHI: f64 = 0.618_033_988_749_894_9;
        let mut c = b - (b - a) * PHI;
        let mut d = a + (b - a) * PHI;
        let mut fc = self.margin(c);
        if fc <= 0.0 {
            return Some(c);
        }
        let mut fd = self.margin(d);
        if fd <= 0.0 {
            return Some(d);
        }
        for _ in 0..12 {
            if fc < fd {
                b = d;
                d = c;
                fd = fc;
                c = b - (b - a) * PHI;
                fc = self.margin(c);
                if fc <= 0.0 {
                    return Some(c);
                }
            } else {
                a = c;
                c = d;
                fc = fd;
                d = a + (b - a) * PHI;
                fd = self.margin(d);
                if fd <= 0.0 {
                    return Some(d);
                }
            }
        }
        None
    }

    /// Bracketed solver for the exact support of
    /// `radial <= 1 + radial_softness(axial)`. The outer cone bounds every
    /// possible support point; a seed inside the support plus a softness guess
    /// gives a fast Newton step, while each boundary keeps a positive/negative
    /// bracket so a bad step falls back to bisection instead of clipping light.
    fn interval(self, outer: (f64, f64)) -> Option<(f64, f64)> {
        let (lo, hi) = outer;
        let denominator = 2.0 * self.r_perp2 * self.w_ax - 2.0 * self.r_ax * self.w_dot_r;
        let t_min = if denominator.abs() > 1e-12 {
            (2.0 * self.r_ax * self.w_perp2 - 2.0 * self.w_dot_r * self.w_ax) / denominator
        } else {
            0.5 * (lo + hi)
        };
        let t_min = t_min.clamp(lo, hi);
        let seed = self.inside_seed(lo, hi, t_min)?;
        let seed_axial = (self.w_ax + seed * self.r_ax).max(0.0);
        let seed_softness = self.model.radial_softness(seed_axial);
        let guess = if seed_softness >= MAX_SOFTNESS - 1e-9 {
            (lo, hi)
        } else {
            let guess_k = self.model.tan_half_angle * (1.0 + seed_softness);
            let guess_k2 = guess_k * guess_k;
            let qa = self.r_perp2 - guess_k2 * self.r_ax * self.r_ax;
            let qb = 2.0 * (self.w_dot_r - guess_k2 * self.w_ax * self.r_ax);
            let qc = self.w_perp2 - guess_k2 * self.w_ax * self.w_ax;
            cone_ray_interval(qa, qb, qc, self.w_ax, self.r_ax)
                .map(|(g0, g1)| (g0.clamp(lo, hi), g1.clamp(lo, hi)))
                .unwrap_or((lo, hi))
        };
        let left = self.boundary_between(lo, seed, guess.0);
        let right = self.boundary_between(hi, seed, guess.1);
        if left.is_finite() && right.is_finite() && right > left {
            Some((left, right))
        } else {
            None
        }
    }
}

fn gauss_legendre(samples: usize) -> &'static [(f64, f64)] {
    const N1: [(f64, f64); 1] = [(0.0, 2.0)];
    const N2: [(f64, f64); 2] = [(-0.5773502691896257, 1.0), (0.5773502691896257, 1.0)];
    const N3: [(f64, f64); 3] = [
        (-0.7745966692414834, 0.5555555555555556),
        (0.0, 0.8888888888888888),
        (0.7745966692414834, 0.5555555555555556),
    ];
    const N5: [(f64, f64); 5] = [
        (-0.906179845938664, 0.2369268850561891),
        (-0.5384693101056831, 0.4786286704993665),
        (0.0, 0.5688888888888889),
        (0.5384693101056831, 0.4786286704993665),
        (0.906179845938664, 0.2369268850561891),
    ];
    const N6: [(f64, f64); 6] = [
        (-0.932469514203152, 0.1713244923791704),
        (-0.6612093864662645, 0.3607615730481386),
        (-0.2386191860831969, 0.467913934572691),
        (0.2386191860831969, 0.467913934572691),
        (0.6612093864662645, 0.3607615730481386),
        (0.932469514203152, 0.1713244923791704),
    ];
    match samples {
        1 => &N1,
        2 => &N2,
        3 => &N3,
        5 => &N5,
        _ => &N6,
    }
}

fn cone_ray_interval(qa: f64, qb: f64, qc: f64, w_ax: f64, r_ax: f64) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = if qa.abs() < 1e-10 {
        if qb.abs() < 1e-10 {
            if qc <= 0.0 {
                (0.0, f64::INFINITY)
            } else {
                return None;
            }
        } else {
            let root = -qc / qb;
            if qb > 0.0 {
                (0.0, root)
            } else {
                (root, f64::INFINITY)
            }
        }
    } else {
        let disc = qb * qb - 4.0 * qa * qc;
        if disc < 0.0 {
            return None;
        }
        let root = disc.sqrt();
        let (a, b) = ((-qb - root) / (2.0 * qa), (-qb + root) / (2.0 * qa));
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        if qa > 0.0 {
            (a, b)
        } else if qc <= 0.0 {
            (0.0, b)
        } else {
            (b, f64::INFINITY)
        }
    };
    if r_ax.abs() > 1e-10 {
        let root = -w_ax / r_ax;
        if r_ax > 0.0 {
            t0 = t0.max(root);
        } else {
            t1 = t1.min(root);
        }
        let reach = (super::BEAM_REACH - w_ax) / r_ax;
        if r_ax > 0.0 {
            t1 = t1.min(reach);
        } else {
            t0 = t0.max(reach);
        }
    } else if w_ax <= 0.0 || w_ax > super::BEAM_REACH {
        return None;
    }
    if t1 <= t0 {
        return None;
    }
    Some((t0, t1))
}

fn gain_for_distance(distance: f64) -> f64 {
    1.0 / (1.0 + 0.08 * distance)
}

fn surface_facing(normal: Vec3, beam_direction: Vec3) -> f64 {
    (-normal.dot(beam_direction)).max(0.08)
}

/// Fast highlight roll-off: a degree-7 Taylor expansion of exp(y) gives
/// `1 - 1/P(y)`, which closely matches `1 - exp(-y)` without a slow libm call.
fn fast_tone(value: f64) -> f64 {
    if !value.is_finite() || value <= 0.0 {
        return 0.0;
    }
    let y = (value * EXPOSURE).min(80.0);
    let p = 1.0
        + y * (1.0
            + y * (0.5
                + y * (1.0 / 6.0
                    + y * (1.0 / 24.0
                        + y * (1.0 / 120.0 + y * (1.0 / 720.0 + y * (1.0 / 5040.0)))))));
    1.0 - 1.0 / p
}

/// Keep the reference exponential tone curve for tests and helpers.
#[cfg(test)]
fn tone_map(value: f64) -> f64 {
    if !value.is_finite() || value <= 0.0 {
        return 0.0;
    }
    1.0 - (-(value * EXPOSURE)).exp()
}

/// sRGB lookup for toned linear values. Building it once moves the slow
/// `powf` out of the per-pixel path.
fn srgb_lut() -> &'static [u8; SRGB_LUT_SIZE] {
    static LUT: OnceLock<[u8; SRGB_LUT_SIZE]> = OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|index| {
            let tone = index as f64 / (SRGB_LUT_SIZE - 1) as f64;
            openlight_app::Rgb::from_linear([tone, tone, tone]).bytes()[0]
        })
    })
}

/// Finished background pixel, used to fill empty sky rows without tone-map
/// work for every pixel.
fn background_pixel() -> [u8; 4] {
    static PIXEL: OnceLock<[u8; 4]> = OnceLock::new();
    *PIXEL.get_or_init(|| {
        let background = Palette::new().background;
        let lut = srgb_lut();
        let scale = (SRGB_LUT_SIZE - 1) as f64;
        let byte = |value: f64| -> u8 {
            let index = (fast_tone(value) * scale + 0.5) as usize;
            lut[index & (SRGB_LUT_SIZE - 1)]
        };
        [
            byte(background[0]),
            byte(background[1]),
            byte(background[2]),
            255,
        ]
    })
}

fn srgb(r: u8, g: u8, b: u8) -> [f64; 3] {
    openlight_app::Rgb::from_bytes([r, g, b]).to_linear()
}

fn edge_profile(radius: f64, softness: f64) -> f64 {
    let outer = 1.0 + softness;
    let inner = (1.0 - softness).max(0.0);
    if radius >= outer {
        0.0
    } else if radius <= inner {
        1.0
    } else {
        let t = ((outer - radius) / (outer - inner)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Shared edge and gobo profile for floor hits, body hits and volumetric
/// samples. Keeping one function makes every surface and shaft sample use the
/// same radius, focus softness and gobo coordinates for the same world point.
fn beam_edge_and_gobo(
    model: BeamModel,
    gobo: Option<&GoboMask>,
    perpendicular: Vec3,
    axial: f64,
) -> Option<(f64, f64)> {
    if !axial.is_finite() || axial <= 0.0 || axial > BEAM_REACH {
        return None;
    }
    let axial_radius = axial * model.tan_half_angle;
    if axial_radius <= 1e-12 {
        return None;
    }
    let radial = perpendicular.length() / axial_radius;
    let edge = edge_profile(radial, model.radial_softness(axial));
    if edge <= 0.0 {
        return None;
    }
    let transmission = if gobo.is_some() {
        gobo_transmission(
            gobo,
            model,
            perpendicular,
            axial_radius.max(0.05),
            model.gobo_softness(axial),
        )
    } else {
        1.0
    };
    Some((radial, edge * transmission))
}

fn gobo_transmission(
    mask: Option<&GoboMask>,
    model: BeamModel,
    perpendicular: Vec3,
    radius_m: f64,
    blur: f64,
) -> f64 {
    let Some(mask) = mask else {
        return 1.0;
    };
    let radius = radius_m.max(0.02);
    let u = perpendicular.dot(model.tangent) / radius;
    let v = perpendicular.dot(model.bitangent) / radius;
    mask.sample_blurred(u, v, blur)
}

fn box_corners(centre: Vec3) -> [Vec3; 8] {
    [
        Vec3::new(
            centre.x - BODY_HALF.x,
            centre.y - BODY_HALF.y,
            centre.z - BODY_HALF.z,
        ),
        Vec3::new(
            centre.x + BODY_HALF.x,
            centre.y - BODY_HALF.y,
            centre.z - BODY_HALF.z,
        ),
        Vec3::new(
            centre.x + BODY_HALF.x,
            centre.y + BODY_HALF.y,
            centre.z - BODY_HALF.z,
        ),
        Vec3::new(
            centre.x - BODY_HALF.x,
            centre.y + BODY_HALF.y,
            centre.z - BODY_HALF.z,
        ),
        Vec3::new(
            centre.x - BODY_HALF.x,
            centre.y - BODY_HALF.y,
            centre.z + BODY_HALF.z,
        ),
        Vec3::new(
            centre.x + BODY_HALF.x,
            centre.y - BODY_HALF.y,
            centre.z + BODY_HALF.z,
        ),
        Vec3::new(
            centre.x + BODY_HALF.x,
            centre.y + BODY_HALF.y,
            centre.z + BODY_HALF.z,
        ),
        Vec3::new(
            centre.x - BODY_HALF.x,
            centre.y + BODY_HALF.y,
            centre.z + BODY_HALF.z,
        ),
    ]
}

fn intersect_box(origin: Vec3, direction: Vec3, min: Vec3, max: Vec3) -> Option<(f64, Vec3)> {
    let mut tmin = NEAR_PLANE;
    let mut tmax = f64::INFINITY;
    for (o, d, lo, hi) in [
        (origin.x, direction.x, min.x, max.x),
        (origin.y, direction.y, min.y, max.y),
        (origin.z, direction.z, min.z, max.z),
    ] {
        if d.abs() < 1e-10 {
            if o < lo || o > hi {
                return None;
            }
        } else {
            let a = (lo - o) / d;
            let b = (hi - o) / d;
            let (near, far) = if a <= b { (a, b) } else { (b, a) };
            tmin = tmin.max(near);
            tmax = tmax.min(far);
            if tmin > tmax {
                return None;
            }
        }
    }
    if tmin <= 0.0 || !tmin.is_finite() {
        return None;
    }
    let point = origin + direction * tmin;
    let normal = if (point.x - min.x).abs() < 1e-5 {
        Vec3::new(-1.0, 0.0, 0.0)
    } else if (point.x - max.x).abs() < 1e-5 {
        Vec3::new(1.0, 0.0, 0.0)
    } else if (point.y - min.y).abs() < 1e-5 {
        Vec3::new(0.0, -1.0, 0.0)
    } else if (point.y - max.y).abs() < 1e-5 {
        Vec3::new(0.0, 1.0, 0.0)
    } else if (point.z - min.z).abs() < 1e-5 {
        Vec3::new(0.0, 0.0, -1.0)
    } else {
        Vec3::new(0.0, 0.0, 1.0)
    };
    Some((tmin, normal))
}

fn sample_grid(alpha: &[u8], size: usize, u: f64, v: f64) -> f64 {
    if !u.is_finite() || !v.is_finite() || u < -1.0 || u > 1.0 || v < -1.0 || v > 1.0 {
        return 0.0;
    }
    let fx = ((u as f32) * 0.5 + 0.5) * (size - 1) as f32;
    let fy = ((v as f32) * 0.5 + 0.5) * (size - 1) as f32;
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(size - 1);
    let y1 = (y0 + 1).min(size - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let top = f32::from(alpha[y0 * size + x0]) * (1.0 - tx) + f32::from(alpha[y0 * size + x1]) * tx;
    let bottom =
        f32::from(alpha[y1 * size + x0]) * (1.0 - tx) + f32::from(alpha[y1 * size + x1]) * tx;
    f64::from(top * (1.0 - ty) + bottom * ty) / 255.0
}

/// 33 pre-blurred levels per gobo, from a crisp 256-pixel mask to a soft
/// blur. Coarser blurred levels stay small and cache-friendly; a finer blur
/// ladder avoids visible steps and keeps a small focus change visible.
struct GoboMask {
    levels: Vec<(usize, Vec<u8>)>,
}

impl GoboMask {
    fn sample_blurred(&self, u: f64, v: f64, blur: f64) -> f64 {
        let last = self.levels.len().saturating_sub(1);
        let position = (blur.clamp(0.0, 0.5) / 0.5) * last as f64;
        let level = ((position + 0.5).floor() as usize).min(last);
        let (size, alpha) = &self.levels[level];
        sample_grid(alpha, *size, u, v)
    }
}

fn gobo_mask(id: &str) -> Option<&'static GoboMask> {
    static MASKS: OnceLock<BTreeMap<&'static str, GoboMask>> = OnceLock::new();
    let masks = MASKS.get_or_init(|| {
        let mut map = BTreeMap::new();
        for pattern in ["breakup", "dots", "star", "ring", "slit"] {
            map.insert(pattern, build_gobo(pattern));
        }
        map
    });
    masks.get(id)
}

fn gobo_alpha(id: &str, u: f64, v: f64) -> f64 {
    let radius = (u * u + v * v).sqrt();
    if radius >= 1.0 {
        return 0.0;
    }
    let lit = match id {
        "breakup" => {
            let holes = [
                (0.20, 0.10, 0.22),
                (-0.35, -0.25, 0.25),
                (0.15, -0.55, 0.18),
                (-0.45, 0.40, 0.20),
                (0.55, 0.40, 0.17),
                (-0.10, 0.60, 0.15),
            ];
            !holes
                .iter()
                .any(|(cx, cy, r)| ((u - cx).powi(2) + (v - cy).powi(2)).sqrt() < *r)
        }
        "dots" => {
            let centre_dot = radius < 0.20;
            let mut ring_dot = false;
            for index in 0..6 {
                let angle = std::f64::consts::TAU * index as f64 / 6.0;
                let cx = angle.cos() * 0.58;
                let cy = angle.sin() * 0.58;
                if ((u - cx).powi(2) + (v - cy).powi(2)).sqrt() < 0.16 {
                    ring_dot = true;
                }
            }
            centre_dot || ring_dot
        }
        "star" => {
            let angle = v.atan2(u);
            let sector = ((angle - std::f64::consts::FRAC_PI_2) * 5.0 / std::f64::consts::TAU)
                .rem_euclid(1.0);
            let edge = 0.36 + 0.46 * (1.0 - (2.0 * sector - 1.0).abs());
            radius <= edge
        }
        "ring" => radius > 0.52 && radius < 0.88,
        "slit" => u.abs() < 0.18 || (u.abs() > 0.40 && u.abs() < 0.48),
        _ => true,
    };
    if lit {
        1.0
    } else {
        0.0
    }
}

fn build_gobo(id: &str) -> GoboMask {
    let mut base = vec![0_u8; GOBO_SIZE * GOBO_SIZE];
    for y in 0..GOBO_SIZE {
        for x in 0..GOBO_SIZE {
            let u = (x as f64 + 0.5) / GOBO_SIZE as f64 * 2.0 - 1.0;
            let v = (y as f64 + 0.5) / GOBO_SIZE as f64 * 2.0 - 1.0;
            base[y * GOBO_SIZE + x] = (gobo_alpha(id, u, v) * 255.0).round() as u8;
        }
    }
    let mut levels = Vec::with_capacity(GOBO_LEVELS);
    levels.push((GOBO_SIZE, base.clone()));
    for step in 1..GOBO_LEVELS {
        let size = (GOBO_SIZE - (GOBO_SIZE - 16) * step / (GOBO_LEVELS - 1)).max(16);
        let blur = 0.5 * step as f64 / (GOBO_LEVELS - 1) as f64;
        let mut blurred = vec![0_u8; size * size];
        for y in 0..size {
            for x in 0..size {
                let u = (x as f64 + 0.5) / size as f64 * 2.0 - 1.0;
                let v = (y as f64 + 0.5) / size as f64 * 2.0 - 1.0;
                let mut sum = 0.0;
                for (dx, dy, weight) in BLUR_TABLE {
                    sum += sample_grid(&base, GOBO_SIZE, u + dx * blur, v + dy * blur) * weight;
                }
                blurred[y * size + x] = (sum.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        levels.push((size, blurred));
    }
    GoboMask { levels }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view3d::Viewport;
    use openlight_app::{Optics, Rgb, RigPosition};

    fn fixture(
        number: u16,
        position: (f64, f64, f64),
        color: Rgb,
        beam_degrees: f64,
    ) -> RigFixture {
        RigFixture {
            number,
            position: RigPosition::new(position.0, position.1, position.2),
            pan_degrees: 0.0,
            tilt_degrees: 0.0,
            dimmer: 1.0,
            color,
            color_linear: color.to_linear(),
            beam_degrees,
            focus: None,
            gobo: None,
            optics: Optics::default(),
            error: None,
        }
    }

    fn brightness(pixel: [u8; 4]) -> f64 {
        (f64::from(pixel[0]) + f64::from(pixel[1]) + f64::from(pixel[2])) / 3.0
    }

    fn gradient(image: &LightImage) -> f64 {
        gradient_in(image, 0, 0, image.width, image.height)
    }

    fn gradient_in(
        image: &LightImage,
        left: usize,
        top: usize,
        right: usize,
        bottom: usize,
    ) -> f64 {
        let mut sum = 0.0;
        for y in top.max(1)..bottom.min(image.height - 1) {
            for x in left.max(1)..right.min(image.width - 1) {
                let centre = brightness(image.pixel(x, y));
                let right_pixel = brightness(image.pixel(x + 1, y));
                let down = brightness(image.pixel(x, y + 1));
                if centre > 45.0 || right_pixel > 45.0 || down > 45.0 {
                    sum += (centre - right_pixel).powi(2) + (centre - down).powi(2);
                }
            }
        }
        sum
    }

    #[test]
    fn a_white_beam_is_bright_and_neutral() {
        let rig = [fixture(1, (0.0, 0.0, 5.0), Rgb::new(1.0, 1.0, 1.0), 24.0)];
        let camera = Camera::new(Vec3::new(0.0, -9.0, 4.0), 0.0, -8.0);
        let image = render_scene(&rig, camera, 180, 140);
        let brightest = image
            .pixels
            .iter()
            .copied()
            .max_by(|a, b| brightness(*a).total_cmp(&brightness(*b)))
            .unwrap();
        assert!(
            brightness(brightest) > 80.0,
            "a white beam must not be black: {brightest:?}"
        );
        let r = i32::from(brightest[0]);
        let g = i32::from(brightest[1]);
        let b = i32::from(brightest[2]);
        assert!(
            (r - g).abs() < 45 && (g - b).abs() < 45,
            "a white beam stays near neutral: {brightest:?}"
        );
    }

    #[test]
    fn a_coloured_beam_keeps_its_hue() {
        let rig = [utility_fixture()];
        let camera = Camera::new(Vec3::new(0.0, -9.0, 4.0), 0.0, -8.0);
        let image = render_scene(&rig, camera, 160, 120);
        let reddish = image
            .pixels
            .iter()
            .filter(|pixel| i32::from(pixel[0]) > i32::from(pixel[1]) + 20)
            .count();
        assert!(reddish > 20, "a red beam paints red light: {reddish}");
        let coloured = image
            .pixels
            .iter()
            .max_by_key(|pixel| i32::from(pixel[0]) - i32::from(pixel[1]).max(i32::from(pixel[2])))
            .unwrap();
        assert!(
            i32::from(coloured[0]) > i32::from(coloured[1]) + 25
                && i32::from(coloured[0]) > i32::from(coloured[2]) + 25,
            "{coloured:?}"
        );
    }

    fn utility_fixture() -> RigFixture {
        fixture(1, (0.0, 0.0, 5.0), Rgb::new(1.0, 0.05, 0.02), 28.0)
    }

    #[test]
    fn overlapping_beams_add_light() {
        let single = fixture(1, (0.0, 0.0, 5.0), Rgb::new(1.0, 1.0, 1.0), 44.0);
        let second = fixture(2, (0.0, 0.0, 5.0), Rgb::new(1.0, 1.0, 1.0), 44.0);
        let camera = Camera::new(Vec3::new(0.0, -8.0, 3.0), 0.0, -14.0);
        let one = render_scene(std::slice::from_ref(&single), camera, 140, 110);
        let both = render_scene(&[single, second], camera, 140, 110);
        let one_sum: f64 = one.pixels.iter().map(|p| brightness(*p)).sum();
        let both_sum: f64 = both.pixels.iter().map(|p| brightness(*p)).sum();
        assert!(both_sum > one_sum * 1.03, "{one_sum} vs {both_sum}");
    }

    #[test]
    fn floor_light_matches_the_cone_and_focus_softens_gobos() {
        let mut sharp = fixture(1, (0.0, 0.0, 5.0), Rgb::new(1.0, 1.0, 1.0), 30.0);
        let optics = BeamOptics::default();
        let gobo_target = 5.0 / (1.0 + super::super::GOBO_FOCUS_SHIFT);
        let focus_at_floor = optics.focus_level_for_distance(gobo_target, 30.0);
        sharp.focus = Some(focus_at_floor);
        sharp.gobo = Some("dots".into());
        let camera = Camera::new(Vec3::new(0.0, -10.0, 5.0), 0.0, -22.0);
        let focused = render_scene(std::slice::from_ref(&sharp), camera, 180, 140);

        let mut defocused = sharp.clone();
        defocused.focus = Some(0.0);
        let soft = render_scene(&[defocused], camera, 180, 140);

        assert!(
            gradient(&focused) > gradient(&soft) * 1.05,
            "a focused gobo has sharper detail: {} vs {}",
            gradient(&focused),
            gradient(&soft)
        );

        // The floor pool is inside the same cone the volumetric beam uses.
        let floor = Vec3::new(0.0, 0.0, 0.0);
        let viewport = Viewport::new(0.0, 0.0, 180.0, 140.0);
        let point = camera.project(floor, viewport).unwrap();
        let x = point.x.round() as usize;
        let y = point.y.round() as usize;
        assert!(
            brightness(focused.pixel(x, y)) > brightness(focused.pixel(0, 0)) + 20.0,
            "the centre of the pool is lit"
        );
        let far = Vec3::new(8.0, 7.0, 0.0);
        let far_point = camera.project(far, viewport).unwrap();
        let fx = far_point.x.round() as usize;
        let fy = far_point.y.round() as usize;
        assert!(
            brightness(focused.pixel(fx, fy)) < brightness(focused.pixel(x, y)),
            "outside the cone stays dark"
        );
    }

    #[test]
    fn gobo_focus_is_separate_from_beam_focus_in_pixels() {
        let optics = BeamOptics::default();
        let mut focus_beam = fixture(1, (0.0, 0.0, 5.0), Rgb::new(1.0, 1.0, 1.0), 24.0);
        focus_beam.gobo = Some("dots".into());
        let camera = Camera::new(Vec3::new(0.0, 0.0, 13.0), 0.0, -90.0);
        let beam_level = optics.focus_level_for_distance(5.0, 24.0);
        focus_beam.focus = Some(beam_level);
        let beam_focused = render_scene(std::slice::from_ref(&focus_beam), camera, 220, 220);

        let gobo_target = 5.0 / (1.0 + super::super::GOBO_FOCUS_SHIFT);
        let gobo_level = optics.focus_level_for_distance(gobo_target, 24.0);
        let mut focus_gobo = focus_beam.clone();
        focus_gobo.focus = Some(gobo_level);
        let gobo_focused = render_scene(&[focus_gobo], camera, 220, 220);

        // Compare the pattern inside the pool, away from the pool edge.
        let crop = |image: &LightImage| gradient_in(image, 70, 70, 150, 150);
        assert!(
            crop(&gobo_focused) > crop(&beam_focused) * 1.01,
            "the gobo becomes sharper at its own focal plane: {} vs {}",
            crop(&gobo_focused),
            crop(&beam_focused)
        );
    }

    #[test]
    fn floor_pool_matches_the_cone_boundary_pixel_for_pixel() {
        let fixture = fixture(1, (0.0, 0.0, 8.0), Rgb::new(1.0, 1.0, 1.0), 30.0);
        let model = beam_model(
            Vec3::new(0.0, 0.0, 8.0),
            0.0,
            0.0,
            30.0,
            None,
            BeamOptics::default(),
        )
        .unwrap();
        // A straight overhead view keeps the visible beam shaft inside the
        // floor footprint, so the pixel edge is the floor hit itself.
        let camera = Camera::new(Vec3::new(0.0, 0.0, 14.0), 0.0, -90.0);
        let (width, height) = (260usize, 200usize);
        let image = render_scene(&[fixture], camera, width, height);
        let viewport = Viewport::new(0.0, 0.0, width as f32, height as f32);
        let project = |point: Vec3| -> Option<(usize, usize)> {
            let p = camera.project(point, viewport)?;
            let x = p.x.round() as i64;
            let y = p.y.round() as i64;
            (x >= 0 && y >= 0 && x < width as i64 && y < height as i64)
                .then_some((x as usize, y as usize))
        };
        let centre = Vec3::new(0.0, 0.0, 0.0);
        let mut checked = 0;
        for index in 0..48 {
            let angle = std::f64::consts::TAU * index as f64 / 48.0;
            let Some(edge) = model.edge_floor_hit(angle) else {
                continue;
            };
            // Walk 8 % either side of the true edge ray, about one or two
            // pixels at this framing, and check the rendered pool side.
            let inside = centre.lerp(edge, 0.92);
            let outside = centre.lerp(edge, 1.08);
            let (Some((ix, iy)), Some((ox, oy))) = (project(inside), project(outside)) else {
                continue;
            };
            let lit = brightness(image.pixel(ix, iy));
            let dark = brightness(image.pixel(ox, oy));
            assert!(
                lit > dark + 20.0,
                "edge ray at {angle:.2} radians separates lit {lit} at ({ix},{iy}) {inside:?} from dark {dark} at ({ox},{oy}) {outside:?} (edge {edge:?})"
            );
            checked += 1;
        }
        assert!(
            checked >= 12,
            "enough edge rays stayed in the tile: {checked}"
        );
    }

    #[test]
    fn a_body_hides_light_behind_it() {
        let beam = fixture(1, (0.0, 2.0, 5.0), Rgb::new(1.0, 1.0, 1.0), 30.0);
        let blocker = fixture(2, (0.0, 0.0, 2.5), Rgb::new(0.0, 0.0, 0.0), 1.0);
        let camera = Camera::new(Vec3::new(0.0, -8.0, 2.5), 0.0, 0.0);
        let without = render_scene(std::slice::from_ref(&beam), camera, 120, 90);
        let with = render_scene(&[beam, blocker], camera, 120, 90);
        let visible = without
            .pixels
            .iter()
            .map(|p| brightness(*p))
            .fold(0.0, f64::max);
        assert!(visible > 10.0, "the beam starts visible");
        assert_ne!(
            without.pixels, with.pixels,
            "the nearer fixture body changes the pixels in front of the beam"
        );
    }

    #[test]
    fn gobo_has_light_and_dark_areas_inside_the_pool() {
        let mut fixture = fixture(1, (0.0, 0.0, 5.0), Rgb::new(1.0, 1.0, 1.0), 34.0);
        fixture.gobo = Some("ring".into());
        let camera = Camera::new(Vec3::new(0.0, -9.0, 5.0), 0.0, -30.0);
        let image = render_scene(&[fixture], camera, 180, 140);
        let lit: Vec<f64> = image
            .pixels
            .iter()
            .map(|pixel| brightness(*pixel))
            .filter(|value| *value > 45.0)
            .collect();
        assert!(lit.len() > 20);
        let min = lit.iter().copied().fold(f64::INFINITY, f64::min);
        let max = lit.iter().copied().fold(0.0, f64::max);
        assert!(max > min + 18.0, "a gobo creates dark and light areas");
    }

    #[test]
    fn the_floor_grid_is_thin_and_gentle() {
        let palette = Palette::new();
        let footprint = 0.025;
        let ground = floor_colour(Vec3::new(0.5, 0.5, 0.0), footprint, &palette);
        let line = floor_colour(Vec3::new(1.0, 0.5, 0.0), footprint, &palette);
        let origin = floor_colour(Vec3::new(0.0, 0.0, 0.0), footprint, &palette);
        let to_pixel = |colour: [f64; 3]| {
            let bytes = openlight_app::Rgb::from_linear([
                tone_map(colour[0]),
                tone_map(colour[1]),
                tone_map(colour[2]),
            ])
            .bytes();
            brightness([bytes[0], bytes[1], bytes[2], 255])
        };
        let ground = to_pixel(ground);
        let line = to_pixel(line);
        let origin = to_pixel(origin);
        assert!(line > ground + 1.0, "the grid is still visible");
        assert!(
            line - ground < 20.0,
            "the grid stays gentle: {ground} -> {line}"
        );
        assert!(
            origin - ground < 35.0,
            "the origin marker stays quiet: {ground} -> {origin}"
        );
        assert_eq!(
            line_coverage(GRID_HALF_WIDTH + footprint, GRID_HALF_WIDTH, footprint),
            0.0
        );
        assert!(line_coverage(0.0, GRID_HALF_WIDTH, footprint) < 1.0);
    }

    fn benchmark_rig(count: usize) -> Vec<RigFixture> {
        const PATTERNS: [&str; 5] = ["breakup", "dots", "star", "ring", "slit"];
        (0..count)
            .map(|index| {
                let i = index as f64;
                let mut item = fixture(
                    (index + 1) as u16,
                    (
                        ((index * 37 % 100) as f64 / 100.0 - 0.5) * 18.0,
                        ((index * 53 % 100) as f64 / 100.0 - 0.5) * 14.0,
                        4.0 + ((index * 17 % 50) as f64 / 50.0) * 4.0,
                    ),
                    match index % 4 {
                        0 => Rgb::new(1.0, 1.0, 1.0),
                        1 => Rgb::new(1.0, 0.25, 0.15),
                        2 => Rgb::new(0.2, 0.6, 1.0),
                        _ => Rgb::new(0.9, 0.65, 0.25),
                    },
                    18.0 + 16.0 * ((index * 7 % 100) as f64 / 100.0),
                );
                item.pan_degrees = ((index * 29 % 120) as f64 - 60.0) * 1.2;
                item.tilt_degrees = ((index * 13 % 60) as f64 - 30.0) * 0.5;
                item.dimmer = 0.35 + 0.65 * ((index * 41 % 100) as f64 / 100.0);
                item.focus = (index % 3 != 0).then_some(0.2 + 0.6 * ((i * 0.13) % 1.0));
                item.gobo = (index % 4 != 0).then(|| PATTERNS[index % 5].to_string());
                item
            })
            .collect()
    }

    /// Performance measurement, not part of the normal test run.
    ///
    /// ```text
    /// cargo test -p openlight-desktop --lib --release -- --ignored --nocapture measure_light_render_cost
    /// ```
    #[test]
    #[ignore = "performance measurement; run with --ignored --nocapture"]
    fn measure_light_render_cost() {
        // Build the gobo masks once outside the timed loop.
        let _ = gobo_mask("ring");
        let camera = Camera::new(Vec3::new(0.0, -12.0, 6.0), 0.0, -10.0);
        for count in [16usize, 64, 500, 4096] {
            let rig = benchmark_rig(count);
            let (width, height) = render_size(960.0, 675.0);
            let runs = if count >= 4096 {
                1
            } else if count >= 500 {
                2
            } else {
                5
            };
            let mut start = std::time::Instant::now();
            let mut pixels = 0;
            for _ in 0..runs {
                let image = SceneRenderer::default().render(&rig, camera, width, height);
                pixels = image.pixels.len();
            }
            let full = start.elapsed() / runs;
            assert_eq!(pixels, width * height);

            // A snapshot that only changes light levels must reuse the solid
            // floor, grid and bodies.
            let mut renderer = SceneRenderer::default();
            let _ = renderer.render(&rig, camera, width, height);
            let mut changed = rig.clone();
            changed[0].dimmer = (changed[0].dimmer * 0.7).clamp(0.0, 1.0);
            start = std::time::Instant::now();
            let _ = renderer.render(&changed, camera, width, height);
            let light_only = start.elapsed();
            println!(
                "{count}-fixture {width}x{height}: full {full:?} per frame, light-only {light_only:?}"
            );
        }
    }

    #[test]
    fn body_facing_lights_top_faces_more_than_undersides() {
        let down = Vec3::new(0.0, 0.0, -1.0);
        assert!((surface_facing(Vec3::Z, down) - 1.0).abs() < 1e-9);
        assert!((surface_facing(Vec3::new(0.0, 0.0, -1.0), down) - 0.08).abs() < 1e-9);
    }

    #[test]
    fn render_size_uses_full_display_resolution_with_a_large_tile_cap() {
        assert_eq!(render_size(960.0, 675.0), (960, 675));
        assert_eq!(render_size(1920.0, 1080.0), (1920, 1080));
        let (w, h) = render_size(120.0, 400.0);
        assert_eq!((w, h), (120, 400));
        let (w, h) = render_size(3840.0, 2160.0);
        assert!(w < 3840 && h < 2160);
        assert!(w * h <= 3_000_000 + 4000);
        assert!(
            ((w as f64 / h as f64) - (3840.0 / 2160.0)).abs() < 0.005,
            "large tile keeps aspect: {w}x{h}"
        );
        let (w, h) = render_size(1.0, 1000.0);
        assert!(w >= 12 && h >= 12);
    }

    #[test]
    fn a_long_thin_shallow_beam_is_not_skipped() {
        let mut thin = fixture(1, (0.0, -3.0, 6.0), Rgb::new(1.0, 1.0, 1.0), 1.5);
        thin.pan_degrees = 55.0;
        thin.tilt_degrees = 65.0;
        let camera = Camera::new(Vec3::new(0.0, -6.0, 14.0), 0.0, -50.0);
        let lit = render_scene(std::slice::from_ref(&thin), camera, 180, 120);
        let mut dark = thin.clone();
        dark.dimmer = 0.0;
        let dark = render_scene(&[dark], camera, 180, 120);
        let changed = lit
            .pixels
            .iter()
            .zip(&dark.pixels)
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            changed > 8,
            "a long thin beam still renders: {changed} pixels"
        );
    }

    #[test]
    fn a_small_focus_change_changes_gobo_blur() {
        let mask = gobo_mask("ring").expect("ring gobo");
        let a = mask.sample_blurred(0.50, 0.0, 0.10);
        let b = mask.sample_blurred(0.50, 0.0, 0.12);
        assert!(
            (a - b).abs() > 0.002,
            "small blur steps stay continuous: {a} vs {b}"
        );
    }

    #[test]
    fn a_small_tile_render_stays_inside_its_size() {
        let rig = [fixture(1, (0.0, 0.0, 5.0), Rgb::new(1.0, 1.0, 1.0), 24.0)];
        let image = render_scene(&rig, Camera::default(), 32, 24);
        assert_eq!(image.width, 32);
        assert_eq!(image.height, 24);
        assert_eq!(image.pixels.len(), 32 * 24);
        assert!(image.pixels.iter().all(|pixel| pixel[3] == 255));
        let (w, h) = render_size(960.0, 675.0);
        assert!(w > 0 && h > 0 && w * h <= 3_000_000);
    }

    #[test]
    fn a_large_rig_uses_the_scaled_surface_path_and_still_lights_the_floor() {
        let rig: Vec<RigFixture> = (0..270u16)
            .map(|index| {
                let x = (f64::from(index % 9) - 4.0) * 0.8;
                let y = (f64::from((index / 9) % 5) - 2.0) * 0.8;
                fixture(index + 1, (x, y, 5.0), Rgb::new(1.0, 0.3, 0.2), 24.0)
            })
            .collect();
        let (sw, sh) = surface_size(120, 90, rig.len());
        assert!(sw < 120 && sh < 90, "large rigs scale the surface buffer");
        let camera = Camera::new(Vec3::new(0.0, -10.0, 5.0), 0.0, -15.0);
        let image = render_scene(&rig, camera, 120, 90);
        let lit = image
            .pixels
            .iter()
            .filter(|pixel| i32::from(pixel[0]) > i32::from(pixel[1]) + 15)
            .count();
        assert!(lit > 20, "scaled floor pools still light the floor: {lit}");
    }

    #[test]
    fn empty_sky_rows_copy_the_background_pixel() {
        let camera = Camera::new(Vec3::new(0.0, -9.0, 4.0), 0.0, 10.0);
        let image = render_scene(&[], camera, 80, 60);
        assert_eq!(image.pixel(0, 0), background_pixel());
        assert!(
            image
                .pixels
                .iter()
                .any(|pixel| *pixel != background_pixel()),
            "the visible floor still differs from the background"
        );
    }

    fn point_in_convex_polygon(points: &[(f64, f64)], point: (f64, f64)) -> bool {
        let mut side = 0.0_f64;
        for index in 0..points.len() {
            let a = points[index];
            let b = points[(index + 1) % points.len()];
            let cross = (b.0 - a.0) * (point.1 - a.1) - (b.1 - a.1) * (point.0 - a.0);
            if cross.abs() <= 1e-9 {
                continue;
            }
            if side == 0.0 {
                side = cross.signum();
            } else if cross.signum() != side {
                return false;
            }
        }
        true
    }

    #[test]
    fn beam_hull_contains_the_dense_smooth_outer_envelope() {
        let mut tilted = fixture(1, (0.0, 1.0, 3.5), Rgb::new(1.0, 1.0, 1.0), 50.0);
        tilted.tilt_degrees = 20.0;
        tilted.focus = Some(0.0);
        let model = beam_model(
            Vec3::new(0.0, 1.0, 3.5),
            0.0,
            20.0,
            50.0,
            Some(0.0),
            BeamOptics::default(),
        )
        .unwrap();
        let camera = Camera::new(Vec3::new(2.5, -4.0, 3.0), -25.0, -10.0);
        let projection = Projection::new(camera, 400, 300);
        let end = shaft_hull_end(model);
        assert!(
            end > model.end_distance() + 0.05,
            "the hull continues to the far floor edge: end {end} vs centre {}",
            model.end_distance()
        );
        for quality in [HULL_NORMAL, HULL_MEDIUM, HULL_COARSE] {
            let hull = shaft_hull(model, &projection, quality).expect("beam is on screen");
            let spans = hull_spans(&hull, 120, 90).expect("beam has spans");
            let mut checked = 0;
            for axial_step in 1..=30 {
                let axial = end * axial_step as f64 / 30.0;
                let outer = axial * model.tan_half_angle * (1.0 + model.radial_softness(axial));
                let centre = model.apex + model.direction * axial;
                for angle_step in 0..60 {
                    let angle = std::f64::consts::TAU * angle_step as f64 / 60.0;
                    let point = centre
                        + model.tangent * (outer * angle.cos())
                        + model.bitangent * (outer * angle.sin());
                    let Some((sx, sy)) = projection.project_normalized(point) else {
                        continue;
                    };
                    if !(-0.01..=1.01).contains(&sx) || !(-0.01..=1.01).contains(&sy) {
                        continue;
                    }
                    assert!(
                        point_in_convex_polygon(&hull.points, (sx, sy)),
                        "ring {axial:.3} angle {angle_step} escapes hull"
                    );
                    let px = ((sx * 120.0).floor() as i64).clamp(0, 119) as usize;
                    let py = ((sy * 90.0).floor() as i64).clamp(0, 89) as usize;
                    let (x0, x1) = spans.span(py).expect("hull row has a span");
                    assert!(
                        px >= x0 && px <= x1,
                        "projected point ({px},{py}) falls outside span {x0}..={x1}"
                    );
                    checked += 1;
                }
            }
            assert!(checked > 200, "enough hull points were checked: {checked}");
        }
    }

    fn soft_floor_boundary_point(model: BeamModel, angle: f64) -> Option<Vec3> {
        let mut radial_factor = 1.0 + MAX_SOFTNESS;
        for _ in 0..16 {
            let tan_radius = model.tan_half_angle * radial_factor;
            let offset = model.tangent * (angle.cos() * tan_radius)
                + model.bitangent * (angle.sin() * tan_radius);
            let direction = (model.direction + offset).normalized()?;
            if direction.z >= -1e-6 {
                return None;
            }
            let distance = model.apex.z / -direction.z;
            if !distance.is_finite() || distance <= 0.0 || distance > BEAM_REACH {
                return None;
            }
            let axial = direction.dot(model.direction) * distance;
            if axial <= 0.0 || axial > BEAM_REACH {
                return None;
            }
            let next = 1.0 + model.radial_softness(axial);
            let change = (next - radial_factor).abs();
            radial_factor = next;
            if change < 1e-8 {
                break;
            }
        }
        let tan_radius = model.tan_half_angle * radial_factor;
        let offset = model.tangent * (angle.cos() * tan_radius)
            + model.bitangent * (angle.sin() * tan_radius);
        let direction = (model.direction + offset).normalized()?;
        if direction.z >= -1e-6 {
            return None;
        }
        let distance = model.apex.z / -direction.z;
        if !distance.is_finite() || distance <= 0.0 || distance > BEAM_REACH {
            return None;
        }
        Some(model.apex + direction * distance)
    }

    #[test]
    fn floor_pool_hull_contains_the_soft_halo_boundary() {
        let cases = [
            beam_model(
                Vec3::new(0.0, 0.0, 5.0),
                0.0,
                0.0,
                24.0,
                Some(0.0),
                BeamOptics::default(),
            )
            .unwrap(),
            beam_model(
                Vec3::new(0.0, 1.0, 3.5),
                0.0,
                20.0,
                50.0,
                Some(0.0),
                BeamOptics::default(),
            )
            .unwrap(),
            beam_model(
                Vec3::new(1.0, -1.0, 5.0),
                35.0,
                15.0,
                24.0,
                Some(0.45),
                BeamOptics::default(),
            )
            .unwrap(),
        ];
        for (case, model) in cases.into_iter().enumerate() {
            let floor_hit = model.floor_hit.expect("closed pool reaches the floor");
            let camera = looking_at(floor_hit + Vec3::new(3.0, -8.0, 6.0), floor_hit);
            let projection = Projection::new(camera, 320, 240);
            for quality in [HULL_NORMAL, HULL_MEDIUM, HULL_COARSE] {
                let hull = floor_pool_hull(model, &projection, quality)
                    .unwrap_or_else(|| panic!("case {case}: closed floor pool"));
                let mut checked = 0;
                for index in 0..72 {
                    let angle = std::f64::consts::TAU * index as f64 / 72.0;
                    let Some(point) = soft_floor_boundary_point(model, angle) else {
                        continue;
                    };
                    if let Some((sx, sy)) = projection.project_normalized(point) {
                        if (-0.05..=1.05).contains(&sx) && (-0.05..=1.05).contains(&sy) {
                            assert!(
                                point_in_convex_polygon(&hull.points, (sx, sy)),
                                "case {case} quality {} soft floor boundary point {index} escapes the pool hull",
                                quality.floor_segments
                            );
                            checked += 1;
                        }
                    }
                }
                assert!(
                    checked > 35,
                    "case {case}: enough floor boundary points checked: {checked}"
                );
            }
        }
    }

    fn ray_support_for(
        model: BeamModel,
        origin: Vec3,
        ray: Vec3,
    ) -> Option<(RaySupport, (f64, f64))> {
        let direction = model.direction;
        let w = origin - model.apex;
        let w_ax = w.dot(direction);
        let w_perp = w - direction * w_ax;
        let w_perp2 = w_perp.dot(w_perp);
        let k2 = model.tan_half_angle * model.tan_half_angle;
        let r_ax = ray.dot(direction);
        let r_perp = ray - direction * r_ax;
        let r_perp2 = r_perp.dot(r_perp);
        let w_dot_r = w_perp.dot(r_perp);
        let outer_k = model.tan_half_angle * OUTER_SUPPORT_FACTOR;
        let outer_k2 = outer_k * outer_k;
        let qa = r_perp2 - outer_k2 * r_ax * r_ax;
        let qb = 2.0 * (w_dot_r - outer_k2 * w_ax * r_ax);
        let qc = w_perp2 - outer_k2 * w_ax * w_ax;
        let outer = cone_ray_interval(qa, qb, qc, w_ax, r_ax)?;
        let support = RaySupport {
            model,
            w_ax,
            r_ax,
            w_perp2,
            w_dot_r,
            r_perp2,
            k2,
        };
        Some((support, outer))
    }

    fn bisect_support_root(support: RaySupport, positive: f64, negative: f64) -> f64 {
        let mut out = positive;
        let mut inn = negative;
        for _ in 0..24 {
            let mid = 0.5 * (out + inn);
            if support.margin(mid) > 0.0 {
                out = mid;
            } else {
                inn = mid;
            }
        }
        0.5 * (out + inn)
    }

    fn check_ray_support(model: BeamModel, origin: Vec3, ray: Vec3, label: &str) -> bool {
        let Some((support, outer)) = ray_support_for(model, origin, ray) else {
            return false;
        };
        let fast = support.interval(outer);
        const PROBES: usize = 512;
        let mut prev_margin = support.margin(outer.0);
        let mut first_bracket = (prev_margin <= 0.0).then_some((outer.0, outer.0));
        let mut last_inside: Option<f64> = (prev_margin <= 0.0).then_some(outer.0);
        let mut last_outside: Option<f64> = None;
        let mut any_negative = prev_margin <= 0.0;
        if any_negative {
            if let Some((left, right)) = fast {
                assert!(
                    left - 5e-3 <= outer.0 && outer.0 <= right + 5e-3,
                    "{label}: clipped support start at {:.3} vs {:.3}",
                    outer.0,
                    left
                );
            }
        }
        let mut prev_t = outer.0;
        for probe in 1..=PROBES {
            let t = outer.0 + (outer.1 - outer.0) * probe as f64 / PROBES as f64;
            let margin = support.margin(t);
            if margin <= 0.0 {
                any_negative = true;
                if let Some((left, right)) = fast {
                    assert!(
                        left - 5e-3 <= t && t <= right + 5e-3,
                        "{label}: t={t:.3} outside solver ({left:.3}..{right:.3}) outer={outer:?}"
                    );
                }
                if prev_margin > 0.0 {
                    if first_bracket.is_none() {
                        first_bracket = Some((prev_t, t));
                    }
                    last_inside = Some(t);
                    last_outside = None;
                } else {
                    last_inside = Some(t);
                }
            } else if prev_margin <= 0.0 {
                last_outside = Some(t);
            }
            prev_margin = margin;
            prev_t = t;
        }
        if !any_negative {
            if let Some((left, right)) = fast {
                assert!(
                    support.margin(0.5 * (left + right)) <= 0.0,
                    "{label}: solver found an empty interval"
                );
            }
            return false;
        }
        let fast = fast.unwrap_or_else(|| panic!("{label}: missed support on {outer:?}"));
        let end_margin = support.margin(outer.1);
        let left = if support.margin(outer.0) <= 0.0 {
            outer.0
        } else {
            let (out, inn) = first_bracket.expect("first negative sample has a bracket");
            bisect_support_root(support, out, inn)
        };
        let right = if end_margin <= 0.0 {
            outer.1
        } else {
            let inn = last_inside.expect("last negative sample");
            let out = last_outside.expect("last negative sample has an exit bracket");
            bisect_support_root(support, out, inn)
        };
        let tolerance = 5e-3;
        assert!(
            fast.0 <= left + tolerance && fast.1 >= right - tolerance,
            "{label}: solver ({:.4}..{:.4}) does not cover support ({left:.4}..{right:.4}) outer={outer:?}",
            fast.0,
            fast.1
        );
        let span = (right - left).max(0.05);
        assert!(
            (left - fast.0).abs() <= 0.005 + 0.02 * span
                && (fast.1 - right).abs() <= 0.005 + 0.02 * span,
            "{label}: solver ({:.4}..{:.4}) differs from support ({left:.4}..{right:.4}) outer={outer:?}",
            fast.0,
            fast.1
        );
        true
    }

    fn looking_at(position: Vec3, target: Vec3) -> Camera {
        let dir = (target - position).normalized().unwrap();
        let yaw = dir.x.atan2(dir.y).to_degrees();
        let pitch = dir.z.asin().to_degrees();
        Camera::new(position, yaw, pitch)
    }

    #[test]
    fn soft_support_is_conservative_and_tight_across_beam_types() {
        let vertical = beam_model(
            Vec3::new(0.0, 0.0, 5.0),
            0.0,
            0.0,
            24.0,
            Some(0.0),
            BeamOptics::default(),
        )
        .unwrap();
        let optics = BeamOptics {
            focus_near_m: 1.0,
            focus_far_m: 30.0,
            aperture_m: 0.08,
        };
        let focus_level = optics.focus_level_for_distance(1.75, 58.4);
        let shallow = beam_model(
            Vec3::new(0.0, 0.0, 10.0),
            15.0,
            75.0,
            58.4,
            Some(focus_level),
            optics,
        )
        .unwrap();
        let narrow = beam_model(
            Vec3::new(0.0, 0.0, 5.0),
            0.0,
            15.0,
            1.5,
            Some(0.6),
            BeamOptics::default(),
        )
        .unwrap();
        let tilted_wide = beam_model(
            Vec3::new(0.0, 1.0, 3.5),
            0.0,
            20.0,
            50.0,
            Some(0.0),
            BeamOptics::default(),
        )
        .unwrap();
        let close = beam_model(
            Vec3::new(0.0, 0.0, 5.0),
            0.0,
            0.0,
            40.0,
            Some(0.0),
            BeamOptics::default(),
        )
        .unwrap();
        let wide_target = shallow.apex + shallow.direction * 5.0;
        let narrow_target = narrow.apex + narrow.direction * 3.0;
        let wide_mid = tilted_wide.apex + tilted_wide.direction * 2.5;
        let close_target = close.apex + close.direction * 2.0;
        let scenarios = [
            (
                "vertical defocused",
                vertical,
                Camera::new(Vec3::new(0.0, -11.0, 2.5), 0.0, 0.0),
            ),
            (
                "near-horizontal wide",
                shallow,
                looking_at(Vec3::new(-2.59, 7.02, 16.72), wide_target),
            ),
            (
                "narrow focused",
                narrow,
                looking_at(narrow_target + Vec3::new(1.5, -2.0, 0.8), narrow_target),
            ),
            (
                "tilted wide",
                tilted_wide,
                looking_at(Vec3::new(2.5, -4.0, 3.0), wide_mid),
            ),
            (
                "camera near beam",
                close,
                looking_at(close_target + Vec3::new(0.8, -1.2, 0.4), close_target),
            ),
        ];
        let mut checked = 0;
        for (label, model, camera) in scenarios {
            let (width, height) = (112usize, 80usize);
            let projection = Projection::new(camera, width, height);
            for py in (0..height).step_by(4) {
                for px in (0..width).step_by(4) {
                    let ray = projection.row_ray(px, py);
                    if check_ray_support(model, projection.origin, ray, label) {
                        checked += 1;
                    }
                }
            }
        }
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut unit = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        for case in 0..16 {
            let position = Vec3::new(
                (unit() - 0.5) * 8.0,
                (unit() - 0.5) * 8.0,
                2.0 + unit() * 10.0,
            );
            let pan = unit() * 360.0;
            let tilt = -10.0 + unit() * 98.0;
            let beam = 2.0 + unit() * 78.0;
            let optics = BeamOptics {
                focus_near_m: 0.5 + unit() * 2.0,
                focus_far_m: 20.0 + unit() * 30.0,
                aperture_m: 0.03 + unit() * 0.12,
            };
            let focus = if case % 3 != 0 { Some(unit()) } else { None };
            let Some(model) = beam_model(position, pan, tilt, beam, focus, optics) else {
                continue;
            };
            let target = model.apex + model.direction * (2.0 + unit() * 8.0);
            let offset = Vec3::new(
                (unit() - 0.5) * 16.0,
                (unit() - 0.5) * 16.0,
                unit() * 8.0 - 1.0,
            );
            let camera = looking_at(target + offset, target);
            let (width, height) = (64usize, 48usize);
            let projection = Projection::new(camera, width, height);
            let label = format!("random beam {case}");
            for py in (0..height).step_by(6) {
                for px in (0..width).step_by(6) {
                    let ray = projection.row_ray(px, py);
                    if check_ray_support(model, projection.origin, ray, &label) {
                        checked += 1;
                    }
                }
            }
        }
        assert!(
            checked > 300,
            "enough support rays checked across beams: {checked}"
        );
    }

    fn screen_pixel(
        camera: Camera,
        point: Vec3,
        width: usize,
        height: usize,
    ) -> Option<(usize, usize)> {
        let viewport = Viewport::new(0.0, 0.0, width as f32, height as f32);
        let projected = camera.project(point, viewport)?;
        let x = projected.x.round() as i64;
        let y = projected.y.round() as i64;
        (x >= 0 && y >= 0 && x < width as i64 && y < height as i64)
            .then_some((x as usize, y as usize))
    }

    #[test]
    fn soft_halo_is_rendered_outside_the_hard_cone_in_shaft_and_pool() {
        let mut defocused = fixture(1, (0.0, 0.0, 5.0), Rgb::new(1.0, 1.0, 1.0), 24.0);
        defocused.focus = Some(0.0);
        let model = beam_model(
            Vec3::new(0.0, 0.0, 5.0),
            0.0,
            0.0,
            24.0,
            Some(0.0),
            BeamOptics::default(),
        )
        .unwrap();
        let mut dark = defocused.clone();
        dark.dimmer = 0.0;

        // Side view at mid-height: the ray is horizontal at axial 2.5 m.
        let (width, height) = (320usize, 200usize);
        let camera = Camera::new(Vec3::new(0.0, -12.0, 2.5), 0.0, 0.0);
        let image = render_scene(std::slice::from_ref(&defocused), camera, width, height);
        let dark_image = render_scene(std::slice::from_ref(&dark), camera, width, height);
        let axial = 2.5;
        let softness = model.radial_softness(axial);
        assert!(
            softness > 0.2,
            "mid-height is clearly defocused: {softness}"
        );
        let radius = axial * model.tan_half_angle;
        let halo = screen_pixel(
            camera,
            Vec3::new(radius * (1.0 + 0.5 * softness), 0.0, 2.5),
            width,
            height,
        )
        .expect("shaft halo is on screen");
        let outside = screen_pixel(
            camera,
            Vec3::new(radius * (1.0 + softness + 0.12), 0.0, 2.5),
            width,
            height,
        )
        .expect("outside point is on screen");
        let halo_gain =
            brightness(image.pixel(halo.0, halo.1)) - brightness(dark_image.pixel(halo.0, halo.1));
        assert!(
            halo_gain > 5.0,
            "the shaft has light outside the hard cone: gain {halo_gain}"
        );
        assert_eq!(
            image.pixel(outside.0, outside.1),
            dark_image.pixel(outside.0, outside.1),
            "the shaft stays dark outside its soft support"
        );

        // Straight overhead: the pool also has a halo outside the hard cone.
        let (floor_width, floor_height) = (240usize, 240usize);
        let floor_camera = Camera::new(Vec3::new(0.0, 0.0, 12.0), 0.0, -89.0);
        let floor_image = render_scene(
            std::slice::from_ref(&defocused),
            floor_camera,
            floor_width,
            floor_height,
        );
        let floor_dark = render_scene(
            std::slice::from_ref(&dark),
            floor_camera,
            floor_width,
            floor_height,
        );
        let floor_softness = model.radial_softness(5.0);
        assert!(
            floor_softness > 0.5,
            "the pool is clearly defocused: {floor_softness}"
        );
        let floor_radius = 5.0 * model.tan_half_angle;
        let floor_halo = screen_pixel(
            floor_camera,
            Vec3::new(floor_radius * (1.0 + 0.5 * floor_softness), 0.0, 0.0),
            floor_width,
            floor_height,
        )
        .expect("floor halo is on screen");
        let floor_outside = screen_pixel(
            floor_camera,
            Vec3::new(floor_radius * (1.0 + floor_softness + 0.12), 0.0, 0.0),
            floor_width,
            floor_height,
        )
        .expect("outside floor point is on screen");
        let floor_halo_gain = brightness(floor_image.pixel(floor_halo.0, floor_halo.1))
            - brightness(floor_dark.pixel(floor_halo.0, floor_halo.1));
        assert!(
            floor_halo_gain > 5.0,
            "the floor pool has soft light outside the hard cone: gain {floor_halo_gain}"
        );
        assert_eq!(
            floor_image.pixel(floor_outside.0, floor_outside.1),
            floor_dark.pixel(floor_outside.0, floor_outside.1),
            "the floor stays dark outside its soft support"
        );
    }

    #[test]
    fn focused_shaft_edge_stays_sharper_than_defocused_with_sixteen_beams() {
        let optics = BeamOptics::default();
        let focus_at_mid = optics.focus_level_for_distance(2.5, 24.0);
        let rig = |focus: Option<f64>| -> Vec<RigFixture> {
            (0..16u16)
                .map(|index| {
                    let mut item =
                        fixture(index + 1, (0.0, 0.0, 5.0), Rgb::new(1.0, 1.0, 1.0), 24.0);
                    item.focus = focus;
                    item.dimmer = 1.0 / 16.0;
                    item
                })
                .collect()
        };
        let camera = Camera::new(Vec3::new(0.0, -10.0, 2.5), 0.0, 0.0);
        let (width, height) = (360usize, 240usize);
        let focused = render_scene(&rig(Some(focus_at_mid)), camera, width, height);
        let defocused = render_scene(&rig(Some(0.0)), camera, width, height);
        let edge_sharpness = |image: &LightImage, row: usize| -> f64 {
            let values: Vec<f64> = (0..width)
                .map(|x| brightness(image.pixel(x, row)))
                .collect();
            let peak = values.iter().copied().fold(0.0_f64, f64::max);
            let max_gradient = values
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).abs())
                .fold(0.0_f64, f64::max);
            max_gradient / peak.max(1.0)
        };
        let row = height / 2;
        let focused_sharpness = edge_sharpness(&focused, row);
        let defocused_sharpness = edge_sharpness(&defocused, row);
        assert!(
            focused_sharpness > defocused_sharpness * 1.25,
            "focused 16-beam shaft edge stays sharper: {focused_sharpness:.4} vs {defocused_sharpness:.4}"
        );
    }
}
