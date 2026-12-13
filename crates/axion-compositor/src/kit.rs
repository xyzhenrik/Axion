//! The frame compositor of the macOS rebuild: draws an `axion_kit::DrawList` over the page
//! cards, with `axion-glass` for the glass levels, in the plan §4.4 order:
//!
//! page cards → Content → Glass(1) + its content → Glass(2) + … → Glass(3) + … → Overlay.
//!
//! - The frame is an sRGB texture ([`FRAME_FORMAT`]) seen through two views: the kit's prims,
//!   text and images draw through a linear-format view ([`KIT_FORMAT`]), so they blend in sRGB
//!   space like macOS and the web; the glass samples and writes through the sRGB view, so its
//!   optics work in linear light. [`KitCompositor::present`] blits the frame to the window.
//! - Prims are batched per layer: fills, strokes, shadows and icons are one instanced draw, text
//!   one glyphon draw, images one draw each. A prim may move to an earlier batch only past prims
//!   it does not overlap, so the list's order is kept wherever it matters.
//! - **Idle costs nothing:** [`KitCompositor::render`] draws only when the list changed, a page
//!   frame arrived, the size or the glass parameters changed, or [`KitCompositor::invalidate`]
//!   was called; otherwise it returns `None` and records no GPU work.
//! - **Dirty tracking:** the areas that changed below each glass level are collected
//!   ([`axion_kit::Layer::dirty`], page cards) until that level is drawn again, so its blurred
//!   backdrop is reused whenever nothing under it moved (plan §4.5).
//! - Capture and bench hooks: [`KitCompositor::read_back`], [`KitCompositor::set_timing`] /
//!   [`KitCompositor::take_timings`] (GPU timestamps), [`KitCompositor::frames_rendered`].

use std::collections::HashMap;

use axion_glass::{
    ContainerId, Dirty, Face, Glass, GlassParams, GpuTimer, LevelId, Rect, Style, Target, continuous_corner,
};
use axion_kit::{
    CalloutPaint, DrawList, IconCache, IconPlace, Level, MAX_GLASS_LEVEL, Prim, TextEngine, TextHandle,
};
use bytemuck::{Pod, Zeroable};
use glyphon::{
    Cache, ColorMode, Resolution, SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport,
};

/// Format of the composed frame (what the glass sees).
pub const FRAME_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Format of the view everything else draws through: the same bytes, blended without decoding.
pub const KIT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// How often [`KitCompositor::poll`] looks for glass probe results after a frame.
const PROBE_POLLS: u32 = 8;
/// Timestamps per frame (content, each glass level's passes, overlay).
const TIMER_CAPACITY: u32 = 48;
/// Corner smoothing of continuous corners when no glass parameters say otherwise.
const DEFAULT_SMOOTHING: f32 = 0.6;

/// A page frame placed in the window (under all of the kit's layers).
#[derive(Clone, Copy, Debug)]
pub struct PageCard<'a> {
    pub texture: &'a wgpu::TextureView,
    /// Where (px).
    pub rect: Rect,
    /// Texture region in 0–1.
    pub uv: Rect,
    /// Continuous corner radius (px).
    pub radius: f32,
    /// The view has an sRGB format (sampling decodes); false for CEF frames, which hold
    /// sRGB-encoded values in a linear format.
    pub srgb_view: bool,
}

impl<'a> PageCard<'a> {
    pub fn new(texture: &'a wgpu::TextureView, rect: Rect) -> Self {
        Self { texture, rect, uv: Rect::new(0.0, 0.0, 1.0, 1.0), radius: 0.0, srgb_view: false }
    }
}

/// One frame to compose.
#[derive(Clone, Copy)]
pub struct KitFrame<'a> {
    pub list: &'a DrawList,
    pub pages: &'a [PageCard<'a>],
    /// A page produced a new frame (or the cards moved) since the last render.
    pub pages_changed: bool,
    /// Glass parameters for this frame (see [`crate::kit_glass::glass_params`]); `None` draws no
    /// glass (Flat mode needs none).
    pub glass: Option<&'a GlassParams>,
}

/// What a render did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameReport {
    /// [`KitCompositor::frames_rendered`] after this frame.
    pub frame: u64,
    /// The area drawn again (px, whole pixels); the rest of the frame was kept.
    pub area: Rect,
    /// Glass levels drawn, and how many of them captured and blurred their backdrop again.
    pub glass_levels: u32,
    pub recaptured: u32,
    /// Instanced prim draws, text draws and image draws.
    pub prim_draws: u32,
    pub text_draws: u32,
    pub image_draws: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct PrimInstance {
    rect: [f32; 4],
    color: [f32; 4],
    shape: [f32; 4],
    uv: [f32; 4],
    clip: [f32; 4],
    clip_shape: [f32; 4],
    /// A popover's arrow (see `axion_glass::Arrow::gpu`); its radii are `clip_shape.zw`.
    arrow: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    size: [f32; 2],
    pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ImageUniform {
    rect: [f32; 4],
    uv: [f32; 4],
    clip: [f32; 4],
    shape: [f32; 4],
    clip_shape: [f32; 4],
}

const PRIM_ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4,
    6 => Float32x4
];

const KIND_FILL: f32 = 0.0;
const KIND_STROKE: f32 = 1.0;
const KIND_SHADOW: f32 = 2.0;
const KIND_ICON: f32 = 3.0;

/// Draw order inside one stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Quad = 0,
    Image = 1,
    Text = 2,
}

/// Whether `inner` (inside `outer`) reaches into one of `outer`'s corners rounded by `radius`.
fn shares_corner(inner: &Rect, outer: &Rect, radius: f32) -> bool {
    if radius <= 0.0 {
        return false;
    }
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    let (left, right) = (near(inner.x, outer.x), near(inner.x + inner.w, outer.x + outer.w));
    let (top, bottom) = (near(inner.y, outer.y), near(inner.y + inner.h, outer.y + outer.h));
    (left || right) && (top || bottom)
}

/// The active clip of a layer.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Clip {
    rect: Rect,
    /// Corner extent and exponent.
    corner: [f32; 2],
    /// The corner radius (px) it was pushed with.
    radius: f32,
}

#[derive(Clone, Copy, Debug)]
struct ImageItem {
    source: ImageSource,
    uniform: ImageUniform,
}

#[derive(Clone, Copy, Debug)]
enum ImageSource {
    Registered(u64),
    Page(usize),
}

