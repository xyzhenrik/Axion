//! The wgpu glass renderer (plan §4.2, §4.5).
//!
//! Per glass level, inside the union of the level's shapes plus a blur margin only:
//! 1. backdrop copy (`copy_texture_to_texture` of the frame region under the level);
//! 2. dual-Kawase blur pyramid down to 1/2^n and back up to 1/2;
//! 3. luma probe (compute) under every container;
//! 4. analytic shadows, then the glass composite (one instanced quad per container).
//!
//! Steps 1–2 are cached per level and rerun only when something under the level changed (the
//! caller's dirty rectangles), the region grew, the frame was resized or the blur changed.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::color::oklab_srgb;
use crate::flip::{FlipState, LumaStats};
use crate::params::GlassParams;
use crate::shape::{ContainerId, Face, GlassScene, GlassShape, Rect, ShapeKind, Variant, continuous_corner};
use crate::timer::GpuTimer;

/// At most this many shapes merge in one container (the shader's union loop).
pub const MAX_MEMBERS: usize = 16;
/// The strongest press glow: 1 is a hovered button's shine, above it the pulse of a held one.
const MAX_PRESS: f32 = 2.0;
/// Format of the intermediate blur levels: linear RGB at 10 bits, half the bandwidth of 16-bit
/// float (the iGPU budget is bandwidth-bound).
const PYRAMID_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgb10a2Unorm;
/// Format of the final blur, stored as OKLab (signed) so the composite converts nothing in the
/// interior.
const LAB_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Format of the precomputed half-resolution glass interior (final colour, sRGB-encoded storage).
const INTERIOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Region alignment in px: 2^(deepest pyramid level), so every level maps to whole texels.
const ALIGN: u32 = 16;
/// Must match glass.wgsl's DEEP_MARGIN: the fast interior starts this far past the edge band.
const DEEP_MARGIN: f32 = 2.0;
/// Most backdrop groups of one level (containers with different `backdrop` bounds).
const MAX_GROUPS: usize = 8;
/// Deepest pyramid level (1/16).
const MAX_LEVELS: u32 = 4;
/// Blur plans with at least this many pyramid levels store their result at 1/4 resolution.
const COARSE_FROM_LEVELS: u32 = 3;
/// Probe results older than this many frames are forgotten.
const FLIP_MEMORY_FRAMES: u64 = 600;
/// Readback buffers in flight for the luma probe.
const READBACKS: usize = 3;

static RENDERERS_BUILT: AtomicUsize = AtomicUsize::new(0);

/// How many glass renderers (pipeline sets) this process has built. Flat mode must keep this at
/// zero; a test checks it.
pub fn renderers_built() -> usize {
    RENDERERS_BUILT.load(Ordering::Relaxed)
}

/// One glass level of the compositor (plan §4.4): `LevelId(1)` toolbar glass, `LevelId(2)`
/// popovers, menus, sheets and the overlay sidebar. Each level keeps its own backdrop cache;
/// draw each level at most once per queue submission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LevelId(pub u8);

/// What changed in the frame *below* a level since that level was last drawn.
#[derive(Clone, Copy, Debug)]
pub enum Dirty<'a> {
    /// Nothing below changed: a cached backdrop may be reused.
    Nothing,
    /// These areas (px) changed.
    Rects(&'a [Rect]),
    /// Treat everything as changed.
    All,
}

/// The frame being composed. The texture needs `COPY_SRC` (backdrop capture) and
/// `RENDER_ATTACHMENT`; `view` is a view of it.
#[derive(Clone, Copy)]
pub struct Target<'a> {
    pub texture: &'a wgpu::Texture,
    pub view: &'a wgpu::TextureView,
}

