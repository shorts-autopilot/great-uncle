//! The 3D Viewer pane.
//!
//! The pure renderer in [`openlight_desktop::view3d::light`] draws the solid
//! stage and the additive light into one sRGB image. This file owns the pane's
//! input, caches the image texture, and paints crisp labels on top.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use eframe::egui::{
    pos2, vec2, Align2, Color32, ColorImage, FontId, Painter, PointerButton, Rect, Sense,
    TextureHandle, TextureOptions, Ui,
};
use openlight_app::{Rgb, RigFixture, RigPosition};
use openlight_desktop::view3d::light::{render_size, LightImage, SceneRenderer};
use openlight_desktop::view3d::{Camera, ScreenPoint, Vec3, Viewport, NEAR_PLANE};
use openlight_desktop::workspace::WindowId;

use super::Desktop;

const LABEL: Color32 = Color32::from_rgb(224, 228, 234);
const MUTED: Color32 = Color32::from_rgb(150, 157, 168);
const MAX_LABELS: usize = 64;

#[derive(Clone, Copy, PartialEq)]
struct RenderKey {
    rect_bits: [u32; 4],
    pixel_size: (usize, usize),
    rig: u64,
    camera: Camera,
}

/// Per-viewer rendered texture. It is invalidated by camera, tile or rig
/// changes, so normal UI repaints reuse the same texture.
#[derive(Default)]
pub(super) struct ViewerRenderCache {
    key: Option<RenderKey>,
    texture: Option<TextureHandle>,
    renderer: SceneRenderer,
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
            // context menu. The press has to have begun on this pane.
            let (secondary, delta, press_origin) = ui.input(|input| {
                (
                    input.pointer.secondary_down(),
                    input.pointer.delta(),
                    input.pointer.press_origin(),
                )
            });
            let owns_press = press_origin.is_some_and(|origin| {
                rect.contains(origin) && ui.ctx().layer_id_at(origin) == Some(ui.layer_id())
            });
            if secondary && owns_press && (delta.x != 0.0 || delta.y != 0.0) {
                camera.pan(f64::from(delta.x), f64::from(delta.y), viewport);
            }
        }
        self.cameras.insert(id, camera);

        let rig = self.snapshot.listings.rig.as_slice();
        let cache = self.viewer_renders.entry(id).or_default();
        let painter = ui.painter().with_clip_rect(rect);
        paint_stage(ui.ctx(), cache, &painter, rect, rig, camera);
    }
}

