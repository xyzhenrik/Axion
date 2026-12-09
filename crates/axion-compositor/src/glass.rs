//! Glass in the compositor: the shapes the UI describes, and the pass that draws them with
//! `axion-liquid`.
//!
//! The UI animates its own geometry (press swell, drag stretch, morphs) and hands in the shapes
//! of the frame in physical pixels. Each [`Layer::Glass`](crate::Layer::Glass) becomes a
//! driven `axion_liquid::Scene` (no springs of its own, the host owns the motion) that is drawn
//! straight over the frame built so far.

use axion_liquid::{Appearance, ContainerId, Glass, Material, Rect, Renderer, Scene, Shape};
use glam::Vec2;
use std::collections::HashMap;

/// A set of shapes that connect: they flow into each other within `fillet` pixels. Groups are
/// identified by `id` (any number, unique within one glass pass); all members should carry the
/// same `fillet` (the widest one wins).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MergeGroup {
    pub id: u32,
    /// Smooth-union radius in pixels: how far apart two members still connect.
    pub fillet: f32,
}

/// The part a shape plays in its group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassRole {
    /// A glass surface of its own.
    #[default]
    Surface,
    /// Only joins its group (the bridge between a popover and its anchor): it has no material of
    /// its own, the average of the glass it joins instead.
    Bridge,
}

/// One glass element: a rounded rectangle (capsules and circles are special cases), in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassShape {
    pub center: Vec2,
    pub half_size: Vec2,
    pub corner_radius: f32,
    /// Squash and stretch along `stretch_angle`: x scales along the angle, y across it.
    /// `(1, 1)` is undeformed; keep `x * y ≈ 1` to preserve area like a liquid.
    pub stretch: Vec2,
    /// Direction of the stretch in radians (screen space).
    pub stretch_angle: f32,
    /// The merge group this shape belongs to. Shapes only ever connect with members of their
    /// own group (smooth union with the group's fillet); everything else, ungrouped shapes
    /// and other groups alike, is a drop of its own, however close its neighbours are.
    pub group: Option<MergeGroup>,
    /// Press glow (0–1): the light a pressed glass gathers, pouring in from its centre.
    pub glow: f32,
    /// What the shape is within its group (see [`GlassRole`]).
    pub role: GlassRole,
    /// How much of the material's drop shadow this shape casts (0-1; 1 = all of it). A glass
    /// *button* casts none: a shadow around a small control reads as a dark plate behind it.
    pub shadow: f32,
}

impl GlassShape {
    pub fn rounded_rect(center: Vec2, half_size: Vec2, corner_radius: f32) -> Self {
        Self {
            center,
            half_size,
            corner_radius,
            stretch: Vec2::ONE,
            stretch_angle: 0.0,
            group: None,
            glow: 0.0,
            role: GlassRole::Surface,
            shadow: 1.0,
        }
    }

    pub fn capsule(center: Vec2, half_size: Vec2) -> Self {
        Self::rounded_rect(center, half_size, half_size.min_element())
    }

    pub fn circle(center: Vec2, radius: f32) -> Self {
        Self::rounded_rect(center, Vec2::splat(radius), radius)
    }

    /// Signed distance from `p` to the undeformed shape (negative inside). Used for hit-testing.
    pub fn distance(&self, p: Vec2) -> f32 {
        let r = self.corner_radius.min(self.half_size.min_element()).max(0.0);
        let q = (p - self.center).abs() - self.half_size + Vec2::splat(r);
        q.max(Vec2::ZERO).length() + q.max_element().min(0.0) - r
    }

    pub fn contains(&self, p: Vec2) -> bool {
        self.distance(p) <= 0.0
    }
}

/// How one glass layer looks: the material of its shapes and the system-wide settings they are
/// resolved against. Built by the UI's theme from the configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassParams {
    /// The material of every shape in the layer (a tinted button's has a tint).
    pub material: Material,
    /// The dark colour scheme. Large glass follows it; small glass too unless
    /// [`GlassParams::adapt_to_content`].
    pub dark: bool,
    /// iOS 27's slider: 0 ultra clear, 0.5 the kit's values, 1 fully tinted.
    pub transparency: f32,
    /// Frostier, more opaque glass.
    pub reduce_transparency: bool,
    /// Stronger edges.
    pub increase_contrast: bool,
    /// Small glass flips light/dark with the content behind it.
    pub adapt_to_content: bool,
    /// Figma corner smoothing of every outline (0.6: Apple's continuous corners).
    pub corner_smoothing: f32,
    /// Direction of the specular light, degrees, 0 = from the top, clockwise.
    pub light_angle: f32,
    /// How present the layer is (0–1): a fading layer loses lensing, tone, tint, light and
    /// shadow together.
    pub presence: f32,
    /// Physical pixels per logical pixel: the material's lengths are logical.
    pub scale: f32,
}

