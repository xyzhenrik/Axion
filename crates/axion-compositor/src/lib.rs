//! Builds each window frame from a [`Scene`]: an ordered list of layers.
//!
//! - [`Layer::Image`]: a texture (a page frame, a thumbnail).
//! - [`Layer::Glass`]: Liquid Glass shapes that refract **everything drawn so far**.
//! - [`Layer::Content`]: rounded rectangles, text and icons on top.
//!
//! Layers render into one offscreen target; a glass layer reads it as its backdrop and draws
//! over it, inside the regions of its shapes only, so glass can sit on glass (a card inside the
//! sidebar). The target is blitted to the window. All coordinates are physical pixels with the
//! origin top-left, and colours are sRGB-encoded (CEF frames are too), blended as on the web.

mod glass;
mod icons;
mod probe;

/// Cells per side of a page palette measurement ([`Compositor::sample_palette`]).
pub const PALETTE_CELLS: u32 = 32;

/// Cells per side of the backdrop measurement ([`Compositor::backdrop`]).
pub const BACKDROP_CELLS: u32 = 32;

pub use axion_liquid;
use bytemuck::{Pod, Zeroable};
use glam::Vec2;
use glass::GlassPass;
pub use glass::{GlassParams, GlassRole, GlassShape, MergeGroup};
pub use glyphon;
use glyphon::{Cache, ColorMode, CustomGlyph, Resolution, SwashCache, TextAtlas, TextRenderer, Viewport};
pub use icons::{Icon, IconWeight};

const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The sRGB view of the target the glass pass reads and writes: it hands the liquid linear
/// light to refract and blend in, while the bytes stay the sRGB-encoded ones everything else
/// draws.
const GLASS_VIEW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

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
    /// A plate that backs a glass shape (a menu's soft plate, a card under glass): it must stay
    /// glued to its glass, see `axion_ui::backing_violations`.
    pub backing: bool,
}

impl Quad {
    pub fn fill(rect: Rect, radius: f32, color: [f32; 4]) -> Self {
        Self { rect, radius, color, softness: 0.0, ring: 0.0, knockout: false, backing: false }
    }

    /// CSS-like `box-shadow: 0 offset_y blur color`.
    pub fn shadow(rect: Rect, radius: f32, offset_y: f32, blur: f32, color: [f32; 4]) -> Self {
        let rect = Rect { origin: rect.origin + Vec2::new(0.0, offset_y), size: rect.size };
        Self { rect, radius, color, softness: blur, ring: 0.0, knockout: false, backing: false }
    }

    /// A shadow for a card that is not drawn under the card's own shape.
    pub fn card_shadow(rect: Rect, radius: f32, offset_y: f32, blur: f32, color: [f32; 4]) -> Self {
        Self { knockout: true, ..Self::shadow(rect, radius, offset_y, blur, color) }
    }

    /// The quad is a backing plate of a glass shape (see [`Quad::backing`]).
    pub fn as_backing(mut self) -> Self {
        self.backing = true;
        self
    }