/// Paint the stage image and its labels inside `rect`.
fn paint_stage(
    ctx: &eframe::egui::Context,
    cache: &mut ViewerRenderCache,
    painter: &Painter,
    rect: Rect,
    rig: &[RigFixture],
    camera: Camera,
) {
    painter.rect_filled(rect, 0.0, Color32::from_rgb(5, 6, 9));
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

    let pixels_per_point = f64::from(ctx.pixels_per_point().max(0.5));
    let pixel_size = render_size(
        (f64::from(rect.width()) * pixels_per_point) as f32,
        (f64::from(rect.height()) * pixels_per_point) as f32,
    );
    let key = RenderKey {
        rect_bits: [
            rect.min.x.to_bits(),
            rect.min.y.to_bits(),
            rect.width().to_bits(),
            rect.height().to_bits(),
        ],
        pixel_size,
        rig: rig_fingerprint(rig),
        camera,
    };
    if cache.key != Some(key) || cache.texture.is_none() {
        let image = cache
            .renderer
            .render(rig, camera, pixel_size.0, pixel_size.1);
        let texture = rgba_image(&image);
        match &mut cache.texture {
            Some(handle) => handle.set(texture, TextureOptions::LINEAR),
            None => {
                cache.texture =
                    Some(ctx.load_texture("view3d-stage", texture, TextureOptions::LINEAR));
            }
        }
        cache.key = Some(key);
    }
    if let Some(texture) = &cache.texture {
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    let viewport = viewport_for(rect);
    let mut ordered: Vec<(f64, &RigFixture)> = rig
        .iter()
        .filter_map(|fixture| {
            let depth = camera.depth(stage_point(fixture.position));
            (depth > NEAR_PLANE).then_some((depth, fixture))
        })
        .collect();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (index, (_, fixture)) in ordered.iter().enumerate() {
        let Some(point) = camera.project(stage_point(fixture.position), viewport) else {
            continue;
        };
        let marker = if fixture.error.is_some() {
            MUTED
        } else {
            fixture_colour(fixture.color)
        };
        if index < 64 {
            painter.circle_filled(pos2(point.x, point.y), 3.0, marker);
        }
        if index < MAX_LABELS {
            paint_label(painter, point, fixture.number);
        }
    }
}

fn rgba_image(image: &LightImage) -> ColorImage {
    let mut bytes = Vec::with_capacity(image.width * image.height * 4);
    for pixel in &image.pixels {
        bytes.extend_from_slice(pixel);
    }
    ColorImage::from_rgba_unmultiplied([image.width, image.height], &bytes)
}

fn rig_fingerprint(rig: &[RigFixture]) -> u64 {
    let mut hasher = DefaultHasher::new();
    rig.len().hash(&mut hasher);
    for fixture in rig {
        fixture.number.hash(&mut hasher);
        for value in [
            fixture.position.x,
            fixture.position.y,
            fixture.position.z,
            fixture.pan_degrees,
            fixture.tilt_degrees,
            fixture.dimmer,
            fixture.color.r,
            fixture.color.g,
            fixture.color.b,
            fixture.color_linear[0],
            fixture.color_linear[1],
            fixture.color_linear[2],
            fixture.beam_degrees,
            fixture.optics.focus_near_m,
            fixture.optics.focus_far_m,
            fixture.optics.aperture_m,
            fixture.optics.default_focus,
        ] {
            value.to_bits().hash(&mut hasher);
        }
        fixture.focus.map(f64::to_bits).hash(&mut hasher);
        fixture.gobo.hash(&mut hasher);
        fixture.error.hash(&mut hasher);
    }
    hasher.finish()
}

fn viewport_for(rect: Rect) -> Viewport {
    Viewport {
        x: rect.min.x,
        y: rect.min.y,
        width: rect.width(),
        height: rect.height(),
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
    use openlight_desktop::view3d::light::render_scene;

    fn fixture(number: u16, z: f64, dimmer: f64) -> RigFixture {
        RigFixture {
            number,
            position: RigPosition::new(0.0, 0.0, z),
            pan_degrees: 0.0,
            tilt_degrees: 0.0,
            dimmer,
            color: Rgb::new(1.0, 1.0, 1.0),
            color_linear: Rgb::new(1.0, 1.0, 1.0).to_linear(),
            beam_degrees: 20.0,
            focus: None,
            gobo: None,
            optics: Default::default(),
            error: None,
        }
    }

    #[test]
    fn a_tile_paints_its_stage_inside_itself() {
        let rect = Rect::from_min_size(pos2(640.0, 130.0), vec2(400.0, 300.0));
        let rig = [fixture(1, 4.0, 1.0)];
        let ctx = eframe::egui::Context::default();
        let mut cache = ViewerRenderCache::default();
        let output = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ctx| {
                let painter = ctx.layer_painter(eframe::egui::LayerId::background());
                paint_stage(ctx, &mut cache, &painter, rect, &rig, Camera::default());
            },
        );
        let image = output
            .shapes
            .iter()
            .find(|clipped| clipped.shape.visual_bounding_rect() == rect);
        assert!(image.is_some(), "the stage image fills the tile");
        let inside = output.shapes.iter().any(|clipped| {
            let bounds = clipped.shape.visual_bounding_rect();
            bounds.area() < rect.area() * 0.5 && rect.contains_rect(bounds)
        });
        assert!(inside, "labels and markers stay inside the tile");
        assert!(cache.texture.is_some());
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
        assert_eq!(hit, Some(own));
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
    fn the_render_cache_key_changes_with_the_rig() {
        let a = fixture(1, 5.0, 1.0);
        let mut b = a.clone();
        b.dimmer = 0.5;
        assert_ne!(
            rig_fingerprint(std::slice::from_ref(&a)),
            rig_fingerprint(&[b])
        );
        assert_eq!(
            rig_fingerprint(std::slice::from_ref(&a)),
            rig_fingerprint(&[a])
        );
    }

    #[test]
    fn a_small_tile_produces_a_small_image() {
        let rig = [fixture(1, 4.0, 1.0)];
        let (w, h) = render_size(120.0, 90.0);
        assert_eq!((w, h), (120, 90));
        let image = render_scene(&rig, Camera::default(), 32, 24);
        assert_eq!(image.pixels.len(), 32 * 24);
    }

    #[test]
    fn the_stage_texture_uses_display_pixels_for_high_dpi_tiles() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
        let rig = [fixture(1, 4.0, 1.0)];
        let ctx = eframe::egui::Context::default();
        ctx.set_pixels_per_point(1.5);
        let mut cache = ViewerRenderCache::default();
        let _ = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ctx| {
                let painter = ctx.layer_painter(eframe::egui::LayerId::background());
                paint_stage(ctx, &mut cache, &painter, rect, &rig, Camera::default());
            },
        );
        let key = cache.key.expect("the stage rendered");
        assert_eq!(key.pixel_size, (600, 450));
    }
}
