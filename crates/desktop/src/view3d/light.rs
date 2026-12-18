//! Headless light renderer for the 3D Viewer.
//!
//! One tile is rendered into a linear-light buffer with a depth buffer. Solid
//! geometry is drawn first. Beams, floor images and gobo projections are then
//! accumulated additively from the same cone model, so a pool cannot disagree
//! with the beam above it. The finished image is tone-mapped to sRGB and drawn
//! by egui as a single clipped texture.

use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;

use openlight_app::RigFixture;

use super::{
    beam_model, BeamModel, BeamOptics, Camera, Vec3, Viewport, FOV_DEGREES, NEAR_PLANE,
    SHARP_EDGE_SOFTNESS,
};

const GROUND_MIN: f64 = -12.0;
const GROUND_MAX: f64 = 12.0;
const GRID_STEP: f64 = 1.0;
const BODY_HALF: Vec3 = Vec3::new(0.14, 0.14, 0.11);
const MAX_TILE_PIXELS: f64 = 64_000.0;
const VOLUME_DENSITY: f64 = 0.55;
const EXPOSURE: f64 = 3.0;
const SURFACE_GAIN: f64 = 0.85;
const BODY_SURFACE_GAIN: f64 = 0.40;
const COARSE_BLOCK: usize = 8;
/// Cached nine-tap disk: offsets are in units of the blur radius and weights
/// sum to 1. The five blur levels per gobo are built once when first used.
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