impl Default for GlassParams {
    fn default() -> Self {
        Self {
            material: Material::regular(),
            dark: false,
            transparency: 0.5,
            reduce_transparency: false,
            increase_contrast: false,
            adapt_to_content: false,
            corner_smoothing: axion_liquid::IOS_SMOOTHING,
            light_angle: 0.0,
            presence: 1.0,
            scale: 1.0,
        }
    }
}

impl GlassParams {
    /// The system-wide settings of this layer, as the liquid scene takes them.
    pub fn appearance(&self) -> Appearance {
        Appearance {
            dark: self.dark,
            transparency: self.transparency,
            reduce_transparency: self.reduce_transparency,
            increase_contrast: self.increase_contrast,
            reduce_motion: false,
            adapt_to_content: self.adapt_to_content,
        }
    }

    /// Calls `f` with every number that makes two params look different (for fingerprints).
    pub(crate) fn feed(&self, f: &mut impl FnMut(f32)) {
        let m = &self.material;
        let tone = |t: &axion_liquid::Tone, f: &mut dyn FnMut(f32)| {
            [t.lift, t.luminance, t.luminance_mix, t.lighten, t.darken_to, t.darken].into_iter().for_each(f)
        };
        [
            m.refraction,
            m.depth,
            m.dispersion,
            m.frost,
            m.splay,
            m.specular,
            m.rim,
            m.rim_shade,
            m.hairline,
            m.edge,
        ]
        .into_iter()
        .for_each(&mut *f);
        [m.shadow.offset_y, m.shadow.blur, m.shadow.opacity, m.dim, f32::from(m.adaptive)]
            .into_iter()
            .for_each(&mut *f);
        tone(&m.light_tone, &mut *f);
        tone(&m.dark_tone, &mut *f);
        if let Some(t) = m.tint {
            [t.r, t.g, t.b, t.a].into_iter().for_each(&mut *f);
        }
        [
            f32::from(self.dark),
            self.transparency,
            f32::from(self.reduce_transparency),
            f32::from(self.increase_contrast),
            f32::from(self.adapt_to_content),
            self.corner_smoothing,
            self.light_angle,
            self.presence,
            self.scale,
        ]
        .into_iter()
        .for_each(f);
    }
}

/// The driven liquid scene of one glass layer: every shape at the pose the UI gave it.
pub(crate) fn build_scene(shapes: &[GlassShape], params: &GlassParams) -> Scene {
    let scale = params.scale.max(0.01);
    let mut scene = Scene::new();
    scene.physics = false;
    scene.glass_on_glass = false;
    scene.appearance = params.appearance();
    scene.set_light_angle(params.light_angle);
    scene.update(0.0);

    let mut containers: HashMap<u32, ContainerId> = HashMap::new();
    let (mut glow, mut touch) = (0.0_f32, (Vec2::ZERO, 0.0_f32));
    for shape in shapes {
        let half = shape.half_size / scale;
        let center = shape.center / scale;
        let mut material = params.material;
        material.shadow.opacity *= shape.shadow.clamp(0.0, 1.0);
        let corner =
            Shape::Smooth { radius: shape.corner_radius / scale, smoothing: params.corner_smoothing };
        let mut glass = Glass::new(Rect::centered(center, half * 2.0)).shape(corner).material(material);
        if let Some(group) = shape.group {
            let fillet = group.fillet / scale;
            let id = *containers.entry(group.id).or_insert_with(|| scene.add_container(fillet, 0));
            // The widest fillet of a group wins.
            if scene.container(id).is_some_and(|c| c.spacing < fillet) {
                scene.set_container_spacing(id, fillet);
            }
            glass = glass.container(id);
        }
        if shape.role == GlassRole::Bridge {
            glass = glass.bridge();
        }
        let id = scene.add(glass);
        scene.set_presence(id, params.presence);
        let glow_here = shape.glow.clamp(0.0, 1.0);
        if glow_here > 0.0 {
            scene.set_press(id, glow_here);
            if glow_here > glow {
                glow = glow_here;
                touch = (center, half.max_element() * TOUCH_REACH);
            }
        }
        // x along, y across: the liquid's stretch keeps the area, so only the ratio counts.
        let along = (shape.stretch.x.max(0.05) / shape.stretch.y.max(0.05)).sqrt();
        if (along - 1.0).abs() > 1e-4 {
            let (sin, cos) = shape.stretch_angle.sin_cos();
            scene.set_stretch(id, Vec2::new(cos, sin), along - 1.0);
        }
    }
    scene.set_touch(touch.0, touch.1, glow);
    scene
}

/// How far a press glow reaches, in half-sizes of the glass it lights.
const TOUCH_REACH: f32 = 1.2;

