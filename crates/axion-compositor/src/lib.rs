//! Builds each window frame from a [`Scene`]: an ordered list of layers.
//!
//! - [`Layer::Image`]: a texture (a page frame, a thumbnail).
//! - [`Layer::Content`]: rounded rectangles, text and icons on top.
//!
//! Layers render into one offscreen target, which is blitted to the window. All coordinates are
//! physical pixels with the origin top-left, and colours are sRGB-encoded (CEF frames are too),
//! blended as on the web.
//!
//! [`kit::KitCompositor`] is the compositor of the macOS rebuild: it draws `axion-kit` draw
//! lists with `axion-glass`. [`Compositor`] stays the path of the current `axion-ui` screens
//! until they are migrated.

pub mod headless;
mod icons;
pub mod kit;
pub mod kit_glass;
mod probe;

/// Cells per side of a page palette measurement ([`Compositor::sample_palette`]).
pub const PALETTE_CELLS: u32 = 32;

use bytemuck::{Pod, Zeroable};
use glam::Vec2;
pub use glyphon;
use glyphon::{Cache, ColorMode, CustomGlyph, Resolution, SwashCache, TextAtlas, TextRenderer, Viewport};
pub use icons::{Icon, IconWeight};

const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// An axis-aligned rectangle in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Vec2,
    pub size: Vec2,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { origin: Vec2::new(x, y), size: Vec2::new(w, h) }
    }

    pub fn center(&self) -> Vec2 {
        self.origin + self.size * 0.5
    }

    pub fn contains(&self, p: Vec2) -> bool {
        p.cmpge(self.origin).all() && p.cmplt(self.origin + self.size).all()
    }

    pub fn inset(&self, by: f32) -> Rect {
        Rect { origin: self.origin + by, size: (self.size - 2.0 * by).max(Vec2::ZERO) }
    }
}

/// How the window's surface treats the alpha channel (see [`Compositor::set_window_shape`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SurfaceAlpha {
    /// The surface is opaque: no transparent corners.
    #[default]
    Opaque,
    /// Straight alpha (colour is not multiplied by alpha).
    PostMultiplied,
    /// Pre-multiplied alpha (colour is already multiplied by alpha).
    PreMultiplied,
}

/// A filled rounded rectangle, or a soft shadow when `softness > 0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub rect: Rect,
    pub radius: f32,
    /// sRGB, straight alpha.
    pub color: [f32; 4],
    /// 0 for a crisp, anti-aliased edge; otherwise the blur radius of a shadow.
    pub softness: f32,
    /// Draw only a ring of this width (physical px) inside the edge, e.g. a card's border.
    /// 0: filled.
    pub ring: f32,
    /// A shadow that is trimmed where its shape lies, so a translucent card above it doesn't
    /// darken.
    pub knockout: bool,
}

impl Quad {
    pub fn fill(rect: Rect, radius: f32, color: [f32; 4]) -> Self {
        Self { rect, radius, color, softness: 0.0, ring: 0.0, knockout: false }
    }

    /// CSS-like `box-shadow: 0 offset_y blur color`.
    pub fn shadow(rect: Rect, radius: f32, offset_y: f32, blur: f32, color: [f32; 4]) -> Self {
        let rect = Rect { origin: rect.origin + Vec2::new(0.0, offset_y), size: rect.size };
        Self { rect, radius, color, softness: blur, ring: 0.0, knockout: false }
    }

    /// A shadow for a card that is not drawn under the card's own shape.
    pub fn card_shadow(rect: Rect, radius: f32, offset_y: f32, blur: f32, color: [f32; 4]) -> Self {
        Self { knockout: true, ..Self::shadow(rect, radius, offset_y, blur, color) }
    }

    /// An outline `width` px wide, drawn inside the edge of `rect`.
    pub fn ring(rect: Rect, radius: f32, width: f32, color: [f32; 4]) -> Self {
        Self { rect, radius, color, softness: 0.0, ring: width.max(0.0), knockout: false }
    }
}

/// An icon from the design's set, drawn in `rect` (square) with `color`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconDraw {
    pub icon: Icon,
    pub weight: IconWeight,
    pub rect: Rect,
    pub color: [f32; 4],
    /// Clockwise degrees about the centre (quantized).
    pub rotation: f32,
}