    /// An outline `width` px wide, drawn inside the edge of `rect`.
    pub fn ring(rect: Rect, radius: f32, width: f32, color: [f32; 4]) -> Self {
        Self { rect, radius, color, softness: 0.0, ring: width.max(0.0), knockout: false, backing: false }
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

/// How labels and icons blend into the glass below them: the kit's vibrancy contract. Light ink
/// on dark glass adds to it (plus-lighter), dark ink on light glass multiplies it (plus-darker),
/// so text keeps the colour and lightness of what is behind it instead of covering it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Blend {
    /// Ordinary alpha blending.
    #[default]
    Normal,
    /// `dst + src · alpha` (the glyph shader premultiplies): for light labels on a dark face.
    PlusLighter,
    /// `dst · (1 - alpha + src · alpha)`: for dark labels on a light face.
    PlusDarker,
}

impl Blend {
    fn state(self) -> wgpu::BlendState {
        let keep_alpha = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let color = |src_factor, dst_factor| wgpu::BlendComponent {
            src_factor,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        };
        match self {
            Blend::Normal => wgpu::BlendState::ALPHA_BLENDING,
            Blend::PlusLighter => wgpu::BlendState {
                color: color(wgpu::BlendFactor::One, wgpu::BlendFactor::One),
                alpha: keep_alpha,
            },
            Blend::PlusDarker => wgpu::BlendState {
                color: color(wgpu::BlendFactor::Dst, wgpu::BlendFactor::OneMinusSrcAlpha),
                alpha: keep_alpha,
            },
        }
    }
}

/// Solid shapes, then images, then icons and text — all above what was drawn before.
#[derive(Default)]
pub struct Content<'a> {
    /// How the text and icons of this content blend into what is below (quads and images always
    /// blend normally). See [`Blend`].
    pub blend: Blend,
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
    Glass { shapes: Vec<GlassShape>, params: GlassParams },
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
                Layer::Glass { .. } => {}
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
                Layer::Glass { shapes, params } => {
                    1u8.hash(&mut h);
                    shapes.len().hash(&mut h);
                    for s in shapes {
                        v2(&mut h, s.center);
                        v2(&mut h, s.half_size);
                        f(&mut h, s.corner_radius);
                        v2(&mut h, s.stretch);
                        f(&mut h, s.stretch_angle);
                        s.group.map(|g| (g.id, g.fillet.to_bits())).hash(&mut h);
                        f(&mut h, s.glow);
                        (s.role == GlassRole::Bridge).hash(&mut h);
                        f(&mut h, s.shadow);
                    }
                    params.feed(&mut |v| f(&mut h, v));
                }
                Layer::Content(c) => {
                    2u8.hash(&mut h);
                    c.blend.hash(&mut h);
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
    /// Corner smoothing of every rounded rectangle.
    smoothing: f32,
    _pad: f32,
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
    smoothing: f32,
    _pad: [f32; 3],
}

struct Targets {
    size: (u32, u32),
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// The sRGB view of `texture` the glass pass works through.
    glass_view: wgpu::TextureView,
}

/// Per-content-layer text state (glyphon prepares one renderer per draw batch).
struct TextBatch {
    renderer: TextRenderer,
    blend: Blend,
}

pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    glass: GlassPass,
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
    corner_smoothing: f32,
    window_alpha: SurfaceAlpha,
    sampler: wgpu::Sampler,
    text_atlas: TextAtlas,
    text_viewport: Viewport,
    text_batches: Vec<TextBatch>,
    swash: SwashCache,
    empty_text: glyphon::Buffer,
    probe: probe::LuminanceProbe,
    /// The page palette (see [`Compositor::sample_palette`]).
    palette: probe::LuminanceProbe,
    /// The window as it looks just before the first glass layer, averaged into a grid: what
    /// small glass sees behind it, for labels to follow the glass face.
    backdrop_probe: probe::LuminanceProbe,
    backdrop_wanted: bool,
    backdrop_grid: Option<Vec<f32>>,
    targets: Option<Targets>,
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
        let first = TextBatch {
            renderer: TextRenderer::new(&mut text_atlas, device, wgpu::MultisampleState::default(), None),
            blend: Blend::Normal,
        };
        let empty_text = glyphon::Buffer::new(fonts, glyphon::Metrics::new(1.0, 1.0));