#[derive(Clone, Copy, Debug)]
struct TextItem {
    handle: TextHandle,
    left: f32,
    top: f32,
    scale: f32,
    bounds: TextBounds,
    color: glyphon::Color,
}

#[derive(Clone, Copy, Debug)]
enum Payload {
    Quad(PrimInstance),
    Image(ImageItem),
    Text(TextItem),
}

#[derive(Clone, Copy, Debug)]
struct Item {
    stage: u32,
    kind: Kind,
    bounds: Rect,
    payload: Payload,
}

/// A draw in a layer's sequence.
#[derive(Clone, Debug)]
enum Run {
    Quads(std::ops::Range<u32>),
    Image(usize),
    Text(usize),
}

/// Assigns each item the earliest stage that still draws it after every earlier item it
/// overlaps (within a stage: quads, then images, then text), then orders the items for drawing.
fn assign_stages(items: &mut [Item]) {
    for i in 0..items.len() {
        let (before, rest) = items.split_at_mut(i);
        let item = &mut rest[0];
        let mut stage = 0;
        for other in before.iter() {
            if !other.bounds.intersects(&item.bounds) {
                continue;
            }
            let needed = if item.kind >= other.kind { other.stage } else { other.stage + 1 };
            stage = stage.max(needed);
        }
        item.stage = stage;
    }
    items.sort_by_key(|i| (i.stage, i.kind));
}

fn to_glyphon(c: [f32; 4]) -> glyphon::Color {
    let [r, g, b, a] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    glyphon::Color::rgba(r, g, b, a)
}

fn corners(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.right(), r.bottom()]
}

struct FrameTarget {
    size: [u32; 2],
    texture: wgpu::Texture,
    /// [`FRAME_FORMAT`]: the glass's view.
    srgb: wgpu::TextureView,
    /// [`KIT_FORMAT`]: everything else.
    view: wgpu::TextureView,
}

/// Composes kit frames (see the module docs).
pub struct KitCompositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    glass: Glass,
    prim_pipeline: wgpu::RenderPipeline,
    /// The prim pipeline without blending (the background of a partial frame).
    replace_pipeline: wgpu::RenderPipeline,
    prim_layout: wgpu::BindGroupLayout,
    image_pipeline: wgpu::RenderPipeline,
    image_layout: wgpu::BindGroupLayout,
    blits: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    frame_uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    instances: Option<wgpu::Buffer>,
    icons: IconCache,
    atlas_texture: Option<(wgpu::Texture, wgpu::TextureView, [u32; 2])>,
    prim_bind_group: Option<wgpu::BindGroup>,
    text_atlas: TextAtlas,
    text_viewport: Viewport,
    text_renderers: Vec<TextRenderer>,
    swash: SwashCache,
    images: HashMap<u64, (wgpu::TextureView, bool)>,
    target: Option<FrameTarget>,
    smoothing: f32,
    // Change tracking.
    frames: u64,
    last_list: Option<u64>,
    last_params: Option<GlassParams>,
    last_style: Style,
    last_pages: Vec<Rect>,
    forced: bool,
    /// The next frame draws everything.
    full_redraw: bool,
    /// Areas asked to be drawn again ([`KitCompositor::invalidate_rect`]).
    damage: Rect,
    /// Page content that changed ([`KitCompositor::invalidate_page_rect`]).
    page_damage: Rect,
    /// This render draws onto a target that already holds its backdrop
    /// ([`KitCompositor::render_onto`]).
    onto: bool,
    /// The target is someone else's texture ([`KitCompositor::render_onto`]).
    external: bool,
    /// Which glass levels this frame draws.
    glass_drawn: [bool; MAX_GLASS_LEVEL as usize],
    /// The window-background quad of a partial frame (index into the instances).
    background: Option<u32>,
    /// What the frame starts from: the list's background, or an opaque fill covering it.
    base: [f32; 4],
    /// Areas changed below each glass level since it was last drawn; `true`: everything.
    pending: [(Vec<Rect>, bool); MAX_GLASS_LEVEL as usize],
    /// Small-glass containers and the light/dark decision they were drawn with.
    flips: Vec<(ContainerId, Option<bool>)>,
    probe_polls: u32,
    timer: Option<GpuTimer>,
    timings: Vec<(&'static str, f64)>,
    // Per-frame scratch, kept for its capacity.
    items: Vec<Item>,
    quads: Vec<PrimInstance>,
    image_items: Vec<ImageItem>,
    text_items: Vec<Vec<TextItem>>,
    runs: Vec<Vec<Run>>,
}