/// A texture placed in the frame.
pub struct ImageDraw<'a> {
    pub texture: &'a wgpu::TextureView,
    pub rect: Rect,
    /// Part of the texture to show, in 0–1 texture coordinates. A one-texel-thin `uv` stretches
    /// the texture's edge across `rect` (edge extension behind the bar).
    pub uv: Rect,
    pub radius: f32,
    pub opacity: f32,
}

impl<'a> ImageDraw<'a> {
    pub fn new(texture: &'a wgpu::TextureView, rect: Rect) -> Self {
        Self { texture, rect, uv: Rect::new(0.0, 0.0, 1.0, 1.0), radius: 0.0, opacity: 1.0 }
    }
}

/// Solid shapes, then images, then icons and text - all above what was drawn before.
#[derive(Default)]
pub struct Content<'a> {
    pub quads: Vec<Quad>,
    pub images: Vec<ImageDraw<'a>>,
    pub icons: Vec<IconDraw>,
    pub text: Vec<glyphon::TextArea<'a>>,
    /// Draw only inside this rectangle (physical px), e.g. a scrolled list.
    pub clip: Option<Rect>,
}

impl Content<'_> {
    pub fn is_empty(&self) -> bool {
        self.quads.is_empty() && self.images.is_empty() && self.icons.is_empty() && self.text.is_empty()
    }
}

pub enum Layer<'a> {
    Image(ImageDraw<'a>),
    Content(Content<'a>),
}

pub struct Scene<'a> {
    /// sRGB background behind the first layer.
    pub clear: [f32; 4],
    pub layers: Vec<Layer<'a>>,
}

impl Scene<'_> {
    /// The texture views the scene shows. A caller comparing [`Scene::fingerprint`]s keeps
    /// the previous scene's alive until the comparison, so no new view can take an old one's
    /// identity.
    pub fn textures(&self) -> Vec<wgpu::TextureView> {
        let mut out = Vec::new();
        for layer in &self.layers {
            match layer {
                Layer::Image(i) => out.push(i.texture.clone()),
                Layer::Content(c) => out.extend(c.images.iter().map(|i| i.texture.clone())),
            }
        }
        out
    }

    /// A hash of everything the scene draws: two scenes with the same fingerprint render the
    /// same pixels, as long as the textures they show kept their content (textures count by
    /// identity, so the caller mixes in what changes their content, e.g. page frame serials,
    /// and keeps the previous scene's [`Scene::textures`] alive). Text counts by its laid-out
    /// glyphs. Lets a window skip compositing a frame that would look like the one it shows.
    pub fn fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        self.layer_fingerprints().hash(&mut h);
        h.finish()
    }

    /// [`Scene::fingerprint`] in parts: the clear colour's, then each layer's (a debug aid:
    /// which layer changed).
    pub fn layer_fingerprints(&self) -> Vec<u64> {
        use std::hash::{Hash, Hasher};
        let mut out = Vec::with_capacity(self.layers.len() + 1);
        let f = |h: &mut std::hash::DefaultHasher, v: f32| v.to_bits().hash(h);
        let v2 = |h: &mut std::hash::DefaultHasher, v: Vec2| {
            f(h, v.x);
            f(h, v.y);
        };
        let rect = |h: &mut std::hash::DefaultHasher, r: &Rect| {
            v2(h, r.origin);
            v2(h, r.size);
        };
        let color = |h: &mut std::hash::DefaultHasher, c: &[f32; 4]| c.iter().for_each(|&c| f(h, c));
        let image = |h: &mut std::hash::DefaultHasher, i: &ImageDraw<'_>| {
            i.texture.hash(h);
            rect(h, &i.rect);
            rect(h, &i.uv);
            f(h, i.radius);
            f(h, i.opacity);
        };
        let mut h = std::hash::DefaultHasher::new();
        color(&mut h, &self.clear);
        out.push(h.finish());
        for layer in &self.layers {
            let mut h = std::hash::DefaultHasher::new();
            match layer {
                Layer::Image(i) => {
                    0u8.hash(&mut h);
                    image(&mut h, i);
                }
                Layer::Content(c) => {
                    2u8.hash(&mut h);
                    c.clip.is_some().hash(&mut h);
                    if let Some(clip) = &c.clip {
                        rect(&mut h, clip);
                    }
                    c.quads.len().hash(&mut h);
                    for q in &c.quads {
                        rect(&mut h, &q.rect);
                        f(&mut h, q.radius);
                        color(&mut h, &q.color);
                        f(&mut h, q.softness);
                        f(&mut h, q.ring);
                        q.knockout.hash(&mut h);
                    }
                    c.images.len().hash(&mut h);
                    for i in &c.images {
                        image(&mut h, i);
                    }
                    c.icons.len().hash(&mut h);
                    for i in &c.icons {
                        i.icon.hash(&mut h);
                        i.weight.hash(&mut h);
                        rect(&mut h, &i.rect);
                        color(&mut h, &i.color);
                        f(&mut h, i.rotation);
                    }
                    c.text.len().hash(&mut h);
                    for t in &c.text {
                        hash_text_area(&mut h, t);
                    }
                }
            }
            out.push(h.finish());
        }
        out
    }
}