/// Draws glass layers with `axion-liquid`.
pub(crate) struct GlassPass {
    renderer: Renderer,
}

impl GlassPass {
    /// `format` is the sRGB view format of the compositor's target.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        Self { renderer: Renderer::new(device, format) }
    }

    /// Starts a frame (see `Renderer::begin_frame`).
    pub fn begin_frame(&mut self) {
        self.renderer.begin_frame();
    }

    /// Draws `shapes` over `texture` (the frame so far; `view` is its sRGB view).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        view: &wgpu::TextureView,
        size: (u32, u32),
        shapes: &[GlassShape],
        params: &GlassParams,
    ) {
        if shapes.is_empty() || params.presence <= 0.0 {
            return;
        }
        let scene = build_scene(shapes, params);
        self.renderer.render_over(
            device,
            queue,
            encoder,
            texture,
            view,
            size,
            params.scale.max(0.01),
            &scene,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(scale: f32) -> GlassParams {
        GlassParams { scale, ..GlassParams::default() }
    }

    #[test]
    fn shapes_become_points_at_the_ui_scale() {
        let scene = build_scene(&[GlassShape::circle(Vec2::new(200.0, 100.0), 40.0)], &params(2.0));
        let id = scene.ids().next().unwrap();
        assert_eq!(scene.current_frame(id), Some(Rect::new(80.0, 30.0, 40.0, 40.0)));
    }

    #[test]
    fn only_declared_groups_share_a_container() {
        let group = Some(MergeGroup { id: 7, fillet: 20.0 });
        let shape = |x: f32, group| GlassShape { group, ..GlassShape::circle(Vec2::new(x, 50.0), 20.0) };
        let scene = build_scene(
            &[shape(30.0, group), shape(75.0, group), shape(120.0, None), shape(160.0, None)],
            &params(1.0),
        );
        let containers: Vec<_> = scene.ids().map(|id| scene.glass(id).unwrap().container).collect();
        assert_eq!(containers.iter().filter(|c| c.is_some()).count(), 2);
        assert_eq!(containers[0], containers[1], "one group, one container");
        assert!(containers[2].is_none() && containers[3].is_none(), "buttons side by side never connect");
        let c = containers[0].unwrap();
        assert_eq!(scene.container(c).map(|c| c.spacing), Some(20.0), "the fillet is the merge distance");
    }

    #[test]
    fn the_widest_fillet_of_a_group_wins() {
        let at = |x: f32, fillet| GlassShape {
            group: Some(MergeGroup { id: 1, fillet }),
            ..GlassShape::circle(Vec2::new(x, 50.0), 20.0)
        };
        let scene = build_scene(&[at(30.0, 10.0), at(80.0, 30.0)], &params(1.0));
        let c = scene.ids().next().and_then(|id| scene.glass(id).unwrap().container).unwrap();
        assert_eq!(scene.container(c).map(|c| c.spacing), Some(30.0));
    }

    #[test]
    fn bridges_press_and_stretch_carry_over() {
        let mut bridge = GlassShape::circle(Vec2::new(50.0, 50.0), 20.0);
        bridge.role = GlassRole::Bridge;
        let mut pressed = GlassShape::circle(Vec2::new(150.0, 50.0), 20.0);
        pressed.glow = 0.8;
        pressed.stretch = Vec2::new(1.21, 1.0 / 1.21);
        let scene = build_scene(&[bridge, pressed], &params(1.0));
        let ids: Vec<_> = scene.ids().collect();
        assert!(scene.glass(ids[0]).unwrap().bridge && !scene.glass(ids[1]).unwrap().bridge);
        assert!((scene.stretch_of(ids[1]) - 0.21).abs() < 1e-3, "{}", scene.stretch_of(ids[1]));
        assert_eq!(scene.stretch_of(ids[0]), 0.0);
        assert_eq!(scene.touch_intensity(), 0.8);
    }

    #[test]
    fn a_button_casts_only_its_share_of_the_shadow() {
        let mut button = GlassShape::circle(Vec2::new(50.0, 50.0), 20.0);
        button.shadow = 0.0;
        let scene = build_scene(&[button], &params(1.0));
        let id = scene.ids().next().unwrap();
        assert_eq!(scene.glass(id).unwrap().material.shadow.opacity, 0.0);
    }

    #[test]
    fn presence_scales_every_strength() {
        let scene = build_scene(
            &[GlassShape::circle(Vec2::new(50.0, 50.0), 20.0)],
            &GlassParams { presence: 0.4, ..params(1.0) },
        );
        let id = scene.ids().next().unwrap();
        assert_eq!(scene.presence_of(id), 0.4);
    }

    #[test]
    fn default_glass_is_the_kits_regular_material() {
        assert_eq!(GlassParams::default().material, Material::regular());
    }
}