impl KitCompositor {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let prim_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kit_prims.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/kit_prims.wgsl").into()),
        });
        let prim_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kit prims"),
            entries: &[
                crate::uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let prim_pipeline = crate::pipeline(
            device,
            "kit prims",
            &prim_layout,
            &prim_shader,
            &[wgpu::VertexBufferLayout {
                array_stride: size_of::<PrimInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &PRIM_ATTRIBUTES,
            }],
            KIT_FORMAT,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let replace_pipeline = crate::pipeline(
            device,
            "kit background",
            &prim_layout,
            &prim_shader,
            &[wgpu::VertexBufferLayout {
                array_stride: size_of::<PrimInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &PRIM_ATTRIBUTES,
            }],
            KIT_FORMAT,
            None,
        );
        let image_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kit_image.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/kit_image.wgsl").into()),
        });
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kit image"),
            entries: &[
                crate::uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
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
        let image_pipeline = crate::pipeline(
            device,
            "kit image",
            &image_layout,
            &image_shader,
            &[],
            KIT_FORMAT,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let frame_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kit frame"),
            size: size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kit"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let cache = Cache::new(device);
        let text_atlas = TextAtlas::with_color_mode(device, queue, &cache, KIT_FORMAT, ColorMode::Web);
        let text_viewport = Viewport::new(device, &cache);
        Self {
            device: device.clone(),
            queue: queue.clone(),
            glass: Glass::new(),
            prim_pipeline,
            replace_pipeline,
            prim_layout,
            image_pipeline,
            image_layout,
            blits: HashMap::new(),
            frame_uniform,
            sampler,
            instances: None,
            icons: IconCache::new(),
            atlas_texture: None,
            prim_bind_group: None,
            text_atlas,
            text_viewport,
            text_renderers: Vec::new(),
            swash: SwashCache::new(),
            images: HashMap::new(),
            target: None,
            smoothing: DEFAULT_SMOOTHING,
            frames: 0,
            last_list: None,
            last_params: None,
            last_style: Style::Liquid,
            last_pages: Vec::new(),
            forced: true,
            full_redraw: true,
            damage: Rect::default(),
            page_damage: Rect::default(),
            onto: false,
            external: false,
            glass_drawn: [false; MAX_GLASS_LEVEL as usize],
            background: None,
            base: [0.0; 4],
            pending: Default::default(),
            flips: Vec::new(),
            probe_polls: 0,
            timer: None,
            timings: Vec::new(),
            items: Vec::new(),
            quads: Vec::new(),
            image_items: Vec::new(),
            text_items: Vec::new(),
            runs: Vec::new(),
        }
    }

    /// Registers the texture behind `Prim::Image { id }`; `srgb_view` as for
    /// [`PageCard::srgb_view`]. The next frame redraws.
    pub fn set_image(&mut self, id: u64, view: wgpu::TextureView, srgb_view: bool) {
        self.images.insert(id, (view, srgb_view));
        self.forced = true;
        self.full_redraw = true;
    }

    pub fn remove_image(&mut self, id: u64) {
        if self.images.remove(&id).is_some() {
            self.forced = true;
            self.full_redraw = true;
        }
    }

    /// Makes the next [`KitCompositor::render`] draw the whole frame, with every glass backdrop
    /// recaptured.
    pub fn invalidate(&mut self) {
        self.forced = true;
        self.full_redraw = true;
        for p in &mut self.pending {
            p.1 = true;
        }
    }

    /// Makes the next [`KitCompositor::render`] draw `rect` (px) again, e.g. where a registered
    /// image changed its content.
    pub fn invalidate_rect(&mut self, rect: Rect) {
        if !rect.is_empty() {
            self.forced = true;
            self.damage = if self.damage.is_empty() { rect } else { self.damage.union(&rect) };
        }
    }

    /// Makes the next [`KitCompositor::render`] draw `rect` (px) again because page content
    /// changed there (a new page frame, drawn into a card the kit does not know as a page).
    /// Unlike [`KitCompositor::invalidate_rect`], only glass with a shape over `rect` captures
    /// its backdrop again: glass beside the page (the toolbar's, whose blur only reaches over
    /// the page's edge) keeps its cached backdrop, as the page never lies behind the bar
    /// (plan §4.5).
    pub fn invalidate_page_rect(&mut self, rect: Rect) {
        if !rect.is_empty() {
            self.forced = true;
            self.page_damage = if self.page_damage.is_empty() { rect } else { self.page_damage.union(&rect) };
        }
    }

    /// Frames drawn so far (an idle window keeps this still).
    pub fn frames_rendered(&self) -> u64 {
        self.frames
    }

    /// The glass renderer (luma probes, flip decisions; `None` until the first Liquid frame).
    pub fn glass(&mut self) -> &mut Glass {
        &mut self.glass
    }

    /// The light (true) or dark (false) face the small glass of container `key` (a kit
    /// container's `KeyId.0`) is drawn with, once its backdrop probe is back: what content on it
    /// should contrast with. `None` before the first probe result (the appearance holds).
    pub fn glass_face(&mut self, key: u64) -> Option<bool> {
        self.glass.renderer()?.flip(ContainerId(key))
    }

    /// The composed frame of the last render ([`FRAME_FORMAT`], sRGB-encoded bytes).
    pub fn target(&self) -> Option<&wgpu::Texture> {
        self.target.as_ref().map(|t| &t.texture)
    }

    /// Records GPU timestamps for every frame from now on (needs the device's timestamp
    /// features; returns whether timing is on).
    pub fn set_timing(&mut self, on: bool) -> bool {
        self.timer = if on { GpuTimer::new(&self.device, &self.queue, TIMER_CAPACITY) } else { None };
        self.timer.is_some()
    }

    /// The last frame's GPU times as `(label, ms)`: waits for the GPU (benches only).
    pub fn take_timings(&mut self) -> Vec<(&'static str, f64)> {
        if self.timings.is_empty()
            && let Some(timer) = &self.timer
        {
            self.timings = timer.read(&self.device);
        }
        std::mem::take(&mut self.timings)
    }

    /// Whether `frame` would draw anything new.
    pub fn needs_render(&self, frame: &KitFrame<'_>) -> bool {
        let list = frame.list;
        let size = [list.size[0].max(1), list.size[1].max(1)];
        self.forced
            || frame.pages_changed
            || self.target.as_ref().is_none_or(|t| t.size != size)
            || self.last_style != list.glass_style
            || self.last_params.as_ref() != frame.glass
            || match self.last_list {
                None => true,
                Some(last) => last != list.frame && (list.changed() || list.frame != last + 1),
            }
    }

    /// Looks for glass probe results that arrived since the last frame; returns whether the
    /// window should draw again (small glass flipped light/dark). Cheap; call it on idle wakes
    /// for a few frames after a render.
    pub fn poll(&mut self) -> bool {
        if self.probe_polls == 0 || self.flips.is_empty() {
            return false;
        }
        self.probe_polls -= 1;
        self.glass.after_submit(&self.device);
        let Some(renderer) = self.glass.renderer() else { return false };
        let flipped = self.flips.iter().any(|(id, was)| renderer.flip(*id) != *was);
        if flipped {
            self.invalidate();
        }
        flipped
    }

    /// Draws `frame`'s layers onto `target`, which already holds everything under them, drawn
    /// anew for this frame by someone else (the browser's `axion-ui` compositor while screens
    /// move to the kit): no clear, no background, no page cards (`frame.pages` is ignored).
    /// Every layer is drawn again (only the kit's own shapes: cheap); glass composites from its
    /// cached backdrop unless something under it changed ([`KitCompositor::invalidate_rect`],
    /// [`KitCompositor::invalidate_page_rect`], the list's own changes).
    ///
    /// `target` has the list's size, the format [`FRAME_FORMAT`] with [`KIT_FORMAT`] as a view
    /// format (like this compositor's own frames), and `COPY_SRC` (glass copies its backdrop).
    /// A compositor used this way should only be used this way.
    pub fn render_onto(
        &mut self,
        frame: KitFrame<'_>,
        text: &mut TextEngine,
        target: &wgpu::Texture,
    ) -> Option<FrameReport> {
        if self.target.as_ref().is_none_or(|t| &t.texture != target) {
            let srgb = target.create_view(&wgpu::TextureViewDescriptor {
                label: Some("kit target (sRGB view)"),
                format: Some(FRAME_FORMAT),
                ..Default::default()
            });
            let view = target.create_view(&wgpu::TextureViewDescriptor {
                label: Some("kit target (linear view)"),
                format: Some(KIT_FORMAT),
                ..Default::default()
            });
            let size = [target.width(), target.height()];
            self.target = Some(FrameTarget { size, texture: target.clone(), srgb, view });
            self.external = true;
            self.invalidate();
        }
        self.onto = true;
        self.forced = true;
        let report = self.render(KitFrame { pages: &[], pages_changed: false, ..frame }, text);
        self.onto = false;
        report
    }

    /// Composes `frame` into the frame texture when anything changed ([`KitCompositor::needs_render`]);
    /// `None` when idle (no GPU work at all).
    pub fn render(&mut self, frame: KitFrame<'_>, text: &mut TextEngine) -> Option<FrameReport> {
        if !self.needs_render(&frame) {
            // Nothing in this list differs from what is drawn.
            self.last_list = Some(frame.list.frame);
            return None;
        }
        let list = frame.list;
        let size = [list.size[0].max(1), list.size[1].max(1)];
        let resized = !self.onto && self.ensure_target(size);
        if let Some(params) = frame.glass {
            self.smoothing = params.corner_smoothing;
        }
        let liquid = list.glass_style == Style::Liquid && frame.glass.is_some();
        if list.glass_style == Style::Flat {
            self.glass.release();
        }

        // What changed below each glass level since it was last drawn.
        // Lists made but never drawn: their changes are unknown.
        let skipped = self.last_list.is_none_or(|last| list.frame != last && list.frame != last + 1);
        let everything = resized
            || skipped
            || self.last_style != list.glass_style
            || self.last_params.as_ref() != frame.glass;
        // A list's changes count once (the same list drawn again changed nothing).
        let new_list = self.last_list != Some(list.frame);
        let page_rects: Vec<Rect> = frame.pages.iter().map(|p| p.rect).collect();
        let pages_moved = frame.pages_changed || page_rects != self.last_pages;
        for (i, pending) in self.pending.iter_mut().enumerate() {
            let level = i + 1;
            if everything || self.full_redraw {
                pending.1 = true;
            }
            if pages_moved {
                pending.0.extend(page_rects.iter().copied());
                pending.0.extend(self.last_pages.iter().copied());
            }
            if !self.damage.is_empty() {
                pending.0.push(self.damage);
            }
            let page = self.page_damage;
            if !page.is_empty()
                && list
                    .layers()
                    .get(level)
                    .is_some_and(|l| l.glass.shapes.iter().any(|s| s.rect.intersects(&page)))
            {
                pending.0.push(page);
            }
            for layer in &list.layers()[..level] {
                if new_list && layer.changed && !layer.dirty.is_empty() {
                    pending.0.push(layer.dirty);
                }
            }
            if pending.0.len() > 64 {
                pending.1 = true;
                pending.0.clear();
            }
        }

        // The area to draw again this frame.
        let full = Rect::new(0.0, 0.0, size[0] as f32, size[1] as f32);
        let mut area = self.damage;
        if !self.page_damage.is_empty() {
            area = if area.is_empty() { self.page_damage } else { area.union(&self.page_damage) };
        }
        if pages_moved {
            for r in page_rects.iter().chain(&self.last_pages) {
                area = area.union(r);
            }
        }
        if new_list {
            for layer in list.layers() {
                if layer.changed {
                    area = area.union(&layer.dirty);
                }
            }
        }
        if everything || self.full_redraw {
            area = full;
        }
        // Glass draws its whole level and samples around it: a level the area touches is drawn
        // again completely, with everything its backdrop samples.
        let margin = frame.glass.map_or(0.0, glass_reach);
        let levels: Vec<Rect> = list
            .layers()
            .iter()
            .map(|l| {
                if liquid && !l.glass.is_empty() {
                    l.glass.shapes.iter().fold(Rect::default(), |acc, s| acc.union(&s.rect)).outset(margin)
                } else {
                    Rect::default()
                }
            })
            .collect();
        if self.onto {
            // The backdrop was drawn anew everywhere: so is everything on it.
            area = full;
        }
        loop {
            let grown = levels.iter().fold(area, |acc, g| if acc.intersects(g) { acc.union(g) } else { acc });
            if grown == area {
                break;
            }
            area = grown;
        }
        let area = scissor_rect(area.intersect(&full));
        self.glass_drawn = std::array::from_fn(|i| levels.get(i + 1).is_some_and(|g| area.intersects(g)));

        let report = if area.is_empty() {
            None
        } else {
            text.begin_frame();
            self.build(&frame, text, area);
            let report = self.encode(&frame, text, liquid, area);
            self.frames += 1;
            Some(FrameReport { frame: self.frames, area, ..report })
        };
        self.last_list = Some(list.frame);
        self.last_params = frame.glass.cloned();
        self.last_style = list.glass_style;
        self.last_pages = page_rects;
        self.forced = false;
        self.full_redraw = false;
        self.damage = Rect::default();
        self.page_damage = Rect::default();
        report
    }

    fn ensure_target(&mut self, size: [u32; 2]) -> bool {
        if !self.external && self.target.as_ref().is_some_and(|t| t.size == size) {
            return false;
        }
        self.external = false;
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kit frame"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FRAME_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[KIT_FORMAT],
        });
        let srgb = texture.create_view(&Default::default());
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("kit frame (linear view)"),
            format: Some(KIT_FORMAT),
            ..Default::default()
        });
        self.target = Some(FrameTarget { size, texture, srgb, view });
        true
    }

    /// Turns the list into per-layer runs (CPU only).
    fn build(&mut self, frame: &KitFrame<'_>, text: &mut TextEngine, area: Rect) {
        // Twice at most: when the icon atlas starts over mid-frame, earlier slots are stale.
        for _ in 0..2 {
            let generation = self.icons.atlas().generation();
            self.build_once(frame, text, area);
            if self.icons.atlas().generation() == generation {
                return;
            }
        }
    }

    fn build_once(&mut self, frame: &KitFrame<'_>, text: &mut TextEngine, area: Rect) {
        let list = frame.list;
        let full = Rect::new(0.0, 0.0, list.size[0] as f32, list.size[1] as f32);
        let no_clip = Clip { rect: full, corner: [0.0, 2.0], radius: 0.0 };
        self.quads.clear();
        self.base = list.background;
        // A partial frame starts by painting the window background over its area (unless the
        // target already holds the backdrop: `render_onto`).
        self.background = (area != full && !self.onto).then(|| {
            self.quads.push(PrimInstance {
                rect: [area.x, area.y, area.w, area.h],
                color: list.background,
                shape: [0.0, 2.0, KIND_FILL, 0.0],
                uv: [0.0; 4],
                clip: corners(full),
                clip_shape: [0.0, 2.0, 0.0, 0.0],
                arrow: [0.0; 4],
            });
            0
        });
        self.image_items.clear();
        for t in &mut self.text_items {
            t.clear();
        }
        let mut text_runs = 0;
        self.runs.resize_with(list.layers().len() + 1, Vec::new);
        for r in &mut self.runs {
            r.clear();
        }

        // Page cards: their own run list (index 0), under the layers.
        for (n, page) in frame.pages.iter().enumerate() {
            if !page.rect.intersects(&area) {
                continue;
            }
            let (extent, exp) = self.corner(page.radius, page.rect);
            self.image_items.push(ImageItem {
                source: ImageSource::Page(n),
                uniform: image_uniform(page.rect, page.uv, [extent, exp], 1.0, page.srgb_view, no_clip, full),
            });
            self.runs[0].push(Run::Image(self.image_items.len() - 1));
        }

        let mut clips: Vec<Clip> = Vec::new();
        for (li, layer) in list.layers().iter().enumerate() {
            self.items.clear();
            clips.clear();
            for prim in &layer.prims {
                let clip = clips.last().copied().unwrap_or(no_clip);
                // More items drawn for the one primitive (pieces of a shadow).
                let mut extra: Vec<Item> = Vec::new();
                let item = match *prim {
                    Prim::PushClip { rect, radius } => {
                        let r = rect.intersect(&clip.rect);
                        // A clip reaching into a corner of a rounder one keeps that corner (a
                        // sidebar filling a modal panel's side).
                        let radius = if shares_corner(&r, &clip.rect, clip.radius) {
                            radius.max(clip.radius)
                        } else {
                            radius
                        };
                        let (extent, exp) = self.corner(radius, r);
                        clips.push(Clip { rect: r, corner: [extent, exp], radius });
                        continue;
                    }
                    Prim::PopClip => {
                        clips.pop();
                        continue;
                    }
                    Prim::Rect { rect, radius, color } => {
                        self.quad(rect, radius, color, KIND_FILL, 0.0, clip)
                    }
                    Prim::Stroke { rect, radius, width, color } => {
                        self.quad(rect, radius, color, KIND_STROKE, width, clip)
                    }
                    Prim::Shadow { rect, radius, offset_y, blur, color, covered } => {
                        let mut r = rect;
                        r.y += offset_y;
                        let mut item = self.quad(r, radius, color, KIND_SHADOW, 0.5 * blur, clip);
                        // Under the shape's own opaque fill the middle is never seen: the shadow is
                        // drawn as the four pieces around the rectangle inside the corners (a
                        // card is mostly middle).
                        if covered
                            && let Some(first) = &mut item
                            && let Payload::Quad(q) = first.payload
                        {
                            let inset = q.shape[0] + 1.0;
                            let hole = Rect::new(
                                rect.x + inset,
                                rect.y + inset,
                                rect.w - 2.0 * inset,
                                rect.h - 2.0 * inset,
                            );
                            let outer = first.bounds;
                            if hole.w > 0.0 && hole.h > 0.0 && outer.contains(&hole) {
                                let pieces = [
                                    Rect::new(outer.x, outer.y, outer.w, hole.y - outer.y),
                                    Rect::new(
                                        outer.x,
                                        hole.bottom(),
                                        outer.w,
                                        outer.bottom() - hole.bottom(),
                                    ),
                                    Rect::new(outer.x, hole.y, hole.x - outer.x, hole.h),
                                    Rect::new(hole.right(), hole.y, outer.right() - hole.right(), hole.h),
                                ];
                                for (n, piece) in pieces.iter().enumerate() {
                                    let mut quad = q;
                                    quad.uv = [piece.x, piece.y, piece.right(), piece.bottom()];
                                    let part = Item {
                                        stage: 0,
                                        kind: Kind::Quad,
                                        bounds: *piece,
                                        payload: Payload::Quad(quad),
                                    };
                                    if n == 0 {
                                        *first = part;
                                    } else {
                                        extra.push(part);
                                    }
                                }
                            }
                        }
                        item
                    }
                    Prim::Callout { rect, radius, arrow, paint, color } => {
                        let mut r = rect;
                        let (kind, param) = match paint {
                            CalloutPaint::Fill => (KIND_FILL, 0.0),
                            CalloutPaint::Stroke { width } => (KIND_STROKE, width),
                            CalloutPaint::Shadow { offset_y, blur } => {
                                r.y += offset_y;
                                (KIND_SHADOW, 0.5 * blur)
                            }
                        };
                        self.quad(r, radius, color, kind, param, clip).map(|mut item| {
                            if arrow.is_visible() {
                                let (geo, radii) = arrow.gpu(r);
                                let reach = item.bounds.x - r.x;
                                item.bounds = item.bounds.union(&arrow.bounds(r).outset(-reach));
                                if let Payload::Quad(q) = &mut item.payload {
                                    q.arrow = geo;
                                    q.clip_shape[2] = radii[0];
                                    q.clip_shape[3] = radii[1];
                                }
                            }
                            item
                        })
                    }
                    Prim::Icon { rect, icon, weight, color, rotation } => {
                        // Placed to a quarter pixel: the raster is shifted inside its square.
                        let place = IconPlace::new(rect.center(), rect.w.min(rect.h));
                        let Some(slot) = self.icons.get_placed(icon, weight, place.px, rotation, place.sub)
                        else {
                            continue;
                        };
                        let side = place.side as f32;
                        let r = Rect::new(place.origin[0] as f32, place.origin[1] as f32, side, side);
                        let quad = PrimInstance {
                            rect: [r.x, r.y, r.w, r.h],
                            color,
                            shape: [0.0, 2.0, KIND_ICON, 0.0],
                            uv: [
                                slot.x as f32,
                                slot.y as f32,
                                (slot.x + slot.w) as f32,
                                (slot.y + slot.h) as f32,
                            ],
                            clip: corners(clip.rect),
                            clip_shape: [clip.corner[0], clip.corner[1], 0.0, 0.0],
                            arrow: [0.0; 4],
                        };
                        Some(Item { stage: 0, kind: Kind::Quad, bounds: r, payload: Payload::Quad(quad) })
                    }
                    Prim::Image { rect, radius, id, opacity, uv } => {
                        let Some((_, srgb_view)) = self.images.get(&id) else { continue };
                        let (extent, exp) = self.corner(radius, rect);
                        let uniform = image_uniform(rect, uv, [extent, exp], opacity, *srgb_view, clip, full);
                        let image = ImageItem { source: ImageSource::Registered(id), uniform };
                        Some(Item {
                            stage: 0,
                            kind: Kind::Image,
                            bounds: rect,
                            payload: Payload::Image(image),
                        })
                    }
                    Prim::Text { text: slice, color, .. } => {
                        let Some(placed) = text.place(prim, list.text(slice), list.scale) else { continue };
                        let c = clip.rect;
                        let bounds = TextBounds {
                            left: c.x.floor() as i32,
                            top: c.y.floor() as i32,
                            right: c.right().ceil() as i32,
                            bottom: c.bottom().ceil() as i32,
                        };
                        let drawn = Rect::new(placed.left, placed.top, placed.size[0], placed.size[1]);
                        let item = TextItem {
                            handle: placed.handle,
                            left: placed.left,
                            top: placed.top,
                            scale: placed.scale,
                            bounds,
                            color: to_glyphon(color),
                        };
                        Some(Item { stage: 0, kind: Kind::Text, bounds: drawn, payload: Payload::Text(item) })
                    }
                };
                if let Some(mut item) = item {
                    // Opaque fills under everything that cover the area become the clear colour:
                    // one full-frame layer less to blend (the iGPU's bottleneck is bandwidth).
                    if li == 0
                        && !self.onto
                        && self.items.is_empty()
                        && self.runs[0].is_empty()
                        && let Payload::Quad(q) = &item.payload
                        && q.shape[2] == KIND_FILL
                        && q.shape[0] == 0.0
                        && q.color[3] >= 1.0
                        && clip == no_clip
                        && Rect::new(q.rect[0], q.rect[1], q.rect[2], q.rect[3]).contains(&area)
                    {
                        self.base = q.color;
                        continue;
                    }
                    item.bounds = item.bounds.intersect(&clip.rect).intersect(&area);
                    if !item.bounds.is_empty() {
                        self.items.push(item);
                    }
                }
                for mut part in extra {
                    part.bounds = part.bounds.intersect(&clip.rect).intersect(&area);
                    if !part.bounds.is_empty() {
                        self.items.push(part);
                    }
                }
            }
            assign_stages(&mut self.items);

            // Items → runs; neighbours of one kind share a draw (nothing is drawn between them).
            let runs = &mut self.runs[li + 1];
            for item in &self.items {
                match item.payload {
                    Payload::Quad(q) => {
                        self.quads.push(q);
                        let end = self.quads.len() as u32;
                        match runs.last_mut() {
                            Some(Run::Quads(range)) => range.end = end,
                            _ => runs.push(Run::Quads(end - 1..end)),
                        }
                    }
                    Payload::Image(image) => {
                        self.image_items.push(image);
                        runs.push(Run::Image(self.image_items.len() - 1));
                    }
                    Payload::Text(t) => {
                        if !matches!(runs.last(), Some(Run::Text(_))) {
                            if self.text_items.len() <= text_runs {
                                self.text_items.push(Vec::new());
                            }
                            runs.push(Run::Text(text_runs));
                            text_runs += 1;
                        }
                        self.text_items[text_runs - 1].push(t);
                    }
                }
            }
        }
        self.text_items.truncate(text_runs);
        if let Some(i) = self.background
            && let Some(q) = self.quads.get_mut(i as usize)
        {
            q.color = self.base;
        }
    }

    /// Continuous corner extent and exponent for `radius` on `rect`.
    fn corner(&self, radius: f32, rect: Rect) -> (f32, f32) {
        continuous_corner(radius, self.smoothing, 0.5 * rect.w.min(rect.h))
    }

    fn quad(
        &self,
        rect: Rect,
        radius: f32,
        color: [f32; 4],
        kind: f32,
        param: f32,
        clip: Clip,
    ) -> Option<Item> {
        if color[3] <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
            return None;
        }
        let (extent, exp) = self.corner(radius, rect);
        let reach = if kind == KIND_SHADOW { 3.0 * param } else { 0.5 * param };
        Some(Item {
            stage: 0,
            kind: Kind::Quad,
            bounds: rect.outset(reach + 0.5),
            payload: Payload::Quad(PrimInstance {
                rect: [rect.x, rect.y, rect.w, rect.h],
                color,
                shape: [extent, exp, kind, param],
                uv: [0.0; 4],
                clip: corners(clip.rect),
                clip_shape: [clip.corner[0], clip.corner[1], 0.0, 0.0],
                arrow: [0.0; 4],
            }),
        })
    }

    /// Uploads and records the frame, submits it.
    fn encode(
        &mut self,
        frame: &KitFrame<'_>,
        text: &mut TextEngine,
        liquid: bool,
        area: Rect,
    ) -> FrameReport {
        let mut report = FrameReport::default();
        let list = frame.list;
        let Some(target) = self.target.take() else { return report };
        let size = target.size;

        // Uploads: frame uniform, icon atlas, instances, text.
        self.queue.write_buffer(
            &self.frame_uniform,
            0,
            bytemuck::bytes_of(&FrameUniform { size: [size[0] as f32, size[1] as f32], pad: [0.0; 2] }),
        );
        self.upload_atlas();
        if !self.quads.is_empty() {
            let bytes = (self.quads.len() * size_of::<PrimInstance>()) as u64;
            if self.instances.as_ref().is_none_or(|b| b.size() < bytes) {
                self.instances = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("kit prims"),
                    size: bytes.next_power_of_two(),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            if let Some(buffer) = &self.instances {
                self.queue.write_buffer(buffer, 0, bytemuck::cast_slice(&self.quads));
            }
        }
        self.text_viewport.update(&self.queue, Resolution { width: size[0], height: size[1] });
        while self.text_renderers.len() < self.text_items.len() {
            self.text_renderers.push(TextRenderer::new(
                &mut self.text_atlas,
                &self.device,
                wgpu::MultisampleState::default(),
                None,
            ));
        }
        {
            let (fonts, buffers) = text.parts();
            for (renderer, items) in self.text_renderers.iter_mut().zip(&self.text_items) {
                let areas = items.iter().filter_map(|t| {
                    Some(TextArea {
                        buffer: buffers.get(t.handle)?,
                        left: t.left,
                        top: t.top,
                        scale: t.scale,
                        bounds: t.bounds,
                        default_color: t.color,
                        custom_glyphs: &[],
                    })
                });
                if let Err(error) = renderer.prepare(
                    &self.device,
                    &self.queue,
                    fonts,
                    &mut self.text_atlas,
                    &self.text_viewport,
                    areas,
                    &mut self.swash,
                ) {
                    tracing::warn!(%error, "preparing kit text failed");
                }
            }
        }
        let image_groups: Vec<Option<wgpu::BindGroup>> = (0..self.image_items.len())
            .map(|i| {
                let item = self.image_items[i];
                let view = match item.source {
                    ImageSource::Page(n) => frame.pages.get(n).map(|p| p.texture),
                    ImageSource::Registered(id) => self.images.get(&id).map(|(v, _)| v),
                }?;
                Some(self.image_bind_group(&item.uniform, view))
            })
            .collect();

        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("kit frame") });
        if let Some(timer) = &mut self.timer {
            timer.reset();
            timer.stamp(&mut encoder, "begin");
        }
        let [r, g, b, a] = self.base.map(f64::from);
        // A partial frame keeps what lies outside its area: no clear, a background quad instead.
        let clear = (self.background.is_none() && !self.onto).then_some(wgpu::Color { r, g, b, a });
        let scissor = |pass: &mut wgpu::RenderPass<'_>| {
            pass.set_scissor_rect(area.x as u32, area.y as u32, area.w as u32, area.h as u32);
        };

        // Pages and level-0 content share the first pass.
        {
            let mut pass = begin(&mut encoder, "kit content", &target.view, clear);
            scissor(&mut pass);
            if let (Some(index), Some(buffer), Some(group)) =
                (self.background, &self.instances, &self.prim_bind_group)
            {
                pass.set_pipeline(&self.replace_pipeline);
                pass.set_bind_group(0, group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..4, index..index + 1);
            }
            self.draw_runs(&mut pass, 0, &image_groups, &mut report);
            self.draw_runs(&mut pass, 1, &image_groups, &mut report);
        }
        if let Some(timer) = &mut self.timer {
            timer.stamp(&mut encoder, "content");
        }

        self.flips.clear();
        let layers = list.layers();
        for (li, layer) in layers.iter().enumerate().skip(1) {
            if let (true, Some(id), Some(params)) = (liquid, layer.level.glass_id(), frame.glass)
                && !layer.glass.is_empty()
            {
                let index = (id.0 as usize).saturating_sub(1).min(self.pending.len() - 1);
                if !self.glass_drawn[index] {
                    // Outside this frame's area: last frame's glass stays.
                    continue;
                }
                let (rects, all) = &self.pending[index];
                let dirty = if *all { Dirty::All } else { Dirty::Rects(rects) };
                let drawn = self.glass.draw_level(
                    Style::Liquid,
                    &self.device,
                    &self.queue,
                    &mut encoder,
                    Target { texture: &target.texture, view: &target.srgb },
                    LevelId(id.0),
                    &layer.glass,
                    params,
                    dirty,
                    self.timer.as_mut(),
                );
                if let Some(level) = drawn {
                    report.glass_levels += 1;
                    report.recaptured += u32::from(level.recaptured);
                    self.pending[index] = (Vec::new(), false);
                }
            }
            if self.runs[li + 1].is_empty() {
                continue;
            }
            {
                let label = if layer.level == Level::Overlay { "kit overlay" } else { "kit glass content" };
                let mut pass = begin(&mut encoder, label, &target.view, None);
                scissor(&mut pass);
                self.draw_runs(&mut pass, li + 1, &image_groups, &mut report);
            }
            if let Some(timer) = &mut self.timer {
                timer.stamp(
                    &mut encoder,
                    if layer.level == Level::Overlay { "overlay" } else { "glass content" },
                );
            }
        }
        if let Some(timer) = &self.timer {
            timer.resolve(&mut encoder);
        }
        // The faces this frame was drawn with, for `poll` to compare. Collected after drawing:
        // the first Liquid frame is what builds the renderer.
        if liquid && let Some(renderer) = self.glass.renderer() {
            let auto = layers.iter().flat_map(|l| &l.glass.containers).filter(|c| c.face == Face::Auto);
            self.flips.extend(auto.map(|c| (c.id, renderer.flip(c.id))));
        }
        self.queue.submit([encoder.finish()]);
        self.glass.after_submit(&self.device);
        self.probe_polls = if self.flips.is_empty() { 0 } else { PROBE_POLLS };
        self.text_atlas.trim();
        self.timings.clear();
        self.target = Some(target);
        report
    }

    fn draw_runs(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        index: usize,
        image_groups: &[Option<wgpu::BindGroup>],
        report: &mut FrameReport,
    ) {
        for run in &self.runs[index] {
            match run {
                Run::Quads(range) => {
                    let (Some(buffer), Some(group)) = (&self.instances, &self.prim_bind_group) else {
                        continue;
                    };
                    pass.set_pipeline(&self.prim_pipeline);
                    pass.set_bind_group(0, group, &[]);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..4, range.clone());
                    report.prim_draws += 1;
                }
                Run::Image(i) => {
                    let Some(Some(group)) = image_groups.get(*i) else { continue };
                    pass.set_pipeline(&self.image_pipeline);
                    pass.set_bind_group(0, group, &[]);
                    pass.draw(0..4, 0..1);
                    report.image_draws += 1;
                }
                Run::Text(t) => {
                    let Some(renderer) = self.text_renderers.get(*t) else { continue };
                    if let Err(error) = renderer.render(&self.text_atlas, &self.text_viewport, pass) {
                        tracing::warn!(%error, "drawing kit text failed");
                    }
                    report.text_draws += 1;
                }
            }
        }
    }

    /// Mirrors the icon atlas into its texture (only the rows that changed).
    fn upload_atlas(&mut self) {
        let atlas = self.icons.atlas_mut();
        let Some((resized, start, end)) = atlas.take_dirty() else {
            if self.prim_bind_group.is_some() {
                return;
            }
            // First frame without icons: still needs a texture to bind.
            return self.make_atlas_texture();
        };
        let atlas_size = atlas.size();
        if resized || self.atlas_texture.as_ref().is_none_or(|t| t.2 != atlas_size) {
            self.make_atlas_texture();
        }
        let atlas = self.icons.atlas();
        let Some((texture, _, _)) = &self.atlas_texture else { return };
        let width = atlas.size()[0];
        let (start, end) = if resized { (0, atlas.size()[1]) } else { (start, end.min(atlas.size()[1])) };
        if end <= start {
            return;
        }
        let rows = &atlas.pixels()[(start * width) as usize..(end * width) as usize];
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: start, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            rows,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width), rows_per_image: None },
            wgpu::Extent3d { width, height: end - start, depth_or_array_layers: 1 },
        );
    }

    fn make_atlas_texture(&mut self) {
        let size = self.icons.atlas().size();
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kit icon atlas"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        self.prim_bind_group = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("kit prims"),
            layout: &self.prim_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.frame_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        }));
        self.atlas_texture = Some((texture, view, size));
    }

    fn image_bind_group(&self, uniform: &ImageUniform, view: &wgpu::TextureView) -> wgpu::BindGroup {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kit image"),
            size: size_of::<ImageUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, bytemuck::bytes_of(uniform));
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("kit image"),
            layout: &self.image_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(view) },
            ],
        })
    }

    /// Copies the composed frame onto `output` (the window's surface view, of `format` and the
    /// frame's size). Only needed after a [`KitCompositor::render`] that returned a report, or
    /// when the surface lost its content.
    pub fn present(&mut self, output: &wgpu::TextureView, format: wgpu::TextureFormat) {
        let Some(target) = &self.target else { return };
        if !self.blits.contains_key(&format) {
            let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("kit_image.wgsl (blit)"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/kit_image.wgsl").into()),
            });
            let pipeline =
                crate::pipeline(&self.device, "kit blit", &self.image_layout, &shader, &[], format, None);
            self.blits.insert(format, pipeline);
        }
        let Some(pipeline) = self.blits.get(&format) else { return };
        let full = Rect::new(0.0, 0.0, target.size[0] as f32, target.size[1] as f32);
        let mut uniform = image_uniform(
            full,
            Rect::new(0.0, 0.0, 1.0, 1.0),
            [0.0, 2.0],
            1.0,
            false,
            Clip { rect: full, corner: [0.0, 2.0], radius: 0.0 },
            full,
        );
        // The frame's bytes are sRGB-encoded: an sRGB surface encodes again, so decode first.
        uniform.shape[3] = if format.is_srgb() { 2.0 } else { 0.0 };
        let group = self.image_bind_group(&uniform, &target.view);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("kit present") });
        {
            let mut pass = begin(&mut encoder, "kit present", output, Some(wgpu::Color::BLACK));
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..4, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }

    /// Reads the composed frame back as tightly packed sRGB RGBA8 (captures and tests; blocks).
    pub fn read_back(&self) -> Option<(u32, u32, Vec<u8>)> {
        let target = self.target.as_ref()?;
        let [width, height] = target.size;
        let row = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kit read back"),
            size: u64::from(row * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.texture.as_image_copy(),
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

fn image_uniform(
    rect: Rect,
    uv: Rect,
    corner: [f32; 2],
    opacity: f32,
    srgb_view: bool,
    clip: Clip,
    frame: Rect,
) -> ImageUniform {
    ImageUniform {
        rect: [rect.x, rect.y, rect.w, rect.h],
        uv: [uv.x, uv.y, uv.w, uv.h],
        clip: corners(clip.rect),
        shape: [corner[0], corner[1], opacity, if srgb_view { 1.0 } else { 0.0 }],
        clip_shape: [clip.corner[0], clip.corner[1], frame.w.max(1.0), frame.h.max(1.0)],
    }
}

/// How far glass reaches beyond its shapes (px): its shadow, and the backdrop its blur and
/// refraction sample.
fn glass_reach(p: &GlassParams) -> f32 {
    let blur = 4.0 * p.blur_sigma.max(p.clear_blur_sigma);
    let lens = p.band_small.max(p.band_large) * p.refraction + p.dispersion;
    let shadow = 3.0 * p.shadow_small.sigma.max(p.shadow_large.sigma)
        + p.shadow_small.offset_y.abs().max(p.shadow_large.offset_y.abs());
    blur.max(shadow) + lens + 8.0
}

/// `r` grown to whole pixels.
fn scissor_rect(r: Rect) -> Rect {
    if r.is_empty() {
        return Rect::default();
    }
    let (x, y) = (r.x.max(0.0).floor(), r.y.max(0.0).floor());
    Rect::new(x, y, (r.right().ceil() - x).max(0.0), (r.bottom().ceil() - y).max(0.0))
}

fn begin<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
    clear: Option<wgpu::Color>,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: Kind, x: f32) -> Item {
        Item {
            stage: 0,
            kind,
            bounds: Rect::new(x, 0.0, 10.0, 10.0),
            payload: Payload::Quad(PrimInstance::default()),
        }
    }

    fn order(items: &[Item]) -> Vec<(u32, Kind, f32)> {
        items.iter().map(|i| (i.stage, i.kind, i.bounds.x)).collect()
    }

    #[test]
    fn stages_keep_the_order_of_overlapping_prims() {
        // Fill, its text, then a fill over the text: the second fill must come after the text.
        let mut items = vec![item(Kind::Quad, 0.0), item(Kind::Text, 0.0), item(Kind::Quad, 5.0)];
        assign_stages(&mut items);
        assert_eq!(order(&items), vec![(0, Kind::Quad, 0.0), (0, Kind::Text, 0.0), (1, Kind::Quad, 5.0)]);
    }

    #[test]
    fn separate_rows_share_one_batch_per_kind() {
        // Row after row of fill + text: two draws in total.
        let mut items = Vec::new();
        for row in 0..5 {
            items.push(item(Kind::Quad, row as f32 * 20.0));
            items.push(item(Kind::Text, row as f32 * 20.0));
        }
        assign_stages(&mut items);
        assert!(items.iter().all(|i| i.stage == 0));
        assert!(items[..5].iter().all(|i| i.kind == Kind::Quad));
        assert!(items[5..].iter().all(|i| i.kind == Kind::Text));
        // Within a kind the list order stays.
        let xs: Vec<f32> = items[..5].iter().map(|i| i.bounds.x).collect();
        assert_eq!(xs, vec![0.0, 20.0, 40.0, 60.0, 80.0]);
    }

    #[test]
    fn images_go_between_quads_and_text() {
        let mut items = vec![item(Kind::Text, 0.0), item(Kind::Image, 0.0), item(Kind::Quad, 0.0)];
        assign_stages(&mut items);
        assert_eq!(order(&items), vec![(0, Kind::Text, 0.0), (1, Kind::Image, 0.0), (2, Kind::Quad, 0.0)]);
    }
}