/// What a level draw did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LevelReport {
    /// The backdrop was captured and blurred again (false = cache hit).
    pub recaptured: bool,
    /// The captured backdrop region (px).
    pub region: Rect,
    pub containers: usize,
    pub shapes: usize,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuGlobals {
    frame: [f32; 4],
    tex: [f32; 4],
    valid: [f32; 4],
    light_face: [f32; 4],
    dark_face: [f32; 4],
    face_misc: [f32; 4],
    edge: [f32; 4],
    optics: [f32; 4],
    optics2: [f32; 4],
    light: [f32; 4],
    shadow_s: [f32; 4],
    shadow_l: [f32; 4],
    blur: [f32; 4],
    lens: [f32; 4],
    lens2: [f32; 4],
    face_edge: [f32; 4],
    lens3: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuShape {
    center_half: [f32; 4],
    corner: [f32; 4],
    tint: [f32; 4],
    press: [f32; 4],
    misc: [f32; 4],
    arrow: [f32; 4],
    lens: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuContainer {
    quad: [f32; 4],
    shadow: [f32; 4],
    probe: [f32; 4],
    info: [u32; 4],
    geo: [f32; 4],
    clip: [f32; 4],
    clip_info: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuPass {
    src_origin: [f32; 2],
    src_valid: [f32; 2],
    offset: f32,
    unused: [f32; 3],
}

/// Pixel-aligned region of the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Region {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

impl Region {
    fn rect(&self) -> Rect {
        Rect::new(self.x as f32, self.y as f32, self.w as f32, self.h as f32)
    }

    fn contains(&self, o: &Region) -> bool {
        o.x >= self.x && o.y >= self.y && o.x + o.w <= self.x + self.w && o.y + o.h <= self.y + self.h
    }

    /// Size of pyramid level `k` (1/2^k), rounded up.
    fn level(&self, k: u32) -> (u32, u32) {
        (self.w.div_ceil(1 << k).max(1), self.h.div_ceil(1 << k).max(1))
    }
}

/// How the blur σ maps onto the pyramid: `levels` down passes (1/2 … 1/2^levels), back up to 1/2,
/// with taps `offset` source texels apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlurPlan {
    pub levels: u32,
    pub offset: f32,
}

/// Measured Gaussian-equivalent σ (px at full resolution) of the chain as `a + b × offset`, per
/// number of levels (index 0 = 1 level). Calibrated with `glass-lab --calibrate` (10–90 % edge
/// spread of a step edge).
const SIGMA_FIT: [(f32, f32); MAX_LEVELS as usize] = [(0.5, 0.73), (0.5, 4.94), (0.84, 11.06), (3.0, 21.6)];
/// Tap offsets (source texels) the chain is used with; beyond the top the dual-Kawase taps start
/// to separate visibly.
const OFFSET_RANGE: (f32, f32) = (0.25, 1.7);

impl BlurPlan {
    /// The cheapest chain whose σ reaches `sigma` (px) within the offset range.
    pub fn for_sigma(sigma: f32) -> Self {
        let sigma = sigma.max(0.5);
        for (i, (a, b)) in SIGMA_FIT.iter().enumerate() {
            let offset = (sigma - a) / b;
            if offset <= OFFSET_RANGE.1 {
                return Self { levels: i as u32 + 1, offset: offset.max(OFFSET_RANGE.0) };
            }
        }
        let (a, b) = SIGMA_FIT[MAX_LEVELS as usize - 1];
        Self { levels: MAX_LEVELS, offset: ((sigma - a) / b).min(2.5) }
    }

    /// σ this plan approximately produces (px).
    pub fn sigma(&self) -> f32 {
        let (a, b) = SIGMA_FIT[(self.levels.clamp(1, MAX_LEVELS) - 1) as usize];
        a + b * self.offset
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CacheKey {
    region: Region,
    frame: (u32, u32),
    plan: BlurPlan,
    /// Pyramid level the blurred backdrop is stored at (and the interior drawn at).
    lab_level: u32,
    format: wgpu::TextureFormat,
}

struct Tex {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Tex {
    fn new(
        device: &wgpu::Device,
        label: &str,
        size: (u32, u32),
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Self { texture, view }
    }

    fn size(&self) -> (u32, u32) {
        (self.texture.width(), self.texture.height())
    }
}

/// The backdrop textures of one level: the sharp copy and the pyramid.
struct Backdrop {
    capacity: (u32, u32),
    format: wgpu::TextureFormat,
    sharp: Tex,
    /// Down levels 1/2 … 1/16 (`down[k - 1]` is 1/2^k).
    down: Vec<Tex>,
    /// Up levels 1/4 … 1/8 (`up[k - 2]` is 1/2^k).
    up: Vec<Tex>,
    /// The final blur at 1/2, in OKLab.
    lab: Tex,
    /// The flat glass interior at 1/2 (redrawn every frame from `lab`).
    interior: Tex,
}

impl Backdrop {
    fn new(device: &wgpu::Device, capacity: (u32, u32), format: wgpu::TextureFormat) -> Self {
        let level = |k: u32| (capacity.0.div_ceil(1 << k).max(1), capacity.1.div_ceil(1 << k).max(1));
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT;
        Self {
            capacity,
            format,
            sharp: Tex::new(
                device,
                "glass backdrop",
                capacity,
                format,
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            ),
            down: (1..=MAX_LEVELS)
                .map(|k| Tex::new(device, "glass blur down", level(k), PYRAMID_FORMAT, usage))
                .collect(),
            up: (2..MAX_LEVELS)
                .map(|k| Tex::new(device, "glass blur up", level(k), PYRAMID_FORMAT, usage))
                .collect(),
            lab: Tex::new(device, "glass blur lab", level(1), LAB_FORMAT, usage),
            interior: Tex::new(device, "glass interior", level(1), INTERIOR_FORMAT, usage),
        }
    }
}

/// A storage/uniform buffer that grows when needed.
struct GrowBuffer {
    buffer: wgpu::Buffer,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl GrowBuffer {
    fn new(device: &wgpu::Device, label: &'static str, size: u64, usage: wgpu::BufferUsages) -> Self {
        let usage = usage | wgpu::BufferUsages::COPY_DST;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        });
        Self { buffer, usage, label }
    }

    fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        let need = (bytes.len() as u64).max(16);
        if need > self.buffer.size() {
            self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: need.next_power_of_two(),
                usage: self.usage,
                mapped_at_creation: false,
            });
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytes);
        }
    }
}

struct Slot {
    key: Option<CacheKey>,
    /// Frame rectangles copied into the sharp texture at the last capture.
    copied: Vec<Region>,
    backdrop: Option<Backdrop>,
    globals: wgpu::Buffer,
    shapes: GrowBuffer,
    containers: GrowBuffer,
    stats: GrowBuffer,
    passes: Vec<wgpu::Buffer>,
}