/// Choose an internal render size that keeps large tiles and large rigs inside
/// a stable pixel budget. The texture is stretched to the tile by the GPU.
pub fn render_size(width: f32, height: f32, rig: &[RigFixture]) -> (usize, usize) {
    let width = f64::from(width.max(1.0));
    let height = f64::from(height.max(1.0));
    let mut scale = (MAX_TILE_PIXELS / (width * height)).sqrt().min(1.0);
    let lit = rig
        .iter()
        .filter(|fixture| {
            fixture.error.is_none() && fixture.dimmer > 0.001 && fixture.position.z > 0.0
        })
        .count()
        .max(1);
    if lit > 64 {
        scale *= (64.0 / lit as f64).sqrt();
    }
    if lit > 512 {
        // Very large rigs step down once more; every beam still gets its
        // floor pool and shaft, just at a coarser internal resolution.
        scale *= (512.0 / lit as f64).sqrt();
    }
    if lit > 1024 {
        scale *= (1024.0 / lit as f64).sqrt();
    }
    // One uniform scale keeps the tile aspect exact. The short side never
    // drops below 12 internal pixels.
    let min_scale = 12.0 / width.min(height).max(1.0);
    let scale = scale.min(1.0).max(min_scale);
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

/// Cached camera basis and ray table data for one tile size.
struct Projection {
    camera: Camera,
    width: usize,
    height: usize,
    origin: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    tan_half: f64,
}

impl Projection {
    fn new(camera: Camera, width: usize, height: usize) -> Self {
        Self {
            camera,
            width,
            height,
            origin: camera.position,
            forward: camera.forward(),
            right: camera.right(),
            up: camera.up(),
            tan_half: (FOV_DEGREES.to_radians() / 2.0).tan(),
        }
    }

    fn ray(&self, px: usize, py: usize) -> Vec3 {
        let x =
            ((px as f64 + 0.5) / self.width as f64 * 2.0 - 1.0) * self.tan_half * self.width as f64
                / self.height as f64;
        let y = (1.0 - (py as f64 + 0.5) / self.height as f64 * 2.0) * self.tan_half;
        (self.forward + self.right * x + self.up * y)
            .normalized()
            .unwrap_or(self.forward)
    }
}

struct SolidScene {
    colour: Vec<[f64; 3]>,
    depth: Vec<f64>,
    normals: Vec<Vec3>,
    owner: Vec<usize>,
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
    /// Render one tile. `width` and `height` are internal pixels; the camera's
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
    let background = srgb(5, 6, 9);
    let ground = srgb(11, 13, 17);
    let grid = srgb(30, 35, 43);
    let grid_centre = srgb(48, 118, 76);
    let mut colour = vec![background; pixels];
    let mut depth = vec![f64::INFINITY; pixels];
    let mut normals = vec![Vec3::Z; pixels];
    let mut owner = vec![usize::MAX; pixels];
    let origin = projection.origin;
    let forward = projection.forward;

    // Floor and grid first, then fixture bodies with a z-buffer.
    for py in 0..height {
        for px in 0..width {
            let index = py * width + px;
            let direction = projection.ray(px, py);
            if direction.z < -1e-6 {
                let distance = -origin.z / direction.z;
                if distance > NEAR_PLANE && distance.is_finite() {
                    let point = origin + direction * distance;
                    let mut base = ground;
                    if point.x >= GROUND_MIN
                        && point.x <= GROUND_MAX
                        && point.y >= GROUND_MIN
                        && point.y <= GROUND_MAX
                    {
                        let near_x =
                            (point.x - (point.x / GRID_STEP).round() * GRID_STEP).abs() < 0.018;
                        let near_y =
                            (point.y - (point.y / GRID_STEP).round() * GRID_STEP).abs() < 0.018;
                        if point.x.abs() < 0.025 && point.y.abs() < 0.025 {
                            base = grid_centre;
                        } else if near_x || near_y {
                            base = grid;
                        }
                    }
                    colour[index] = base;
                    depth[index] = distance;
                    normals[index] = Vec3::Z;
                }
            }
        }
    }

    let camera = projection.camera;
    let viewport = Viewport::new(0.0, 0.0, width as f32, height as f32);
    for (fixture_index, fixture) in rig.iter().enumerate() {
        let centre = Vec3::new(fixture.position.x, fixture.position.y, fixture.position.z);
        let min = centre - BODY_HALF;
        let max = centre + BODY_HALF;
        let corners = box_corners(centre);
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for corner in corners {
            if let Some(point) = camera.project(corner, viewport) {
                min_x = min_x.min(point.x);
                max_x = max_x.max(point.x);
                min_y = min_y.min(point.y);
                max_y = max_y.max(point.y);
            }
        }
        if !min_x.is_finite()
            || !min_y.is_finite()
            || max_x < 0.0
            || max_y < 0.0
            || min_x > width as f32
            || min_y > height as f32
        {
            continue;
        }
        let x0 = (min_x.floor() as i64 - 1).clamp(0, width as i64 - 1) as usize;
        let x1 = (max_x.ceil() as i64 + 1).clamp(0, width as i64 - 1) as usize;
        let y0 = (min_y.floor() as i64 - 1).clamp(0, height as i64 - 1) as usize;
        let y1 = (max_y.ceil() as i64 + 1).clamp(0, height as i64 - 1) as usize;
        for py in y0..=y1 {
            for px in x0..=x1 {
                let direction = projection.ray(px, py);
                if let Some((distance, normal)) = intersect_box(origin, direction, min, max) {
                    let index = py * width + px;
                    if distance > NEAR_PLANE && distance < depth[index] {
                        depth[index] = distance;
                        normals[index] = normal;
                        owner[index] = fixture_index;
                        let shade = 0.65 + 0.35 * (-normal.dot(forward)).max(0.0);
                        let tint = fixture.color_linear;
                        colour[index] = [
                            (0.045 + tint[0] * 0.04) * shade,
                            (0.050 + tint[1] * 0.04) * shade,
                            (0.060 + tint[2] * 0.04) * shade,
                        ];
                    }
                }
            }
        }
    }
    SolidScene {
        colour,
        depth,
        normals,
        owner,
    }
}

fn render_light(rig: &[RigFixture], projection: &Projection, solid: &SolidScene) -> LightImage {
    let width = projection.width;
    let height = projection.height;
    let optics_for = |fixture: &RigFixture| BeamOptics {
        focus_near_m: fixture.optics.focus_near_m,
        focus_far_m: fixture.optics.focus_far_m,
        aperture_m: fixture.optics.aperture_m,
    };
    let camera = projection.camera;
    let mut beams: Vec<PreparedBeam> = Vec::new();
    for (index, fixture) in rig.iter().enumerate() {
        if fixture.error.is_some()
            || fixture.dimmer <= 0.001
            || fixture.position.z <= 0.0
            || fixture
                .color_linear
                .iter()
                .all(|channel| *channel <= 0.0001)
        {
            continue;
        }
        let Some(model) = beam_model(
            Vec3::new(fixture.position.x, fixture.position.y, fixture.position.z),
            fixture.pan_degrees,
            fixture.tilt_degrees,
            fixture.beam_degrees,
            fixture.focus,
            optics_for(fixture),
        ) else {
            continue;
        };
        let Some(bounds) = beam_bounds(model, camera, width, height) else {
            continue;
        };
        beams.push(PreparedBeam {
            fixture_index: index,
            model,
            colour_beam: Vec3::new(
                fixture.color_linear[0],
                fixture.color_linear[1],
                fixture.color_linear[2],
            ),
            dimmer: fixture.dimmer.clamp(0.0, 1.0),
            gobo: fixture.gobo.clone(),
            bounds,
        });
    }

    let volume_samples = if beams.len() <= 64 {
        3
    } else if beams.len() <= 512 {
        2
    } else {
        1
    };
    let work = width
        .saturating_mul(height)
        .saturating_mul(beams.len())
        .saturating_mul(volume_samples);
    let cores = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .clamp(1, 8);
    let threads = if work >= 250_000 && height >= cores * 8 {
        cores.min(height)
    } else {
        1
    };
    let pixels = if threads == 1 {
        render_light_band(projection, solid, &beams, volume_samples, 0, height)
    } else {
        let band_height = height.div_ceil(threads);
        let beams_ref = &beams;
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            let mut y0 = 0;
            while y0 < height {
                let y1 = (y0 + band_height).min(height);
                handles.push(scope.spawn(move || {
                    render_light_band(projection, solid, beams_ref, volume_samples, y0, y1)
                }));
                y0 = y1;
            }
            let mut pixels = Vec::with_capacity(width * height);
            for handle in handles {
                pixels.extend(handle.join().expect("render band thread must not panic"));
            }
            pixels
        })
    };
    LightImage {
        width,
        height,
        pixels,
    }
}