/// What a text area draws: its place, bounds, colour, custom glyphs and laid-out glyphs.
fn hash_text_area(h: &mut std::hash::DefaultHasher, t: &glyphon::TextArea<'_>) {
    use std::hash::Hash;
    t.left.to_bits().hash(h);
    t.top.to_bits().hash(h);
    t.scale.to_bits().hash(h);
    (t.bounds.left, t.bounds.top, t.bounds.right, t.bounds.bottom).hash(h);
    t.default_color.0.hash(h);
    t.custom_glyphs.len().hash(h);
    for g in t.custom_glyphs {
        g.id.hash(h);
        for v in [g.left, g.top, g.width, g.height] {
            v.to_bits().hash(h);
        }
        g.color.map(|c| c.0).hash(h);
        g.snap_to_physical_pixel.hash(h);
    }
    for run in t.buffer.layout_runs() {
        run.line_y.to_bits().hash(h);
        run.glyphs.len().hash(h);
        for g in run.glyphs {
            g.font_id.hash(h);
            g.glyph_id.hash(h);
            for v in [g.x, g.y, g.w, g.font_size, g.x_offset, g.y_offset] {
                v.to_bits().hash(h);
            }
            g.color_opt.map(|c| c.0).hash(h);
        }
        run.decorations.len().hash(h);
        for d in run.decorations {
            d.glyph_range.hash(h);
            d.color_opt.map(|c| c.0).hash(h);
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewportUniform {
    size: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct QuadInstance {
    rect: [f32; 4],
    color: [f32; 4],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ImageUniform {
    rect: [f32; 4],
    uv: [f32; 4],
    viewport: [f32; 2],
    radius: f32,
    opacity: f32,
}

struct Targets {
    size: (u32, u32),
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    quad_pipeline: wgpu::RenderPipeline,
    quad_bind_group: wgpu::BindGroup,
    viewport_buffer: wgpu::Buffer,
    image_layout: wgpu::BindGroupLayout,
    image_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,
    /// The present blit for a surface with pre-multiplied alpha (colour times coverage).
    blit_premultiplied_pipeline: wgpu::RenderPipeline,
    /// The window's corner radius (physical px) and how its surface treats alpha, see
    /// [`Compositor::set_window_shape`].
    window_radius: f32,
    /// Corner smoothing of every rounded rectangle (see [`Compositor::set_corner_smoothing`]).
    window_alpha: SurfaceAlpha,
    sampler: wgpu::Sampler,
    text_atlas: TextAtlas,
    text_viewport: Viewport,
    text_batches: Vec<TextRenderer>,
    swash: SwashCache,
    empty_text: glyphon::Buffer,
    /// The page's top band, for the bars' tint (see [`Compositor::probe_band`]).
    band_probe: Option<probe::LuminanceProbe>,
    /// The bars' tint as a row of colours (see [`Compositor::band_texture`]).
    band: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// The page palette (see [`Compositor::sample_palette`]).
    palette: probe::LuminanceProbe,
    targets: Option<Targets>,
    /// The target [`Compositor::draw_over`] draws into.
    overlay: Option<Targets>,
    /// The texture last presented (what [`Compositor::read_back`] reads).
    presented: Option<wgpu::Texture>,
    /// The next text renderer free in this frame (one per content layer).
    next_text_batch: usize,
}

impl Compositor {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        output_format: wgpu::TextureFormat,
        fonts: &mut glyphon::FontSystem,
    ) -> Self {
        let viewport_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("compositor viewport"),
            size: size_of::<ViewportUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let quad_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quad.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/quad.wgsl").into()),
        });
        let quad_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quad"),
            entries: &[uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let quad_pipeline = pipeline(
            device,
            "quad",
            &quad_layout,
            &quad_shader,
            &[wgpu::VertexBufferLayout {
                array_stride: size_of::<QuadInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4],
            }],
            TARGET_FORMAT,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let quad_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("quad"),
            layout: &quad_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: viewport_buffer.as_entire_binding() }],
        });

        let image_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("image.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/image.wgsl").into()),
        });
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("image"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let image_pipeline = pipeline(
            device,
            "image",
            &image_layout,
            &image_shader,
            &[],
            TARGET_FORMAT,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let blit_pipeline = pipeline(device, "blit", &image_layout, &image_shader, &[], output_format, None);
        let blit_premultiplied_pipeline = pipeline(
            device,
            "blit (pre-multiplied)",
            &image_layout,
            &image_shader,
            &[],
            output_format,
            Some(premultiplying_blend()),
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("compositor"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let cache = Cache::new(device);
        let mut text_atlas = TextAtlas::with_color_mode(device, queue, &cache, TARGET_FORMAT, ColorMode::Web);
        let text_viewport = Viewport::new(device, &cache);
        let first = TextRenderer::new(&mut text_atlas, device, wgpu::MultisampleState::default(), None);
        let empty_text = glyphon::Buffer::new(fonts, glyphon::Metrics::new(1.0, 1.0));

        Self {
            device: device.clone(),
            queue: queue.clone(),
            quad_pipeline,
            quad_bind_group,
            viewport_buffer,
            image_layout,
            image_pipeline,
            blit_pipeline,
            blit_premultiplied_pipeline,
            window_radius: 0.0,
            window_alpha: SurfaceAlpha::Opaque,
            sampler,
            text_atlas,
            text_viewport,
            text_batches: vec![first],
            swash: SwashCache::new(),
            empty_text,
            band_probe: None,
            band: None,
            palette: probe::LuminanceProbe::new(device, PALETTE_CELLS, PALETTE_CELLS),
            targets: None,
            overlay: None,
            presented: None,
            next_text_batch: 0,
        }
    }

    fn make_target(&self, size: (u32, u32), label: &str) -> Targets {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // The kit's frame format, so the kit compositor can draw onto the target
            // (`kit::KitCompositor::render_onto`, its glass through the sRGB view); everything
            // here draws through the linear view, blending the sRGB-encoded values as before.
            format: kit::FRAME_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[TARGET_FORMAT],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some(label),
            format: Some(TARGET_FORMAT),
            ..Default::default()
        });
        Targets { size, texture, view }
    }

    fn ensure_targets(&mut self, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        self.targets = Some(self.make_target(size, "compositor target"));
    }

    /// Rounds the window's corners: `radius` physical px, on a surface whose alpha mode is
    /// `alpha`. The present blit then writes coverage into the surface's alpha channel, so the
    /// compositor shows the desktop behind the corners. Does nothing on an opaque surface.
    pub fn set_window_shape(&mut self, radius: f32, alpha: SurfaceAlpha) {
        self.window_radius = radius.max(0.0);
        self.window_alpha = alpha;
    }

    /// Whether the present blit cuts the window's corners.
    pub fn rounds_window(&self) -> bool {
        self.window_radius > 0.0 && self.window_alpha != SurfaceAlpha::Opaque
    }

    /// Composites `scene` and writes it to `output` (the window's surface view), which must be
    /// `size` and of the format given to [`Compositor::new`].
    pub fn render(
        &mut self,
        scene: &Scene<'_>,
        fonts: &mut glyphon::FontSystem,
        output: &wgpu::TextureView,
        size: (u32, u32),
    ) {
        self.render_offscreen(scene, fonts, size);
        if let Some(targets) = &self.targets {
            let (texture, view) = (targets.texture.clone(), targets.view.clone());
            self.present(&texture, &view, output);
        }
    }

    /// Composites `scene` into the compositor's own target ([`Compositor::target`]) without
    /// presenting it: the window's kit compositor draws its layers over it, then
    /// [`Compositor::draw_over`] and [`Compositor::present`] finish the frame.
    pub fn render_offscreen(&mut self, scene: &Scene<'_>, fonts: &mut glyphon::FontSystem, size: (u32, u32)) {
        let size = (size.0.max(1), size.1.max(1));
        self.ensure_targets(size);
        let Some(targets) = self.targets.take() else { return };
        let viewport = self.begin_frame(size);
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("compositor") });
        clear(&mut encoder, &targets.view, scene.clear);
        self.draw_layers(&mut encoder, &targets.view, &scene.layers, fonts, viewport);
        self.queue.submit([encoder.finish()]);
        self.targets = Some(targets);
    }

    /// The target [`Compositor::render_offscreen`] drew into (`Rgba8Unorm`, sRGB-encoded
    /// values), with its view.
    pub fn target(&self) -> Option<(&wgpu::Texture, &wgpu::TextureView)> {
        self.targets.as_ref().map(|t| (&t.texture, &t.view))
    }

    /// Copies `base` (a frame of the same size whose bytes are sRGB-encoded RGBA8, e.g. the kit
    /// compositor's) into a second target and draws `layers` over it. Returns that target, for
    /// [`Compositor::present`].
    pub fn draw_over(
        &mut self,
        base: &wgpu::Texture,
        layers: &[Layer<'_>],
        fonts: &mut glyphon::FontSystem,
    ) -> Option<(wgpu::Texture, wgpu::TextureView)> {
        let size = (base.width(), base.height());
        if self.overlay.as_ref().is_none_or(|t| t.size != size) {
            self.overlay = Some(self.make_target(size, "compositor overlay target"));
        }
        let overlay = self.overlay.take()?;
        let viewport = Vec2::new(size.0 as f32, size.1 as f32);
        self.queue.write_buffer(
            &self.viewport_buffer,
            0,
            bytemuck::bytes_of(&ViewportUniform { size: viewport.to_array(), _pad: [0.0; 2] }),
        );
        self.text_viewport.update(&self.queue, Resolution { width: size.0, height: size.1 });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("compositor (over)") });
        encoder.copy_texture_to_texture(
            base.as_image_copy(),
            overlay.texture.as_image_copy(),
            wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        );
        self.draw_layers(&mut encoder, &overlay.view, layers, fonts, viewport);
        self.queue.submit([encoder.finish()]);
        let out = (overlay.texture.clone(), overlay.view.clone());
        self.overlay = Some(overlay);
        Some(out)
    }

    /// Writes `source` (a frame of sRGB-encoded values, read through a linear view) to `output`
    /// (the window's surface view, of the format given to [`Compositor::new`]), cutting the
    /// window's corners ([`Compositor::set_window_shape`]). [`Compositor::read_back`] reads
    /// `texture`, the texture behind `source`, from then on.
    pub fn present(
        &mut self,
        texture: &wgpu::Texture,
        source: &wgpu::TextureView,
        output: &wgpu::TextureView,
    ) {
        let viewport = Vec2::new(texture.width() as f32, texture.height() as f32);
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("present") });
        let mut full = ImageDraw::new(source, Rect::new(0.0, 0.0, viewport.x, viewport.y));
        if self.rounds_window() {
            full.radius = self.window_radius;
        }
        let bind_group = self.image_bind_group(&full, viewport);
        {
            let mut pass = begin_pass(&mut encoder, "present blit", output);
            pass.set_pipeline(if self.rounds_window() {
                match self.window_alpha {
                    SurfaceAlpha::PreMultiplied => &self.blit_premultiplied_pipeline,
                    _ => &self.blit_pipeline,
                }
            } else {
                &self.blit_pipeline
            });
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..4, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.text_atlas.trim();
        self.presented = Some(texture.clone());
    }

    /// Sets the frame's size for the shaders and text; starts the text batches over.
    fn begin_frame(&mut self, size: (u32, u32)) -> Vec2 {
        let viewport = Vec2::new(size.0 as f32, size.1 as f32);
        self.queue.write_buffer(
            &self.viewport_buffer,
            0,
            bytemuck::bytes_of(&ViewportUniform { size: viewport.to_array(), _pad: [0.0; 2] }),
        );
        self.text_viewport.update(&self.queue, Resolution { width: size.0, height: size.1 });
        self.next_text_batch = 0;
        viewport
    }

    fn draw_layers(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        layers: &[Layer<'_>],
        fonts: &mut glyphon::FontSystem,
        viewport: Vec2,
    ) {
        for layer in layers {
            match layer {
                Layer::Image(image) => {
                    let bind_group = self.image_bind_group(image, viewport);
                    let mut pass = begin_pass(encoder, "image", target);
                    pass.set_pipeline(&self.image_pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..4, 0..1);
                }
                Layer::Content(content) => {
                    let batch = self.next_text_batch;
                    self.draw_content(encoder, target, content, fonts, batch, viewport);
                    self.next_text_batch += 1;
                }
            }
        }
    }

    fn draw_content(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        content: &Content<'_>,
        fonts: &mut glyphon::FontSystem,
        batch: usize,
        viewport: Vec2,
    ) {
        let image_groups: Vec<wgpu::BindGroup> =
            content.images.iter().map(|image| self.image_bind_group(image, viewport)).collect();
        let instances: Vec<QuadInstance> = content
            .quads
            .iter()
            .map(|q| QuadInstance {
                rect: [q.rect.origin.x, q.rect.origin.y, q.rect.size.x, q.rect.size.y],
                color: q.color,
                params: [q.radius, q.softness, q.ring, if q.knockout { 1.0 } else { 0.0 }],
            })
            .collect();
        let quad_buffer = (!instances.is_empty()).then(|| {
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("quads"),
                size: (instances.len() * size_of::<QuadInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&instances));
            buffer
        });

        // Icons ride along as glyphon custom glyphs in one extra text area.
        let glyphs: Vec<CustomGlyph> = content
            .icons
            .iter()
            .map(|i| CustomGlyph {
                id: icons::glyph_id(i.icon, i.weight, i.rotation),
                left: i.rect.origin.x,
                top: i.rect.origin.y,
                width: i.rect.size.x,
                height: i.rect.size.y,
                color: Some(to_glyphon(i.color)),
                snap_to_physical_pixel: true,
                metadata: 0,
            })
            .collect();
        let mut areas = content.text.clone();
        if !glyphs.is_empty() {
            areas.push(glyphon::TextArea {
                buffer: &self.empty_text,
                left: 0.0,
                top: 0.0,
                scale: 1.0,
                bounds: glyphon::TextBounds::default(),
                default_color: glyphon::Color::rgb(255, 255, 255),
                custom_glyphs: &glyphs,
            });
        }
        while self.text_batches.len() <= batch {
            let renderer = TextRenderer::new(
                &mut self.text_atlas,
                &self.device,
                wgpu::MultisampleState::default(),
                None,
            );
            self.text_batches.push(renderer);
        }
        let renderer = &mut self.text_batches[batch];
        if let Err(error) = renderer.prepare_with_custom(
            &self.device,
            &self.queue,
            fonts,
            &mut self.text_atlas,
            &self.text_viewport,
            areas,
            &mut self.swash,
            icons::rasterize,
        ) {
            tracing::warn!(%error, "preparing text failed");
        }

        let mut pass = begin_pass(encoder, "content", target);
        if let Some(clip) = content.clip {
            let x = clip.origin.x.max(0.0).floor();
            let y = clip.origin.y.max(0.0).floor();
            let right = (clip.origin.x + clip.size.x).min(viewport.x).ceil();
            let bottom = (clip.origin.y + clip.size.y).min(viewport.y).ceil();
            if right <= x || bottom <= y {
                return;
            }
            pass.set_scissor_rect(x as u32, y as u32, (right - x) as u32, (bottom - y) as u32);
        }
        if let Some(buffer) = &quad_buffer {
            pass.set_pipeline(&self.quad_pipeline);
            pass.set_bind_group(0, &self.quad_bind_group, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..4, 0..instances.len() as u32);
        }
        if !image_groups.is_empty() {
            pass.set_pipeline(&self.image_pipeline);
            for group in &image_groups {
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..4, 0..1);
            }
        }
        if let Err(error) = self.text_batches[batch].render(&self.text_atlas, &self.text_viewport, &mut pass)
        {
            tracing::warn!(%error, "drawing text failed");
        }
    }

    fn image_bind_group(&self, image: &ImageDraw<'_>, viewport: Vec2) -> wgpu::BindGroup {
        let (rect, uv) = (image.rect, image.uv);
        let uniform = ImageUniform {
            rect: [rect.origin.x, rect.origin.y, rect.size.x, rect.size.y],
            uv: [uv.origin.x, uv.origin.y, uv.size.x, uv.size.y],
            viewport: viewport.to_array(),
            radius: image.radius,
            opacity: image.opacity,
        };
        let texture = image.texture;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("image draw"),
            size: size_of::<ImageUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, bytemuck::bytes_of(&uniform));
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("image draw"),
            layout: &self.image_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(texture) },
            ],
        })
    }

    /// Starts averaging `region` (0-1 texture coordinates) of `texture` into a grid of `cols` ×
    /// `rows` colours (the page's top band, for the bars' tint), unless a measurement is in
    /// flight; returns whether it started. Non-blocking: the result comes from
    /// [`Compositor::take_band`] a frame or two later.
    pub fn probe_band(&mut self, texture: &wgpu::TextureView, region: Rect, cols: u32, rows: u32) -> bool {
        let (cols, rows) = (cols.max(1), rows.max(1));
        if let Some(probe) = &self.band_probe
            && probe.size() != (cols, rows)
            && !probe.busy()
        {
            self.band_probe = None;
        }
        let probe =
            self.band_probe.get_or_insert_with(|| probe::LuminanceProbe::new(&self.device, cols, rows));
        probe.size() == (cols, rows) && probe.start(&self.device, &self.queue, texture, region)
    }

    /// The finished band measurement (sRGB colours row by row, top first, with its columns),
    /// once.
    pub fn take_band(&mut self) -> Option<(u32, Vec<[u8; 3]>)> {
        let probe = self.band_probe.as_mut()?;
        let cols = probe.size().0;
        probe.poll(&self.device).map(|cells| (cols, cells))
    }

    /// A band measurement is in flight.
    pub fn band_pending(&self) -> bool {
        self.band_probe.as_ref().is_some_and(probe::LuminanceProbe::busy)
    }

    /// A `width` x (`colors.len() / width`) texture of `colors` (sRGB, row by row), for drawing
    /// the bars' blurred band with [`ImageDraw`] (linear filtering between the texels smooths
    /// it further). The same texture is reused while the size stays, so its view keeps its
    /// identity: a caller that changes the colours must account for that itself (the scene's
    /// fingerprint does not see texture contents).
    pub fn band_texture(&mut self, colors: &[[u8; 3]], width: u32) -> Option<wgpu::TextureView> {
        let len = u32::try_from(colors.len()).ok()?;
        if width == 0 || len == 0 || !len.is_multiple_of(width) {
            return None;
        }
        let height = len / width;
        if self.band.as_ref().is_none_or(|(t, _)| t.width() != width || t.height() != height) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("bar tint band"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            self.band = Some((texture, view));
        }
        let (texture, view) = self.band.as_ref()?;
        let data: Vec<u8> = colors.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect();
        self.queue.write_texture(
            texture.as_image_copy(),
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        Some(view.clone())
    }

    /// Starts measuring the colours of `texture` (a page frame) as a grid of
    /// [`PALETTE_CELLS`]² averages, unless a measurement is in flight; returns whether it started.
    /// The result comes from [`Compositor::take_palette`] a frame or two later.
    pub fn sample_palette(&mut self, texture: &wgpu::TextureView) -> bool {
        self.palette.start(&self.device, &self.queue, texture, Rect::new(0.0, 0.0, 1.0, 1.0))
    }

    /// The finished palette measurement (sRGB colours row by row, top first), once.
    pub fn take_palette(&mut self) -> Option<Vec<[u8; 3]>> {
        self.palette.poll(&self.device)
    }

    /// Copies `region` (physical px) of the last presented frame into a texture of its own (same
    /// format): a still picture of what was on screen, e.g. the tab overview's card of a native
    /// page. `None` before the first frame or for an empty region.
    pub fn copy_region(&self, region: Rect) -> Option<(wgpu::Texture, (u32, u32))> {
        let source = self.presented.as_ref().or(self.targets.as_ref().map(|t| &t.texture))?;
        let (x, y, w, h) = clamp_region(region, (source.width(), source.height()))?;
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("region copy"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: source.format(),
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: source,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            texture.as_image_copy(),
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        Some((texture, (w, h)))
    }

    /// Reads back the last rendered frame as tightly packed RGBA8 (for screenshots and tests).
    pub fn read_back(&self) -> Option<(u32, u32, Vec<u8>)> {
        let texture = self.presented.as_ref().or(self.targets.as_ref().map(|t| &t.texture))?;
        let (width, height) = (texture.width(), texture.height());
        let row = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read back"),
            size: (row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = buffer.slice(..).get_mapped_range().ok()?;
        let mut pixels = Vec::with_capacity((4 * width * height) as usize);
        for y in 0..height as usize {
            let start = y * row as usize;
            pixels.extend_from_slice(&data[start..start + 4 * width as usize]);
        }
        Some((width, height, pixels))
    }
}

/// `region` (physical px) cut to a target of `size`: x, y, width, height; `None` when nothing is left.
fn clamp_region(region: Rect, size: (u32, u32)) -> Option<(u32, u32, u32, u32)> {
    let x0 = region.origin.x.round().clamp(0.0, size.0 as f32);
    let y0 = region.origin.y.round().clamp(0.0, size.1 as f32);
    let x1 = (region.origin.x + region.size.x).round().clamp(0.0, size.0 as f32);
    let y1 = (region.origin.y + region.size.y).round().clamp(0.0, size.1 as f32);
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    (w > 0 && h > 0).then_some((x0 as u32, y0 as u32, w, h))
}

fn to_glyphon(c: [f32; 4]) -> glyphon::Color {
    let [r, g, b, a] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    glyphon::Color::rgba(r, g, b, a)
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::BindGroupLayout,
    shader: &wgpu::ShaderModule,
    buffers: &[wgpu::VertexBufferLayout<'_>],
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &buffers.iter().cloned().map(Some).collect::<Vec<_>>(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Blending that turns the straight colour of the image shader into pre-multiplied colour
/// (`rgb * a`), and writes `a` itself into the alpha channel; replaces what is there.
fn premultiplying_blend() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::Zero,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::Zero,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn clear(encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, color: [f32; 4]) {
    let [r, g, b, a] = color.map(f64::from);
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
}

fn begin_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

#[cfg(test)]
mod tests {
    use wgpu::naga;

    use super::*;

    #[test]
    fn region_is_cut_to_the_target() {
        let size = (100, 80);
        assert_eq!(clamp_region(Rect::new(10.0, 20.0, 30.0, 40.0), size), Some((10, 20, 30, 40)));
        assert_eq!(clamp_region(Rect::new(-5.0, 70.0, 20.0, 40.0), size), Some((0, 70, 15, 10)));
        assert_eq!(clamp_region(Rect::new(200.0, 0.0, 10.0, 10.0), size), None);
    }

    fn scene(quad_x: f32, second_x: f32) -> Scene<'static> {
        let content = Content {
            quads: vec![Quad::fill(Rect::new(quad_x, 0.0, 10.0, 10.0), 2.0, [1.0, 0.0, 0.0, 1.0])],
            ..Default::default()
        };
        let second = Content {
            quads: vec![Quad::fill(Rect::new(second_x, 0.0, 10.0, 10.0), 2.0, [0.0, 1.0, 0.0, 1.0])],
            ..Default::default()
        };
        Scene { clear: [0.0, 0.0, 0.0, 1.0], layers: vec![Layer::Content(second), Layer::Content(content)] }
    }

    #[test]
    fn fingerprint_follows_what_is_drawn() {
        assert_eq!(scene(1.0, 2.0).fingerprint(), scene(1.0, 2.0).fingerprint());
        assert_ne!(scene(1.0, 2.0).fingerprint(), scene(1.5, 2.0).fingerprint());
        assert_ne!(scene(1.0, 2.0).fingerprint(), scene(1.0, 2.5).fingerprint());
        let layers = |s: &Scene<'_>| s.layer_fingerprints();
        let (a, b) = (layers(&scene(1.0, 2.0)), layers(&scene(1.0, 2.5)));
        assert_eq!((a[0], a[2]), (b[0], b[2]));
        assert_ne!(a[1], b[1]);
        let mut dark = scene(1.0, 2.0);
        dark.clear = [0.1, 0.0, 0.0, 1.0];
        assert_ne!(dark.fingerprint(), scene(1.0, 2.0).fingerprint());
    }

    #[test]
    fn shaders_are_valid() {
        for (name, source) in [
            ("quad.wgsl", include_str!("../shaders/quad.wgsl")),
            ("image.wgsl", include_str!("../shaders/image.wgsl")),
            ("probe.wgsl", include_str!("../shaders/probe.wgsl")),
            ("kit_prims.wgsl", include_str!("../shaders/kit_prims.wgsl")),
            ("kit_image.wgsl", include_str!("../shaders/kit_image.wgsl")),
        ] {
            let module = naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    }
}