impl Slot {
    fn new(device: &wgpu::Device) -> Self {
        let storage = wgpu::BufferUsages::STORAGE;
        Self {
            key: None,
            copied: Vec::new(),
            backdrop: None,
            globals: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glass globals"),
                size: std::mem::size_of::<GpuGlobals>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            shapes: GrowBuffer::new(device, "glass shapes", 1024, storage),
            containers: GrowBuffer::new(device, "glass containers", 1024, storage),
            stats: GrowBuffer::new(device, "glass luma stats", 256, storage | wgpu::BufferUsages::COPY_SRC),
            passes: (0..2 * MAX_LEVELS)
                .map(|_| {
                    device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("glass blur pass"),
                        size: std::mem::size_of::<GpuPass>() as u64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                })
                .collect(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadState {
    Free,
    Encoded,
    Mapping,
}

struct Readback {
    buffer: wgpu::Buffer,
    state: ReadState,
    ids: Vec<ContainerId>,
    done: Arc<AtomicBool>,
}

/// The glass renderer. Build it only in Liquid mode (see [`crate::Glass`], which never builds it
/// in Flat mode).
pub struct Renderer {
    format: wgpu::TextureFormat,
    sampler: wgpu::Sampler,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    down_lab: wgpu::RenderPipeline,
    up_lab: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    interior: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    luma: wgpu::ComputePipeline,
    slots: HashMap<LevelId, Slot>,
    readbacks: Vec<Readback>,
    flips: HashMap<ContainerId, (FlipState, u64)>,
    probes: HashMap<ContainerId, LumaStats>,
    frame: u64,
    /// From the last drawn params: flip thresholds and the appearance's face.
    flip_thresholds: (f32, f32),
    appearance_light: bool,
}

fn shader(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

fn render_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    vs: &str,
    fs: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    topology: wgpu::PrimitiveTopology,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: None,
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vs),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState { topology, ..Default::default() },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// WGSL sources, `common.wgsl` prepended where needed (also used by the shader tests).
pub mod sources {
    pub const BLUR: &str = include_str!("../shaders/blur.wgsl");
    pub const GLASS: &str =
        concat!(include_str!("../shaders/common.wgsl"), include_str!("../shaders/glass.wgsl"));
    pub const SHADOW: &str =
        concat!(include_str!("../shaders/common.wgsl"), include_str!("../shaders/shadow.wgsl"));
    pub const LUMA: &str =
        concat!(include_str!("../shaders/common.wgsl"), include_str!("../shaders/luma.wgsl"));
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The geometry of one level, packed for the GPU.
struct Packed {
    shapes: Vec<GpuShape>,
    containers: Vec<GpuContainer>,
    ids: Vec<ContainerId>,
    auto: bool,
    /// Union of the composite quads (px).
    glass: Rect,
    /// Union of composite and shadow quads (px).
    drawn: Rect,
    /// Where the composite samples the sharp backdrop: fading containers whole; with edge clarity
    /// the edge bands (a ring per single-member container), else nothing.
    sharp: Vec<Rect>,
    /// How far past the glass the thumb lenses sample (px; 0 without lenses).
    lens_reach: f32,
}

impl Renderer {
    /// Builds the pipelines for frames of `format`.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        RENDERERS_BUILT.fetch_add(1, Ordering::Relaxed);
        let blur = shader(device, "glass blur", sources::BLUR);
        let glass = shader(device, "glass composite", sources::GLASS);
        let shadow = shader(device, "glass shadow", sources::SHADOW);
        let luma = shader(device, "glass luma", sources::LUMA);
        let premultiplied = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let strip = wgpu::PrimitiveTopology::TriangleStrip;
        let list = wgpu::PrimitiveTopology::TriangleList;
        Self {
            format,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("glass"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            down: render_pipeline(device, &blur, "vs_full", "fs_down", PYRAMID_FORMAT, None, list),
            up: render_pipeline(device, &blur, "vs_full", "fs_up", PYRAMID_FORMAT, None, list),
            down_lab: render_pipeline(device, &blur, "vs_full", "fs_down_lab", LAB_FORMAT, None, list),
            up_lab: render_pipeline(device, &blur, "vs_full", "fs_up_lab", LAB_FORMAT, None, list),
            glass: render_pipeline(device, &glass, "vs_glass", "fs_glass", format, premultiplied, strip),
            interior: render_pipeline(
                device,
                &glass,
                "vs_interior",
                "fs_interior",
                INTERIOR_FORMAT,
                None,
                strip,
            ),
            shadow: render_pipeline(device, &shadow, "vs_shadow", "fs_shadow", format, premultiplied, list),
            luma: device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("glass luma"),
                layout: None,
                module: &luma,
                entry_point: Some("cs_luma"),
                compilation_options: Default::default(),
                cache: None,
            }),
            slots: HashMap::new(),
            readbacks: Vec::new(),
            flips: HashMap::new(),
            probes: HashMap::new(),
            frame: 0,
            flip_thresholds: (0.45, 0.6),
            appearance_light: true,
        }
    }

    /// The frame format the pipelines were built for.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// The latest luma probe result under a container (with a one- or two-frame delay).
    pub fn luma(&self, id: ContainerId) -> Option<LumaStats> {
        self.probes.get(&id).copied()
    }

    /// The light/dark decision of a [`Face::Auto`] container, once a probe result arrived.
    pub fn flip(&self, id: ContainerId) -> Option<bool> {
        self.flips.get(&id).map(|(f, _)| f.is_light())
    }

    /// Forgets every cached backdrop (e.g. after a device loss or theme change).
    pub fn invalidate(&mut self) {
        for slot in self.slots.values_mut() {
            slot.key = None;
        }
    }

    fn pack(&self, scene: &GlassScene, params: &GlassParams) -> Packed {
        let mut packed = Packed {
            shapes: Vec::new(),
            containers: Vec::new(),
            ids: Vec::new(),
            auto: false,
            glass: Rect::default(),
            drawn: Rect::default(),
            sharp: Vec::new(),
            lens_reach: 0.0,
        };
        let band_max = params.band_small.max(params.band_large);
        // How far outside its edge the composite samples (refraction reach, dispersion, filter).
        let reach = params.refraction * band_max + params.dispersion + 3.0;
        let appearance = params.appearance_face();
        let large = params.large_size.max(1.0);
        for (ci, container) in scene.containers.iter().enumerate() {
            let first = packed.shapes.len();
            let mut union = Rect::default();
            let (mut size_max, mut lensing_max) = (0.0f32, 0.0f32);
            let mut single = None;
            let mut lensing_min = 1.0f32;
            let mut lens_reach = None::<f32>;
            for shape in
                scene.shapes.iter().filter(|s| s.container == ci && s.lensing > 0.0 && !s.rect.is_empty())
            {
                if packed.shapes.len() - first >= MAX_MEMBERS {
                    tracing::warn!(
                        container = ci,
                        "glass container has more than {MAX_MEMBERS} members; extra shapes dropped"
                    );
                    break;
                }
                let outline = shape.outline();
                let half = [0.5 * outline.w, 0.5 * outline.h];
                let min_half = half[0].min(half[1]);
                let (extent, exponent) = continuous_corner(shape.radius(), params.corner_smoothing, min_half);
                let size = smoothstep(0.35 * large, large, 2.0 * min_half);
                let lensing = shape.lensing.clamp(0.0, 1.0);
                lensing_min = lensing_min.min(lensing);
                let tint = shape.tint.map_or([0.0; 4], |t| {
                    let [l, a, b] = oklab_srgb(t.color);
                    [l, a, b, t.prominence.clamp(0.0, 1.0)]
                });
                let press = shape.press.map_or([0.0; 4], |p| {
                    [p.point[0], p.point[1], p.strength.clamp(0.0, MAX_PRESS), params.press_reach * min_half]
                });
                let [cx, cy] = outline.center();
                let arrow = shape
                    .arrow
                    .filter(|a| a.is_visible() && matches!(shape.kind, ShapeKind::RoundedRect { .. }));
                let (arrow_geo, arrow_radii) = arrow.map_or(([0.0; 4], [0.0; 2]), |a| a.gpu(outline));
                packed.shapes.push(GpuShape {
                    center_half: [cx, cy, half[0], half[1]],
                    corner: [extent, exponent, size, lensing],
                    tint,
                    press,
                    misc: [
                        match shape.variant {
                            Variant::Clear => 1.0,
                            _ => 0.0,
                        },
                        min_half,
                        arrow_radii[0],
                        arrow_radii[1],
                    ],
                    arrow: arrow_geo,
                    lens: [if shape.variant == Variant::Lens { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
                });
                if shape.variant == Variant::Lens {
                    let reach = params.lens_reach(half) + 3.0;
                    lens_reach = Some(lens_reach.unwrap_or(0.0).max(reach));
                }
                let covered = arrow.map_or(outline, |a| outline.union(&a.bounds(outline)));
                union = union.union(&covered);
                // An arrow pokes out of the rectangle: no ring-shaped copy for it.
                single = if arrow.is_some() { None } else { Some((outline, extent)) };
                size_max = size_max.max(size);
                lensing_max = lensing_max.max(lensing);
            }
            let count = packed.shapes.len() - first;
            if count == 0 {
                continue;
            }
            let k = container.spacing.max(0.0);
            let quad =
                union.outset(0.25 * k + params.dark_edge_width.max(params.lens_edge_width).max(1.0) + 2.0);
            // Entirely cut off by its clip: nothing to draw, nothing to capture.
            if container.clip.is_some_and(|c| !quad.intersects(&c.rect)) {
                packed.shapes.truncate(first);
                continue;
            }
            // The sharp backdrop is read only where the glass fades (lensing < 1: mixed with the
            // untouched backdrop) and, with edge clarity on, in the edge band.
            // A thumb lens shows the sharp backdrop, minified: all of it and around it.
            if let Some(lens) = lens_reach {
                packed.lens_reach = packed.lens_reach.max(lens);
                packed.sharp.push(quad.outset(reach.max(lens)));
            }
            match single {
                _ if lens_reach.is_some() => {}
                _ if lensing_min < 1.0 => packed.sharp.push(quad.outset(reach)),
                _ if params.edge_clarity <= 0.0 => {}
                Some((r, extent)) if count == 1 => {
                    sharp_ring(&mut packed.sharp, r, reach, extent.max(band_max) + DEEP_MARGIN + 2.0);
                }
                _ => packed.sharp.push(quad.outset(reach)),
            }
            let s = &params;
            let sh_off = s.shadow_small.offset_y.abs().max(s.shadow_large.offset_y.abs());
            let sh_sigma = s.shadow_small.sigma.max(s.shadow_large.sigma);
            let shadow = union.outset(0.25 * k + sh_off + 3.0 * sh_sigma + 2.0);
            let face = match container.face {
                Face::Appearance => appearance,
                Face::Fixed(f) => f.clamp(0.0, 1.0),
                Face::Auto => {
                    packed.auto = true;
                    self.flip(container.id).map_or(appearance, |light| if light { 1.0 } else { 0.0 })
                }
            };
            let corners = |r: Rect| [r.x, r.y, r.right(), r.bottom()];
            // A clip cuts the quads too: nothing outside it is rasterised.
            let (quad, shadow, clip, clip_info) = match container.clip {
                Some(c) => (
                    quad.intersect(&c.rect),
                    shadow.intersect(&c.rect),
                    corners(c.rect),
                    [c.radius.max(0.0), 1.0, 0.0, 0.0],
                ),
                None => (quad, shadow, [0.0; 4], [0.0; 4]),
            };
            packed.containers.push(GpuContainer {
                quad: corners(quad),
                shadow: corners(shadow),
                probe: corners(union),
                info: [first as u32, count as u32, 0, 0],
                geo: [k, face, size_max, lensing_max],
                clip,
                clip_info,
            });
            packed.ids.push(container.id);
            packed.glass = packed.glass.union(&quad);
            packed.drawn = packed.drawn.union(&quad).union(&shadow);
        }
        packed
    }

    /// Draws one glass level over `target`. Records into `encoder`; nothing is submitted.
    /// `dirty` describes what changed below this level since it was last drawn (plan §4.5).
    /// Returns `None` when the level has nothing to draw.
    ///
    /// Containers with a [`GlassContainer::backdrop`] bound sample only inside it: the level is
    /// drawn in groups of containers sharing a bound, each with its own backdrop (cached apart).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_level(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: Target<'_>,
        level: LevelId,
        scene: &GlassScene,
        params: &GlassParams,
        dirty: Dirty<'_>,
        mut timer: Option<&mut GpuTimer>,
    ) -> Option<LevelReport> {
        let mut bounds: Vec<Option<Rect>> = Vec::new();
        for c in &scene.containers {
            if !bounds.contains(&c.backdrop) {
                bounds.push(c.backdrop);
            }
        }
        if bounds.len() <= 1 {
            let bound = bounds.first().copied().flatten();
            return self
                .draw_group(device, queue, encoder, target, level, scene, params, dirty, timer, bound);
        }
        let mut report: Option<LevelReport> = None;
        for (g, bound) in bounds.iter().enumerate().take(MAX_GROUPS) {
            let mut sub = GlassScene::new();
            let mut map = vec![usize::MAX; scene.containers.len()];
            for (i, c) in scene.containers.iter().enumerate().filter(|(_, c)| c.backdrop == *bound) {
                map[i] = sub.container(*c);
            }
            for shape in
                scene.shapes.iter().filter(|s| map.get(s.container).is_some_and(|&m| m != usize::MAX))
            {
                sub.add(GlassShape { container: map[shape.container], ..*shape });
            }
            // Each group keeps its own backdrop cache.
            let key = LevelId(level.0.wrapping_add((g as u8) << 4));
            let drawn = self.draw_group(
                device,
                queue,
                encoder,
                target,
                key,
                &sub,
                params,
                dirty,
                timer.as_deref_mut(),
                *bound,
            );
            if let Some(d) = drawn {
                report = Some(match report {
                    None => d,
                    Some(r) => LevelReport {
                        recaptured: r.recaptured || d.recaptured,
                        region: r.region.union(&d.region),
                        containers: r.containers + d.containers,
                        shapes: r.shapes + d.shapes,
                    },
                });
            }
        }
        report
    }

    /// [`Renderer::draw_level`] for containers sharing one backdrop `bound`, cached as `level`.
    #[allow(clippy::too_many_arguments)]
    fn draw_group(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: Target<'_>,
        level: LevelId,
        scene: &GlassScene,
        params: &GlassParams,
        dirty: Dirty<'_>,
        mut timer: Option<&mut GpuTimer>,
        bound: Option<Rect>,
    ) -> Option<LevelReport> {
        let frame_size = (target.texture.width(), target.texture.height());
        let format = target.texture.format();
        if format != self.format {
            tracing::warn!(?format, expected = ?self.format, "glass target format differs from the pipelines'; skipped");
            return None;
        }
        self.flip_thresholds = (params.flip_dark_below, params.flip_light_above);
        self.appearance_light = params.appearance_face() > 0.5;
        let packed = self.pack(scene, params);
        if packed.containers.is_empty() {
            return None;
        }
        let frame_rect = Rect::new(0.0, 0.0, frame_size.0 as f32, frame_size.1 as f32);
        let drawn = packed.drawn.intersect(&frame_rect);
        if drawn.is_empty() {
            return None;
        }

        // Thumb lenses are not blurred: a level of lenses only needs the cheapest chain (for the
        // luma probe).
        let sigma = scene.shapes.iter().fold(0.0f32, |sigma, s| match s.variant {
            Variant::Regular => sigma.max(params.blur_sigma),
            Variant::Clear => sigma.max(params.clear_blur_sigma),
            Variant::Lens => sigma,
        });
        let plan = BlurPlan::for_sigma(sigma);
        let band = params.band_small.max(params.band_large);
        // 2.5 σ: beyond it the clamped (edge-repeated) region border changes the blur by under 1 %.
        let margin =
            (2.5 * plan.sigma() + band * params.refraction + params.dispersion).max(packed.lens_reach) + 8.0;
        let region = align_region(packed.glass.outset(margin), frame_size)?;
        let region = match bound {
            Some(b) => clip_region(region, b, frame_size)?,
            None => region,
        };

        if let Some(t) = timer.as_deref_mut() {
            t.stamp(encoder, "start");
        }

        let slot = self.slots.entry(level).or_insert_with(|| Slot::new(device));
        // A wide blur is smooth: its result is stored at 1/4 (see `GlassParams::coarse_blur`).
        let lab_level = if params.coarse_blur && plan.levels >= COARSE_FROM_LEVELS { 2 } else { 1 };
        let key = CacheKey { region, frame: frame_size, plan, lab_level, format };
        // With a sampleable frame only the edge bands are copied; the blur reads the frame itself.
        let direct = target.texture.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING);
        let copies: Vec<Region> = if direct {
            packed
                .sharp
                .iter()
                .filter_map(|r| align_region(r.intersect(&region.rect()), frame_size))
                .collect()
        } else {
            vec![region]
        };
        let copied = &slot.copied;
        let reusable = slot.key.is_some_and(|old| {
            old.frame == key.frame
                && old.plan == key.plan
                && old.lab_level == key.lab_level
                && old.format == key.format
                && old.region.contains(&region)
                && copies.iter().all(|c| copied.iter().any(|o| o.contains(c)))
                && match dirty {
                    Dirty::Nothing => true,
                    Dirty::All => false,
                    Dirty::Rects(rects) => !rects.iter().any(|r| r.intersects(&old.region.rect())),
                }
        });
        let key = if reusable { slot.key.unwrap_or(key) } else { key };
        let region = key.region;

        // Backdrop textures: grow-only, rounded up so small changes don't reallocate.
        let needs_alloc = slot
            .backdrop
            .as_ref()
            .is_none_or(|b| b.format != format || b.capacity.0 < region.w || b.capacity.1 < region.h);
        if needs_alloc {
            let old = slot.backdrop.as_ref().map_or((0, 0), |b| b.capacity);
            let cap = (region.w.max(old.0).next_multiple_of(256), region.h.max(old.1).next_multiple_of(128));
            slot.backdrop = Some(Backdrop::new(device, cap, format));
        }
        let backdrop = slot.backdrop.as_ref()?;

        if !reusable || needs_alloc {
            // A recapture after reuse keeps the old region, so copies are clipped to it again.
            let copies: Vec<Region> = if direct {
                copies
                    .iter()
                    .filter_map(|c| align_region(c.rect().intersect(&region.rect()), frame_size))
                    .collect()
            } else {
                vec![region]
            };
            for c in &copies {
                capture(encoder, target.texture, backdrop, region, *c);
            }
            let source = if direct {
                BlurSource { view: target.view, origin: (region.x, region.y) }
            } else {
                BlurSource { view: &backdrop.sharp.view, origin: (0, 0) }
            };
            let pipes = [&self.down, &self.up, &self.down_lab, &self.up_lab];
            run_blur(
                device,
                queue,
                encoder,
                pipes,
                &self.sampler,
                backdrop,
                source,
                &slot.passes,
                region,
                plan,
                key.lab_level,
            );
            slot.key = Some(key);
            slot.copied = copies;
        }
        let recaptured = !reusable || needs_alloc;
        if let Some(t) = timer.as_deref_mut() {
            t.stamp(encoder, "backdrop");
        }

        // Uniforms and geometry.
        let blurred = &backdrop.lab;
        let blurred_valid = region.level(key.lab_level);
        let blur_scale = 1.0 / (1 << key.lab_level) as f32;
        let (sw, sh) = backdrop.sharp.size();
        let (bw, bh) = blurred.size();
        let lf = params.light;
        let df = params.dark;
        let globals = GpuGlobals {
            frame: [frame_size.0 as f32, frame_size.1 as f32, region.x as f32, region.y as f32],
            tex: [sw as f32, sh as f32, bw as f32, bh as f32],
            valid: [region.w as f32, region.h as f32, blurred_valid.0 as f32, blurred_valid.1 as f32],
            light_face: [lf.floor[0], lf.floor[1], lf.floor[2], lf.weight],
            dark_face: [df.floor[0], df.floor[1], df.floor[2], df.weight],
            face_misc: [lf.chroma, df.chroma, lf.rim, df.rim],
            edge: [lf.dark_edge, df.dark_edge, params.dark_edge_width, params.border],
            optics: [params.band_small, params.band_large, params.refraction, params.edge_clarity],
            optics2: [params.dispersion, params.rim_width, params.specular, params.clear_dim],
            light: [params.light_dir[0], params.light_dir[1], params.press_glow, params.large_opacity],
            shadow_s: [
                params.shadow_small.offset_y,
                params.shadow_small.sigma,
                params.shadow_small.opacity,
                params.shadow_busy_gain,
            ],
            shadow_l: [
                params.shadow_large.offset_y,
                params.shadow_large.sigma,
                params.shadow_large.opacity,
                params.dark_low_chroma,
            ],
            blur: [blur_scale, blur_scale, if params.fast_interior { 1.0 } else { 0.0 }, params.band_reveal],
            lens: [params.ior, params.profile_exponent, params.lens_minify, params.lens_rim],
            lens2: [params.lens_band, params.lens_refraction, params.lens_dispersion, params.lens_lift],
            face_edge: [
                params.band_reveal_light,
                params.specular_light,
                params.lift_light,
                params.text_contrast,
            ],
            lens3: [params.lens_shade, params.lens_edge, params.lens_edge_width, 0.0],
        };
        queue.write_buffer(&slot.globals, 0, bytemuck::bytes_of(&globals));
        slot.shapes.write(device, queue, bytemuck::cast_slice(&packed.shapes));
        slot.containers.write(device, queue, bytemuck::cast_slice(&packed.containers));
        slot.stats.write(device, queue, &vec![0u8; packed.containers.len() * 16]);

        // Luma probe.
        let luma_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass luma"),
            layout: &self.luma.get_bind_group_layout(0),
            entries: &[
                entry(0, slot.globals.as_entire_binding()),
                entry(2, slot.containers.buffer.as_entire_binding()),
                entry(3, slot.stats.buffer.as_entire_binding()),
                entry(4, wgpu::BindingResource::Sampler(&self.sampler)),
                entry(5, wgpu::BindingResource::TextureView(&backdrop.lab.view)),
            ],
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("glass luma"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.luma);
            pass.set_bind_group(0, &luma_bg, &[]);
            pass.dispatch_workgroups(packed.containers.len() as u32, 1, 1);
        }
        if let Some(t) = timer.as_deref_mut() {
            t.stamp(encoder, "luma");
        }
        if packed.auto {
            queue_readback(device, encoder, &mut self.readbacks, &slot.stats.buffer, &packed.ids);
        }

        // Shadows, then glass, in one pass over the frame.
        let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass shadow"),
            layout: &self.shadow.get_bind_group_layout(0),
            entries: &[
                entry(0, slot.globals.as_entire_binding()),
                entry(1, slot.shapes.buffer.as_entire_binding()),
                entry(2, slot.containers.buffer.as_entire_binding()),
                entry(3, slot.stats.buffer.as_entire_binding()),
            ],
        });
        let interior_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass interior"),
            layout: &self.interior.get_bind_group_layout(0),
            entries: &[
                entry(0, slot.globals.as_entire_binding()),
                entry(1, slot.shapes.buffer.as_entire_binding()),
                entry(2, slot.containers.buffer.as_entire_binding()),
                entry(4, wgpu::BindingResource::Sampler(&self.sampler)),
                entry(6, wgpu::BindingResource::TextureView(&blurred.view)),
            ],
        });
        {
            let half = region.level(key.lab_level);
            let mut pass = begin_load_pass(encoder, "glass interior", &backdrop.interior.view);
            pass.set_viewport(0.0, 0.0, half.0 as f32, half.1 as f32, 0.0, 1.0);
            pass.set_scissor_rect(0, 0, half.0, half.1);
            pass.set_pipeline(&self.interior);
            pass.set_bind_group(0, &interior_bg, &[]);
            pass.draw(0..4, 0..packed.containers.len() as u32);
        }
        if let Some(t) = timer.as_deref_mut() {
            t.stamp(encoder, "interior");
        }
        let glass_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass composite"),
            layout: &self.glass.get_bind_group_layout(0),
            entries: &[
                entry(0, slot.globals.as_entire_binding()),
                entry(1, slot.shapes.buffer.as_entire_binding()),
                entry(2, slot.containers.buffer.as_entire_binding()),
                entry(4, wgpu::BindingResource::Sampler(&self.sampler)),
                entry(5, wgpu::BindingResource::TextureView(&backdrop.sharp.view)),
                entry(6, wgpu::BindingResource::TextureView(&blurred.view)),
                entry(7, wgpu::BindingResource::TextureView(&backdrop.interior.view)),
            ],
        });
        {
            let mut pass = begin_load_pass(encoder, "glass", target.view);
            let (x, y) = (drawn.x.floor().max(0.0) as u32, drawn.y.floor().max(0.0) as u32);
            let (r, b) = (
                (drawn.right().ceil() as u32).min(frame_size.0),
                (drawn.bottom().ceil() as u32).min(frame_size.1),
            );
            pass.set_scissor_rect(x, y, r.saturating_sub(x).max(1), b.saturating_sub(y).max(1));
            let n = packed.containers.len() as u32;
            pass.set_pipeline(&self.shadow);
            pass.set_bind_group(0, &shadow_bg, &[]);
            pass.draw(0..24, 0..n);
            pass.set_pipeline(&self.glass);
            pass.set_bind_group(0, &glass_bg, &[]);
            pass.draw(0..4, 0..n);
        }
        if let Some(t) = timer {
            t.stamp(encoder, "composite");
        }

        Some(LevelReport {
            recaptured,
            region: region.rect(),
            containers: packed.containers.len(),
            shapes: packed.shapes.len(),
        })
    }

    /// Call after the queue submission that carried this frame's levels: starts reading the luma
    /// probes back and applies finished ones to the flip decisions. Never blocks.
    pub fn after_submit(&mut self, device: &wgpu::Device) {
        self.frame += 1;
        for rb in &mut self.readbacks {
            if rb.state == ReadState::Encoded {
                let done = rb.done.clone();
                done.store(false, Ordering::Release);
                rb.buffer.map_async(wgpu::MapMode::Read, .., move |_| done.store(true, Ordering::Release));
                rb.state = ReadState::Mapping;
            }
        }
        let _ = device.poll(wgpu::PollType::Poll);
        let (dark_below, light_above) = (self.flip_thresholds.0, self.flip_thresholds.1);
        for rb in &mut self.readbacks {
            if rb.state != ReadState::Mapping || !rb.done.load(Ordering::Acquire) {
                continue;
            }
            let bytes = rb.ids.len() as u64 * 16;
            if let Ok(view) = rb.buffer.get_mapped_range(0..bytes.max(16)) {
                let stats: Vec<[f32; 4]> = bytemuck::pod_collect_to_vec(&view);
                for (id, s) in rb.ids.iter().zip(stats) {
                    let luma = LumaStats { mean: s[0], variance: s[1] };
                    self.probes.insert(*id, luma);
                    let appearance_light = self.appearance_light;
                    let entry = self.flips.entry(*id).or_insert((FlipState::new(appearance_light), 0));
                    entry.0.update(luma.mean, dark_below, light_above);
                    entry.1 = self.frame;
                }
            }
            rb.buffer.unmap();
            rb.state = ReadState::Free;
        }
        let now = self.frame;
        self.flips.retain(|_, (_, seen)| now.saturating_sub(*seen) < FLIP_MEMORY_FRAMES);
    }
}