struct PreparedBeam {
    fixture_index: usize,
    model: BeamModel,
    colour_beam: Vec3,
    dimmer: f64,
    gobo: Option<String>,
    bounds: (usize, usize, usize, usize),
}

fn render_light_band(
    projection: &Projection,
    solid: &SolidScene,
    beams: &[PreparedBeam],
    volume_samples: usize,
    band_y0: usize,
    band_y1: usize,
) -> Vec<[u8; 4]> {
    let width = projection.width;
    let height = band_y1 - band_y0;
    let camera_origin = projection.origin;
    let colour = solid.colour.as_slice();
    let depth = solid.depth.as_slice();
    let normals = solid.normals.as_slice();
    let owner = solid.owner.as_slice();
    let ray = |px: usize, py: usize| projection.ray(px, py);
    let mut light = vec![[0.0_f64; 3]; width * height];

    for beam in beams {
        let PreparedBeam {
            fixture_index,
            model,
            colour_beam,
            dimmer,
            gobo,
            bounds: (x0, x1, by0, by1),
        } = beam;
        let (x0, x1, by0, by1) = (*x0, *x1, *by0, *by1);
        let y0 = by0.max(band_y0);
        let y1 = by1.min(band_y1.saturating_sub(1));
        if y0 > y1 {
            continue;
        }
        let small_beam = x1.saturating_sub(x0) < COARSE_BLOCK
            || by1.saturating_sub(by0) < COARSE_BLOCK
            || model.half_angle < 6.0_f64.to_radians();
        // Coarse blocks skip the empty corners of the projected beam bounds.
        // Tiny beams stay on the per-pixel path so no beam can vanish.
        for block_y in (y0..=y1).step_by(COARSE_BLOCK) {
            let block_y1 = (block_y + COARSE_BLOCK - 1).min(y1);
            for block_x in (x0..=x1).step_by(COARSE_BLOCK) {
                let block_x1 = (block_x + COARSE_BLOCK - 1).min(x1);
                if !small_beam
                    && block_misses_cone(projection, *model, block_x, block_x1, block_y, block_y1)
                {
                    continue;
                }
                for py in block_y..=block_y1 {
                    for px in block_x..=block_x1 {
                        let index = py * width + px;
                        let local_index = (py - band_y0) * width + px;
                        let direction = ray(px, py);

                        // Surface image: exact cone/floor (or body) intersection.
                        if depth[index].is_finite() && owner[index] != *fixture_index {
                            let point = camera_origin + direction * depth[index];
                            if let Some((axial, radius, _)) = model.cone_coordinates(point) {
                                let radius_m = (axial * model.tan_half_angle).max(0.05);
                                let defocus = model.defocus_metres(axial);
                                let softness = (SHARP_EDGE_SOFTNESS + defocus / radius_m)
                                    .clamp(SHARP_EDGE_SOFTNESS, 0.9);
                                let edge = edge_profile(radius, softness);
                                if edge > 0.0 {
                                    let offset = point - model.apex;
                                    let perpendicular = offset - model.direction * axial;
                                    let transmission = gobo_transmission(
                                        gobo.as_deref(),
                                        model,
                                        perpendicular,
                                        radius_m,
                                        defocus / radius_m,
                                    );
                                    let facing = surface_facing(normals[index], model.direction);
                                    let attenuation = 1.0 / (1.0 + 0.015 * axial * axial);
                                    let gain = if owner[index] == usize::MAX {
                                        SURFACE_GAIN
                                    } else {
                                        BODY_SURFACE_GAIN * facing
                                    } * edge
                                        * transmission
                                        * attenuation
                                        * *dimmer
                                        * gain_for_distance(axial);
                                    light[local_index][0] += colour_beam.x * gain;
                                    light[local_index][1] += colour_beam.y * gain;
                                    light[local_index][2] += colour_beam.z * gain;
                                }
                            }
                        }

                        // Volumetric shaft along the camera ray. Coefficients
                        // stay constant along the ray; each sample is a cheap
                        // interpolation of axial distance and radial offset.
                        let Some((t0, t1)) = ray_cone_interval(camera_origin, direction, model)
                        else {
                            continue;
                        };
                        let t_start = t0.max(NEAR_PLANE);
                        let mut t_end = t1;
                        if depth[index].is_finite() {
                            t_end = t_end.min(depth[index] - 0.002);
                        }
                        if t_end <= t_start {
                            continue;
                        }
                        let w = camera_origin - model.apex;
                        let ray_ax = direction.dot(model.direction);
                        let w_ax = w.dot(model.direction);
                        let ray_perp = direction - model.direction * ray_ax;
                        let w_perp = w - model.direction * w_ax;
                        let step = (t_end - t_start) / volume_samples as f64;
                        let mut sum = [0.0_f64; 3];
                        for sample in 0..volume_samples {
                            let t = t_start + (sample as f64 + 0.5) * step;
                            let axial = w_ax + t * ray_ax;
                            if axial <= 0.0 || axial > super::BEAM_REACH {
                                continue;
                            }
                            let perpendicular = w_perp + ray_perp * t;
                            let radius_m = (axial * model.tan_half_angle).max(0.05);
                            let radius = (perpendicular.dot(perpendicular)).sqrt() / radius_m;
                            let defocus = model.defocus_metres(axial);
                            let softness = (SHARP_EDGE_SOFTNESS + defocus / radius_m)
                                .clamp(SHARP_EDGE_SOFTNESS, 0.9);
                            let edge = edge_profile(radius, softness);
                            if edge <= 0.0 {
                                continue;
                            }
                            let transmission = gobo_transmission(
                                gobo.as_deref(),
                                model,
                                perpendicular,
                                radius_m,
                                defocus / radius_m,
                            );
                            let falloff = 1.0 / (1.0 + 0.02 * axial * axial);
                            let profile = edge * (1.0 - 0.35 * radius.min(1.0).powi(2));
                            let weight =
                                profile * transmission * falloff * step * VOLUME_DENSITY * *dimmer;
                            sum[0] += colour_beam.x * weight;
                            sum[1] += colour_beam.y * weight;
                            sum[2] += colour_beam.z * weight;
                        }
                        light[local_index][0] += sum[0];
                        light[local_index][1] += sum[1];
                        light[local_index][2] += sum[2];
                    }
                }
            }
        }
    }

    let mut pixels = Vec::with_capacity(width * height);
    for local_y in 0..height {
        let global_y = band_y0 + local_y;
        for px in 0..width {
            let local_index = local_y * width + px;
            let base = colour[global_y * width + px];
            let emitted = light[local_index];
            let tone = [
                tone_map(base[0] + emitted[0]),
                tone_map(base[1] + emitted[1]),
                tone_map(base[2] + emitted[2]),
            ];
            let bytes = openlight_app::Rgb::from_linear(tone).bytes();
            pixels.push([bytes[0], bytes[1], bytes[2], 255]);
        }
    }
    pixels
}