        Self {
            device: device.clone(),
            queue: queue.clone(),
            glass: GlassPass::new(device, GLASS_VIEW_FORMAT),
            quad_pipeline,
            quad_bind_group,
            viewport_buffer,
            image_layout,
            image_pipeline,
            blit_pipeline,
            blit_premultiplied_pipeline,
            window_radius: 0.0,
            corner_smoothing: 0.0,
            window_alpha: SurfaceAlpha::Opaque,
            sampler,
            text_atlas,
            text_viewport,
            text_batches: vec![first],
            swash: SwashCache::new(),
            empty_text,
            probe: probe::LuminanceProbe::new(device, 1),
            palette: probe::LuminanceProbe::new(device, PALETTE_CELLS),
            backdrop_probe: probe::LuminanceProbe::new(device, BACKDROP_CELLS),
            backdrop_wanted: false,
            backdrop_grid: None,
            targets: None,
        }
    }

    fn ensure_targets(&mut self, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let make = |label| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: TARGET_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[GLASS_VIEW_FORMAT],
            })
        };
        let texture = make("compositor target");
        let view = texture.create_view(&Default::default());
        let glass_view = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(GLASS_VIEW_FORMAT),
            ..Default::default()
        });
        self.targets = Some(Targets { size, texture, view, glass_view });
    }

    /// Rounds the window's corners: `radius` physical px, on a surface whose alpha mode is
    /// `alpha`. The present blit then writes coverage into the surface's alpha channel, so the
    /// compositor shows the desktop behind the corners. Does nothing on an opaque surface.
    pub fn set_window_shape(&mut self, radius: f32, alpha: SurfaceAlpha) {
        self.window_radius = radius.max(0.0);
        self.window_alpha = alpha;
    }

    /// Draws every rounded rectangle (plates, cards, shadows, page and picture clips, the window's
    /// corners) with Figma corner smoothing `smoothing` (0 circular arcs, 0.6 Apple's continuous
    /// corners): the outline `axion-liquid` gives glass, so what backs glass lies on it exactly.
    pub fn set_corner_smoothing(&mut self, smoothing: f32) {
        self.corner_smoothing = smoothing.clamp(0.0, 1.0);
    }

    /// Measures what lies behind the glass (just before the first glass layer of a frame) into a
    /// grid of [`BACKDROP_CELLS`]² luminances, collected a frame or two later: a host that
    /// colours labels to follow the face of adaptive glass needs it. Off: no probe, no extra
    /// submission.
    pub fn set_backdrop_probe(&mut self, on: bool) {
        self.backdrop_wanted = on;
        if !on {
            self.backdrop_grid = None;
        }
    }

    /// The last backdrop measurement: sRGB-encoded luminance per cell, row by row, top first.
    pub fn backdrop(&self) -> Option<&[f32]> {
        self.backdrop_grid.as_deref()
    }

    /// Whether a backdrop measurement is on its way (the host should look again soon).
    pub fn backdrop_pending(&self) -> bool {
        self.backdrop_probe.pending()
    }

    /// Collects a finished backdrop measurement. Returns whether the grid changed.
    pub fn collect_backdrop(&mut self) -> bool {
        let Some(cells) = self.backdrop_probe.poll(&self.device) else { return false };
        let grid: Vec<f32> = cells
            .iter()
            .map(|c| (0.2126 * f32::from(c[0]) + 0.7152 * f32::from(c[1]) + 0.0722 * f32::from(c[2])) / 255.0)
            .collect();
        let changed = self.backdrop_grid.as_deref() != Some(grid.as_slice());
        self.backdrop_grid = Some(grid);
        changed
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
        let size = (size.0.max(1), size.1.max(1));
        self.ensure_targets(size);
        let Some(targets) = self.targets.take() else { return };
        let viewport = Vec2::new(size.0 as f32, size.1 as f32);
        self.queue.write_buffer(
            &self.viewport_buffer,
            0,
            bytemuck::bytes_of(&ViewportUniform {
                size: viewport.to_array(),
                smoothing: self.corner_smoothing,
                _pad: 0.0,
            }),
        );
        self.text_viewport.update(&self.queue, Resolution { width: size.0, height: size.1 });

        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("compositor") });
        clear(&mut encoder, &targets.view, scene.clear);
        self.glass.begin_frame();

        let mut text_batch = 0;
        let mut probed = false;
        for layer in &scene.layers {
            match layer {
                Layer::Image(image) => {
                    let bind_group = self.image_bind_group(image, viewport);
                    let mut pass = begin_pass(&mut encoder, "image", &targets.view);
                    pass.set_pipeline(&self.image_pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..4, 0..1);
                }
                Layer::Glass { shapes, params } => {
                    if !probed && self.backdrop_wanted && !shapes.is_empty() {
                        // What the glass sees: everything drawn so far, measured before any glass.
                        probed = true;
                        let next = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("compositor"),
                        });
                        self.queue.submit([std::mem::replace(&mut encoder, next).finish()]);
                        self.backdrop_probe.start(
                            &self.device,
                            &self.queue,
                            &targets.view,
                            Rect::new(0.0, 0.0, 1.0, 1.0),
                        );
                    }
                    self.glass.draw(
                        &self.device,
                        &self.queue,
                        &mut encoder,
                        &targets.texture,
                        &targets.glass_view,
                        size,
                        shapes,
                        params,
                    );
                }
                Layer::Content(content) => {
                    self.draw_content(&mut encoder, &targets.view, content, fonts, text_batch, viewport);
                    text_batch += 1;
                }
            }
        }

        let mut full = ImageDraw::new(&targets.view, Rect::new(0.0, 0.0, viewport.x, viewport.y));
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
        self.targets = Some(targets);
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
        let new_renderer = |atlas: &mut TextAtlas, device: &wgpu::Device| {
            TextRenderer::with_blend(
                atlas,
                device,
                wgpu::MultisampleState::default(),
                None,
                content.blend.state(),
            )
        };
        while self.text_batches.len() <= batch {
            let renderer = new_renderer(&mut self.text_atlas, &self.device);
            self.text_batches.push(TextBatch { renderer, blend: content.blend });
        }
        if self.text_batches[batch].blend != content.blend {
            // This batch drew with another blend last frame: its pipeline is fixed.
            let renderer = new_renderer(&mut self.text_atlas, &self.device);
            self.text_batches[batch] = TextBatch { renderer, blend: content.blend };
        }
        let renderer = &mut self.text_batches[batch].renderer;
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
        if let Err(error) =
            self.text_batches[batch].renderer.render(&self.text_atlas, &self.text_viewport, &mut pass)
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
            smoothing: self.corner_smoothing,
            _pad: [0.0; 3],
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

    /// Measures the average colour (sRGB, 0–1) of `region` (0–1 texture coordinates) of
    /// `texture`. Non-blocking: returns the latest finished measurement (a frame or two old).
    pub fn probe_color(&mut self, texture: &wgpu::TextureView, region: Rect) -> Option<[f32; 3]> {
        self.probe.update(&self.device, &self.queue, texture, region);
        self.probe.latest()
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

    /// Reads back the last rendered frame as tightly packed RGBA8 (for screenshots and tests).
    pub fn read_back(&self) -> Option<(u32, u32, Vec<u8>)> {
        let targets = self.targets.as_ref()?;
        let (width, height) = targets.size;
        let row = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read back"),
            size: (row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            targets.texture.as_image_copy(),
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

    fn scene(quad_x: f32, glass_x: f32) -> Scene<'static> {
        let content = Content {
            quads: vec![Quad::fill(Rect::new(quad_x, 0.0, 10.0, 10.0), 2.0, [1.0, 0.0, 0.0, 1.0])],
            ..Default::default()
        };
        Scene {
            clear: [0.0, 0.0, 0.0, 1.0],
            layers: vec![
                Layer::Glass {
                    shapes: vec![GlassShape::circle(Vec2::new(glass_x, 5.0), 4.0)],
                    params: GlassParams::default(),
                },
                Layer::Content(content),
            ],
        }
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