fn entry(binding: u32, resource: wgpu::BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource }
}

/// The frame region `r` covers, aligned outward to [`ALIGN`] px and clipped to the frame.
fn align_region(r: Rect, frame: (u32, u32)) -> Option<Region> {
    let x0 = (r.x.floor().max(0.0) as u32) / ALIGN * ALIGN;
    let y0 = (r.y.floor().max(0.0) as u32) / ALIGN * ALIGN;
    let x1 = (r.right().ceil().max(0.0) as u32).next_multiple_of(ALIGN).min(frame.0);
    let y1 = (r.bottom().ceil().max(0.0) as u32).next_multiple_of(ALIGN).min(frame.1);
    (x1 > x0 && y1 > y0).then_some(Region { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

/// `region` cut to the bound `b` (px), aligned inward so nothing outside `b` is sampled (an
/// edge at the frame's border stays where it is).
fn clip_region(region: Region, b: Rect, frame: (u32, u32)) -> Option<Region> {
    let x0 = ((b.x.ceil().max(0.0) as u32).next_multiple_of(ALIGN)).max(region.x);
    let y0 = ((b.y.ceil().max(0.0) as u32).next_multiple_of(ALIGN)).max(region.y);
    let inward = |end: f32, size: u32| {
        let end = end.floor().max(0.0) as u32;
        if end >= size { size } else { end / ALIGN * ALIGN }
    };
    let x1 = inward(b.right(), frame.0).min(region.x + region.w);
    let y1 = inward(b.bottom(), frame.1).min(region.y + region.h);
    (x1 > x0 && y1 > y0).then(|| Region { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

/// Copies the frame rectangle `part` into the sharp texture (which maps `region`).
fn capture(
    encoder: &mut wgpu::CommandEncoder,
    frame: &wgpu::Texture,
    backdrop: &Backdrop,
    region: Region,
    part: Region,
) {
    encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
            texture: frame,
            mip_level: 0,
            origin: wgpu::Origin3d { x: part.x, y: part.y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyTextureInfo {
            texture: &backdrop.sharp.texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x: part.x - region.x, y: part.y - region.y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::Extent3d { width: part.w, height: part.h, depth_or_array_layers: 1 },
    );
}

/// The four strips of `r` grown by `outside` minus `r` shrunk by `inside` (or all of it when
/// nothing is left inside).
fn sharp_ring(out: &mut Vec<Rect>, r: Rect, outside: f32, inside: f32) {
    let outer = r.outset(outside);
    let hole = r.outset(-inside);
    if hole.is_empty() {
        out.push(outer);
        return;
    }
    out.push(Rect::new(outer.x, outer.y, outer.w, hole.y - outer.y));
    out.push(Rect::new(outer.x, hole.bottom(), outer.w, outer.bottom() - hole.bottom()));
    out.push(Rect::new(outer.x, hole.y, hole.x - outer.x, hole.h));
    out.push(Rect::new(hole.right(), hole.y, outer.right() - hole.right(), hole.h));
}

/// Where the first blur pass reads: the frame itself (at `origin`) or the sharp copy.
#[derive(Clone, Copy)]
struct BlurSource<'a> {
    view: &'a wgpu::TextureView,
    origin: (u32, u32),
}

#[allow(clippy::too_many_arguments)]
fn run_blur(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    encoder: &mut wgpu::CommandEncoder,
    [down, up, down_lab, up_lab]: [&wgpu::RenderPipeline; 4],
    sampler: &wgpu::Sampler,
    backdrop: &Backdrop,
    source: BlurSource<'_>,
    passes: &[wgpu::Buffer],
    region: Region,
    plan: BlurPlan,
    lab_level: u32,
) {
    let levels = plan.levels.clamp(1, MAX_LEVELS);
    let mut pass_index = 0usize;
    let mut run = |encoder: &mut wgpu::CommandEncoder,
                   pipeline: &wgpu::RenderPipeline,
                   src: &wgpu::TextureView,
                   src_origin: (u32, u32),
                   src_valid: (u32, u32),
                   dst: &wgpu::TextureView,
                   dst_valid: (u32, u32)| {
        let Some(buffer) = passes.get(pass_index) else { return };
        pass_index += 1;
        let data = GpuPass {
            src_origin: [src_origin.0 as f32, src_origin.1 as f32],
            src_valid: [src_valid.0 as f32, src_valid.1 as f32],
            offset: plan.offset,
            unused: [0.0; 3],
        };
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&data));
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass blur"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                entry(0, buffer.as_entire_binding()),
                entry(1, wgpu::BindingResource::Sampler(sampler)),
                entry(2, wgpu::BindingResource::TextureView(src)),
            ],
        });
        let mut pass = begin_load_pass(encoder, "glass blur", dst);
        pass.set_viewport(0.0, 0.0, dst_valid.0 as f32, dst_valid.1 as f32, 0.0, 1.0);
        pass.set_scissor_rect(0, 0, dst_valid.0, dst_valid.1);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    };
    let full = (region.w, region.h);
    if levels == 1 {
        run(encoder, down_lab, source.view, source.origin, full, &backdrop.lab.view, region.level(1));
        return;
    }
    // Down: backdrop -> 1/2 -> ... -> 1/2^levels (linear RGB).
    run(encoder, down, source.view, source.origin, full, &backdrop.down[0].view, region.level(1));
    for k in 2..=levels {
        let (src, dst) = (&backdrop.down[(k - 2) as usize], &backdrop.down[(k - 1) as usize]);
        run(encoder, down, &src.view, (0, 0), region.level(k - 1), &dst.view, region.level(k));
    }
    // Up: 1/2^levels -> ... (linear RGB), and the last step to `lab_level` (1/2 or 1/4) in OKLab.
    for k in (lab_level..levels).rev() {
        let src = if k + 1 == levels { &backdrop.down[k as usize] } else { &backdrop.up[(k - 1) as usize] };
        let (pipeline, dst) =
            if k == lab_level { (up_lab, &backdrop.lab) } else { (up, &backdrop.up[(k - 2) as usize]) };
        run(encoder, pipeline, &src.view, (0, 0), region.level(k + 1), &dst.view, region.level(k));
    }
}

fn begin_load_pass<'e>(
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

fn queue_readback(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    readbacks: &mut Vec<Readback>,
    stats: &wgpu::Buffer,
    ids: &[ContainerId],
) {
    let bytes = (ids.len() as u64 * 16).max(16);
    let free = readbacks.iter().position(|r| r.state == ReadState::Free && r.buffer.size() >= bytes);
    let index = match free {
        Some(i) => i,
        None if readbacks.len() < READBACKS => {
            readbacks.push(Readback {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("glass luma readback"),
                    size: bytes.next_power_of_two().max(256),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                state: ReadState::Free,
                ids: Vec::new(),
                done: Arc::new(AtomicBool::new(false)),
            });
            readbacks.len() - 1
        }
        // Every buffer is still in flight: skip this frame's probe readback.
        None => return,
    };
    let rb = &mut readbacks[index];
    encoder.copy_buffer_to_buffer(stats, 0, &rb.buffer, 0, bytes);
    rb.ids = ids.to_vec();
    rb.state = ReadState::Encoded;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_align_to_the_deepest_level() {
        let r = align_region(Rect::new(17.5, 3.0, 100.0, 20.0), (1000, 1000)).expect("region");
        assert_eq!((r.x, r.y), (16, 0));
        assert_eq!((r.x + r.w) % ALIGN, 0);
        assert!(r.rect().contains(&Rect::new(17.5, 3.0, 100.0, 20.0)));
        let clipped = align_region(Rect::new(990.0, 990.0, 50.0, 50.0), (1000, 1000)).expect("clipped");
        assert_eq!((clipped.x + clipped.w, clipped.y + clipped.h), (1000, 1000));
        assert!(align_region(Rect::new(-50.0, -50.0, 10.0, 10.0), (100, 100)).is_none());
    }

    /// A backdrop bound cuts the region inward: nothing past the bar's bottom is read.
    #[test]
    fn regions_clip_inward_to_a_bound() {
        let region = align_region(Rect::new(0.0, 0.0, 400.0, 150.0), (1000, 1000)).expect("region");
        let bar = Rect::new(0.0, 0.0, 1000.0, 104.0);
        let r = clip_region(region, bar, (1000, 1000)).expect("clipped");
        assert_eq!((r.x, r.y, r.x + r.w, r.y + r.h), (0, 0, 400, 96));
        // A bound reaching the frame's edge keeps an unaligned end there.
        let r =
            clip_region(Region { x: 0, y: 0, w: 1000, h: 50 }, Rect::new(0.0, 0.0, 1000.0, 50.0), (1000, 50))
                .expect("clipped");
        assert_eq!((r.w, r.h), (1000, 50));
        assert!(clip_region(region, Rect::new(0.0, 500.0, 10.0, 10.0), (1000, 1000)).is_none());
    }

    #[test]
    fn blur_plan_reaches_sigma_cheaply() {
        for sigma in [1.0, 6.0, 12.0, 20.0, 30.0, 39.0] {
            let plan = BlurPlan::for_sigma(sigma);
            assert!((plan.sigma() - sigma).abs() / sigma < 0.05, "{sigma}: {plan:?}");
            assert!(plan.offset >= OFFSET_RANGE.0 && plan.offset <= OFFSET_RANGE.1);
        }
        assert!(BlurPlan::for_sigma(20.0).levels <= BlurPlan::for_sigma(40.0).levels);
    }

    #[test]
    fn gpu_structs_are_vec4_aligned() {
        assert_eq!(std::mem::size_of::<GpuGlobals>() % 16, 0);
        assert_eq!(std::mem::size_of::<GpuShape>(), 112);
        assert_eq!(std::mem::size_of::<GpuContainer>(), 112);
    }
}