fn gain_for_distance(distance: f64) -> f64 {
    1.0 / (1.0 + 0.08 * distance)
}

fn surface_facing(normal: Vec3, beam_direction: Vec3) -> f64 {
    (-normal.dot(beam_direction)).max(0.08)
}

fn tone_map(value: f64) -> f64 {
    if !value.is_finite() || value <= 0.0 {
        return 0.0;
    }
    1.0 - (-(value * EXPOSURE)).exp()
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

fn gobo_transmission(
    gobo: Option<&str>,
    model: &BeamModel,
    perpendicular: Vec3,
    radius_m: f64,
    blur: f64,
) -> f64 {
    let Some(id) = gobo else {
        return 1.0;
    };
    let Some(mask) = gobo_mask(id) else {
        return 1.0;
    };
    let radius = radius_m.max(0.02);
    let u = perpendicular.dot(model.tangent) / radius;
    let v = perpendicular.dot(model.bitangent) / radius;
    mask.sample_blurred(u, v, blur)
}

fn block_misses_cone(
    projection: &Projection,
    model: BeamModel,
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
) -> bool {
    // Probe one pixel outside the block so a cone sliver on the edge is not
    // missed by the nine-ray test.
    let x0 = x0.saturating_sub(1);
    let x1 = (x1 + 1).min(projection.width - 1);
    let y0 = y0.saturating_sub(1);
    let y1 = (y1 + 1).min(projection.height - 1);
    let xs = [x0, (x0 + x1) / 2, x1];
    let ys = [y0, (y0 + y1) / 2, y1];
    for &px in &xs {
        for &py in &ys {
            let direction = projection.ray(px, py);
            if let Some((t0, t1)) = ray_cone_interval(projection.origin, direction, &model) {
                if t1 > NEAR_PLANE.max(t0) {
                    return false;
                }
            }
        }
    }
    true
}

fn beam_bounds(
    model: BeamModel,
    camera: Camera,
    width: usize,
    height: usize,
) -> Option<(usize, usize, usize, usize)> {
    let viewport = Viewport::new(0.0, 0.0, width as f32, height as f32);
    let end = model.end_distance().min(super::BEAM_REACH);
    let mut points = vec![model.apex];
    for distance in [end * 0.5, end] {
        let centre = model.apex + model.direction * distance;
        let radius = (distance * model.tan_half_angle).max(0.05) * (1.0 + SHARP_EDGE_SOFTNESS)
            + model.defocus_metres(distance)
            + 0.05;
        for index in 0..16 {
            let angle = std::f64::consts::TAU * index as f64 / 16.0;
            let point = centre
                + model.tangent * (angle.cos() * radius)
                + model.bitangent * (angle.sin() * radius);
            points.push(point);
        }
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for point in points {
        match camera.project(point, viewport) {
            Some(screen) => {
                min_x = min_x.min(screen.x);
                max_x = max_x.max(screen.x);
                min_y = min_y.min(screen.y);
                max_y = max_y.max(screen.y);
            }
            None => return Some((0, width - 1, 0, height - 1)),
        }
    }
    if max_x < 0.0 || max_y < 0.0 || min_x > width as f32 || min_y > height as f32 {
        return None;
    }
    let x0 = ((min_x.floor() as i64) - 2).clamp(0, width as i64 - 1) as usize;
    let x1 = ((max_x.ceil() as i64) + 2).clamp(0, width as i64 - 1) as usize;
    let y0 = ((min_y.floor() as i64) - 2).clamp(0, height as i64 - 1) as usize;
    let y1 = ((max_y.ceil() as i64) + 2).clamp(0, height as i64 - 1) as usize;
    (x0 <= x1 && y0 <= y1).then_some((x0, x1, y0, y1))
}

fn ray_cone_interval(origin: Vec3, ray: Vec3, model: &BeamModel) -> Option<(f64, f64)> {
    let w = origin - model.apex;
    let r_ax = ray.dot(model.direction);
    let w_ax = w.dot(model.direction);
    let r_perp = ray - model.direction * r_ax;
    let w_perp = w - model.direction * w_ax;
    let k2 = model.tan_half_angle * model.tan_half_angle;
    let qa = r_perp.dot(r_perp) - k2 * r_ax * r_ax;
    let qb = 2.0 * (w_perp.dot(r_perp) - k2 * w_ax * r_ax);
    let qc = w_perp.dot(w_perp) - k2 * w_ax * w_ax;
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
            // Opens upward: inside the cone lies between the roots.
            (a, b)
        } else if qc <= 0.0 {
            // Opens downward and starts inside: inside runs from now to the
            // far root, not to the near one.
            (0.0, b)
        } else {
            // Opens downward and starts outside: inside starts at the far root.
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

fn sample_grid(alpha: &[f32], size: usize, u: f64, v: f64) -> f64 {
    if !u.is_finite() || !v.is_finite() || u < -1.0 || u > 1.0 || v < -1.0 || v > 1.0 {
        return 0.0;
    }
    let fx = (u * 0.5 + 0.5) * (size - 1) as f64;
    let fy = (v * 0.5 + 0.5) * (size - 1) as f64;
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(size - 1);
    let y1 = (y0 + 1).min(size - 1);
    let tx = (fx - x0 as f64) as f32;
    let ty = (fy - y0 as f64) as f32;
    let top = alpha[y0 * size + x0] * (1.0 - tx) + alpha[y0 * size + x1] * tx;
    let bottom = alpha[y1 * size + x0] * (1.0 - tx) + alpha[y1 * size + x1] * tx;
    f64::from(top * (1.0 - ty) + bottom * ty)
}

/// Nine pre-blurred levels per gobo, from sharp to the maximum blur radius.
/// Adjacent levels blend continuously, so a small focus change always changes
/// the image. Cached masks are sampled once per pixel instead of running the
/// disk kernel for every volumetric step.
struct GoboMask {
    levels: Vec<(usize, Vec<f32>)>,
}

impl GoboMask {
    fn sample_blurred(&self, u: f64, v: f64, blur: f64) -> f64 {
        let last = self.levels.len().saturating_sub(1);
        let position = (blur.clamp(0.0, 0.5) / 0.5) * last as f64;
        let lower = position.floor() as usize;
        let fraction = position - lower as f64;
        let (size, alpha) = &self.levels[lower.min(last)];
        let first = sample_grid(alpha, *size, u, v);
        if fraction <= 0.002 || lower >= last {
            return first;
        }
        let (next_size, next_alpha) = &self.levels[(lower + 1).min(last)];
        first * (1.0 - fraction) + sample_grid(next_alpha, *next_size, u, v) * fraction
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

fn build_gobo(id: &str) -> GoboMask {
    let size = 64;
    let mut alpha = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let u = (x as f64 + 0.5) / size as f64 * 2.0 - 1.0;
            let v = (y as f64 + 0.5) / size as f64 * 2.0 - 1.0;
            let radius = (u * u + v * v).sqrt();
            let value = if radius >= 1.0 {
                0.0
            } else {
                match id {
                    "breakup" => {
                        let holes = [
                            (0.20, 0.10, 0.22),
                            (-0.35, -0.25, 0.25),
                            (0.15, -0.55, 0.18),
                            (-0.45, 0.40, 0.20),
                            (0.55, 0.40, 0.17),
                            (-0.10, 0.60, 0.15),
                        ];
                        if holes
                            .iter()
                            .any(|(cx, cy, r)| ((u - cx).powi(2) + (v - cy).powi(2)).sqrt() < *r)
                        {
                            0.0
                        } else {
                            1.0
                        }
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
                        if centre_dot || ring_dot {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    "star" => {
                        let angle = v.atan2(u);
                        let sector = ((angle - std::f64::consts::FRAC_PI_2) * 5.0
                            / std::f64::consts::TAU)
                            .rem_euclid(1.0);
                        let edge = 0.36 + 0.46 * (1.0 - (2.0 * sector - 1.0).abs());
                        if radius <= edge {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    "ring" => {
                        if radius > 0.52 && radius < 0.88 {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    "slit" => {
                        if u.abs() < 0.18 || (u.abs() > 0.40 && u.abs() < 0.48) {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    _ => 1.0,
                }
            };
            alpha.push(value as f32);
        }
    }
    let mut levels = Vec::with_capacity(9);
    levels.push((size, alpha.clone()));
    for step in 1..9 {
        let blur = 0.5 * step as f64 / 8.0;
        let mut blurred = vec![0.0_f32; size * size];
        for y in 0..size {
            for x in 0..size {
                let u = (x as f64 + 0.5) / size as f64 * 2.0 - 1.0;
                let v = (y as f64 + 0.5) / size as f64 * 2.0 - 1.0;
                let mut sum = 0.0;
                for (dx, dy, weight) in BLUR_TABLE {
                    sum += sample_grid(&alpha, size, u + dx * blur, v + dy * blur) * weight;
                }
                blurred[y * size + x] = sum as f32;
            }
        }
        levels.push((size, blurred));
    }
    GoboMask { levels }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let rig = [fixture(1, (0.0, 0.0, 5.0), Rgb::new(1.0, 0.05, 0.02), 28.0)];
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
        let focus_at_floor = (5.0_f64 / 2.0).ln() / (30.0_f64 / 2.0).ln();
        sharp.focus = Some(focus_at_floor);
        sharp.gobo = Some("dots".into());
        let camera = Camera::new(Vec3::new(0.0, -10.0, 5.0), 0.0, -22.0);
        let focused = render_scene(std::slice::from_ref(&sharp), camera, 180, 140);

        let mut defocused = sharp.clone();
        defocused.focus = Some(0.0);
        let soft = render_scene(&[defocused], camera, 180, 140);

        let gradient = |image: &LightImage| -> f64 {
            let mut sum = 0.0;
            for y in 1..image.height - 1 {
                for x in 1..image.width - 1 {
                    let centre = brightness(image.pixel(x, y));
                    let right = brightness(image.pixel(x + 1, y));
                    let down = brightness(image.pixel(x, y + 1));
                    if centre > 45.0 || right > 45.0 || down > 45.0 {
                        sum += (centre - right).powi(2) + (centre - down).powi(2);
                    }
                }
            }
            sum
        };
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
        let camera = Camera::new(Vec3::new(0.0, -12.0, 6.0), 0.0, -10.0);
        for count in [64usize, 500, 4096] {
            let rig = benchmark_rig(count);
            let (width, height) = render_size(960.0, 675.0, &rig);
            let runs = if count >= 4096 {
                2
            } else if count >= 500 {
                4
            } else {
                10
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
    fn render_size_keeps_the_tile_aspect_for_narrow_and_huge_rigs() {
        let large = benchmark_rig(4096);
        let (w, h) = render_size(120.0, 400.0, &large);
        assert!(w >= 12 && h >= 12);
        assert!(
            ((w as f64 / h as f64) - 0.3).abs() < 0.03,
            "narrow tile keeps aspect: {w}x{h}"
        );
        let (w, h) = render_size(960.0, 675.0, &large);
        assert!(w >= 12 && h >= 12);
        assert!(
            ((w as f64 / h as f64) - (960.0 / 675.0)).abs() < 0.03,
            "huge rig keeps aspect: {w}x{h}"
        );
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
        let (w, h) = render_size(960.0, 675.0, &rig);
        assert!(w > 0 && h > 0 && w * h <= 500_000);
    }
}
