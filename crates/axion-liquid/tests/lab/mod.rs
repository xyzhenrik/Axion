//! The glass lab: reference scenes, procedural backdrops and a headless renderer. Shared by the
//! `glass_lab` example (PNG output, benches) and the golden-image tests (`tests/golden.rs`).
//!
//! Everything is deterministic: backdrops are pure functions of the pixel position, scenes are
//! built from fixed numbers and settled before drawing. Pick the GPU with `AXION_GPU=high|low|<name>`.
#![allow(dead_code)] // each user takes a different part

use axion_liquid::{Color, Frame, Glass, GlassId, Material, Rect, Renderer, Scene, Shape, Vec2};

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Size of a reference frame in pixels (a multiple of 64 so rows need no padding) ...
pub const WIDTH: u32 = 512;
pub const HEIGHT: u32 = 320;
/// ... drawn at 2 pixels per point: the scenes below are laid out in a 256 x 160 pt frame.
pub const SCALE: f32 = 2.0;

// ------------------------------------------------------------------------------ GPU

pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// The adapter `AXION_GPU` asks for (`high` = discrete, `low` = integrated, or part of an
    /// adapter name), else wgpu's default. `None` when the machine has no adapter.
    pub fn new() -> Option<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let choice = std::env::var("AXION_GPU").unwrap_or_default().to_lowercase();
        let adapter = if choice.is_empty() {
            None
        } else {
            let listed = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
            listed.into_iter().find(|a| {
                let info = a.get_info();
                match choice.as_str() {
                    "high" => info.device_type == wgpu::DeviceType::DiscreteGpu,
                    "low" => info.device_type == wgpu::DeviceType::IntegratedGpu,
                    name => info.name.to_lowercase().contains(name),
                }
            })
        };
        let adapter = match adapter {
            Some(a) => a,
            None => {
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?
            }
        };
        let wanted = wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: adapter.features() & wanted,
            ..Default::default()
        }))
        .ok()?;
        Some(Self { adapter, device, queue })
    }

    pub fn name(&self) -> String {
        self.adapter.get_info().name
    }

    pub fn texture(&self, size: (u32, u32), usage: wgpu::TextureUsages) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage,
            view_formats: &[],
        })
    }

    /// A content texture holding `rgba` (`size.0 * size.1 * 4` bytes, sRGB).
    pub fn content(&self, size: (u32, u32), rgba: &[u8]) -> wgpu::Texture {
        let t = self.texture(size, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        self.queue.write_texture(
            t.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * size.0), rows_per_image: None },
            t.size(),
        );
        t
    }

    pub fn target(&self, size: (u32, u32)) -> wgpu::Texture {
        self.texture(size, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC)
    }

    /// Reads `texture` back (rows are padded to 256 bytes while copying, not in the result).
    pub fn read(&self, texture: &wgpu::Texture) -> Option<Vec<u8>> {
        let (w, h) = (texture.width(), texture.height());
        let row = (4 * w).next_multiple_of(256);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * h),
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
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |r| r.expect("map"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let mapped = buffer.get_mapped_range(..).ok()?;
        let mut out = Vec::with_capacity((4 * w * h) as usize);
        for y in 0..h {
            let start = (y * row) as usize;
            out.extend_from_slice(&mapped[start..start + (4 * w) as usize]);
        }
        Some(out)
    }
}

/// An image read back from the GPU.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn save(&self, path: &std::path::Path) {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).expect("create output directory");
        }
        image::save_buffer(path, &self.rgba, self.width, self.height, image::ColorType::Rgba8)
            .expect("write png");
    }

    pub fn load(path: &std::path::Path) -> Option<Self> {
        let img = image::open(path).ok()?.to_rgba8();
        Some(Self { width: img.width(), height: img.height(), rgba: img.into_raw() })
    }
}

/// How far two pictures of the same size are apart.
#[derive(Debug)]
pub struct Distance {
    /// Mean absolute difference per channel, 0..=255.
    pub mean: f32,
    /// Largest difference in any channel.
    pub max: u8,
    /// Fraction of pixels with a channel off by more than `PIXEL_TOLERANCE`.
    pub off: f32,
}

/// A pixel counts as different from this many levels (one channel). GPUs round transcendental
/// functions differently, so two adapters differ by a few levels along steep edges.
pub const PIXEL_TOLERANCE: u8 = 12;
/// The golden test fails past these.
pub const MAX_MEAN: f32 = 0.6;
pub const MAX_OFF: f32 = 0.004;

pub fn distance(a: &Picture, b: &Picture) -> Distance {
    let (mut sum, mut max, mut off) = (0u64, 0u8, 0usize);
    for (pa, pb) in a.rgba.as_chunks::<4>().0.iter().zip(b.rgba.as_chunks::<4>().0) {
        let worst = pa.iter().zip(pb).take(3).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
        sum += pa.iter().zip(pb).take(3).map(|(x, y)| u64::from(x.abs_diff(*y))).sum::<u64>();
        max = max.max(worst);
        off += usize::from(worst > PIXEL_TOLERANCE);
    }
    let pixels = (a.rgba.len() / 4).max(1);
    Distance { mean: sum as f32 / (3 * pixels) as f32, max, off: off as f32 / pixels as f32 }
}

// ------------------------------------------------------------------------------ backdrops

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// A white page with grey text lines and a couple of image blocks (GitHub in light mode).
    Light,
    /// Near-black page with lighter text lines.
    Dark,
    /// High-frequency, saturated: coloured checkerboard, diagonal stripes, black and white text bars.
    Busy,
    /// Smooth and colourful like a wallpaper photo: sky gradient, sun, hills, bokeh discs.
    Photo,
}

impl Backdrop {
    pub const ALL: [Backdrop; 4] = [Self::Light, Self::Dark, Self::Busy, Self::Photo];

    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Busy => "busy",
            Self::Photo => "photo",
        }
    }

    pub fn is_dark(self) -> bool {
        self == Self::Dark
    }

    /// `width x height` sRGB RGBA pixels. Lengths in the formulas are in points (`scale` px each),
    /// so the same backdrop looks the same at any resolution.
    pub fn rgba(self, width: u32, height: u32, scale: f32) -> Vec<u8> {
        let mut out = Vec::with_capacity((4 * width * height) as usize);
        for py in 0..height {
            for px in 0..width {
                let (x, y) = ((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
                let c = match self {
                    Self::Light => {
                        page(x, y, [250.0, 250.0, 252.0], [62.0, 66.0, 74.0], [214.0, 224.0, 240.0])
                    }
                    Self::Dark => page(x, y, [12.0, 13.0, 18.0], [168.0, 172.0, 182.0], [34.0, 44.0, 70.0]),
                    Self::Busy => busy(x, y),
                    Self::Photo => photo(x, y, width as f32 / scale, height as f32 / scale),
                };
                out.extend_from_slice(&[
                    c[0].clamp(0.0, 255.0) as u8,
                    c[1].clamp(0.0, 255.0) as u8,
                    c[2].clamp(0.0, 255.0) as u8,
                    255,
                ]);
            }
        }
        out
    }
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Text-like page: a line every 10 pt, each line a run of 4 pt tall bars of varying length.
fn page(x: f32, y: f32, bg: [f32; 3], ink: [f32; 3], block: [f32; 3]) -> [f32; 3] {
    // Two image blocks (a card and an avatar-like square) so the glass has edges to bend.
    if ((150.0..230.0).contains(&x) && (14.0..74.0).contains(&y))
        || ((14.0..44.0).contains(&x) && (110.0..140.0).contains(&y))
    {
        return block;
    }
    let row = (y / 10.0).floor();
    let in_bar = (y - row * 10.0) > 3.0 && (y - row * 10.0) < 7.0;
    let len = 60.0 + ((row * 7.31).sin() * 0.5 + 0.5) * 170.0;
    // Words: gaps every ~22 pt.
    let word = (x % 22.0) < 18.0;
    if in_bar && word && x > 8.0 && x < len { ink } else { bg }
}

fn busy(x: f32, y: f32) -> [f32; 3] {
    let cell = ((x / 14.0).floor() + (y / 14.0).floor()) as i32;
    let hues = [
        [230.0, 60.0, 60.0],
        [250.0, 190.0, 40.0],
        [60.0, 190.0, 90.0],
        [40.0, 120.0, 230.0],
        [170.0, 70.0, 220.0],
    ];
    let mut c = hues[cell.rem_euclid(5) as usize];
    // Diagonal black/white stripes across the middle band.
    if (40.0..120.0).contains(&y) && ((x + y) % 12.0) < 4.0 {
        c = [255.0, 255.0, 255.0];
    } else if (40.0..120.0).contains(&y) && ((x + y) % 12.0) < 6.0 {
        c = [15.0, 15.0, 15.0];
    }
    // Text bars: black and white.
    let row = (y / 9.0).floor();
    if (y - row * 9.0) > 3.0 && (y - row * 9.0) < 6.0 && !(30.0..=130.0).contains(&y) && (x % 17.0) < 13.0 {
        let v = if (row as i32) % 2 == 0 { 8.0 } else { 250.0 };
        c = [v, v, v];
    }
    c
}

fn photo(x: f32, y: f32, w: f32, h: f32) -> [f32; 3] {
    let v = y / h;
    // Sky: deep blue at the top, peach at the horizon.
    let mut c = mix3([28.0, 70.0, 150.0], [250.0, 170.0, 110.0], smooth(0.0, 0.7, v));
    // Sun and its glow.
    let sun = Vec2::new(w * 0.72, h * 0.5);
    let ds = (Vec2::new(x, y) - sun).length();
    c = mix3(c, [255.0, 236.0, 190.0], 0.55 * (-ds * ds / 1800.0).exp());
    c = mix3(c, [255.0, 252.0, 240.0], smooth(15.0, 13.0, ds));
    // Hills: two sine silhouettes, the far one blue, the near one nearly black green.
    let far = h * 0.66 + 10.0 * (x * 0.035).sin() + 6.0 * (x * 0.09 + 1.0).sin();
    let near = h * 0.78 + 12.0 * (x * 0.05 + 2.0).sin();
    if y > far {
        c = mix3(c, [58.0, 76.0, 118.0], smooth(far, far + 1.2, y));
    }
    if y > near {
        c = mix3(c, [14.0, 32.0, 24.0], smooth(near, near + 1.2, y));
    }
    // Bokeh discs: soft saturated spots at fixed places.
    for (cx, cy, r, col) in [
        (0.14, 0.30, 16.0, [255.0, 90.0, 140.0]),
        (0.30, 0.18, 11.0, [120.0, 255.0, 200.0]),
        (0.52, 0.40, 14.0, [255.0, 220.0, 80.0]),
        (0.88, 0.22, 12.0, [180.0, 120.0, 255.0]),
    ] {
        let d = (Vec2::new(x, y) - Vec2::new(w * cx, h * cy)).length();
        c = mix3(c, col, 0.8 * smooth(r, r - 3.0, d));
    }
    c
}

// ------------------------------------------------------------------------------ scenes

/// One reference scene: a backdrop (the colour scheme follows it) and a way to fill the [`Scene`].
pub struct Case {
    pub name: String,
    pub backdrop: Backdrop,
    pub build: Box<dyn Fn(&mut Scene)>,
}

/// Runs the springs to rest.
pub fn settle(scene: &mut Scene) {
    let mut steps = 0;
    while scene.update(1.0 / 120.0) && steps < 4000 {
        steps += 1;
    }
}

fn glass(x: f32, y: f32, w: f32, h: f32) -> Glass {
    Glass::new(Rect::new(x, y, w, h))
}

/// Frame centre in points.
const CX: f32 = 128.0;
const CY: f32 = 80.0;

fn case(name: impl Into<String>, backdrop: Backdrop, build: impl Fn(&mut Scene) + 'static) -> Case {
    Case { name: name.into(), backdrop, build: Box::new(build) }
}

/// Every reference scene, in a fixed order.
pub fn cases() -> Vec<Case> {
    let mut all = Vec::new();
    for bd in Backdrop::ALL {
        let b = bd.name();
        // Single regular capsule (a toolbar button / pill).
        all.push(case(format!("capsule_{b}"), bd, |s| {
            s.add(glass(CX - 60.0, CY - 22.0, 120.0, 44.0));
        }));
        // Squircle card (a menu / panel).
        all.push(case(format!("card_{b}"), bd, |s| {
            s.add(glass(CX - 90.0, CY - 50.0, 180.0, 100.0).shape(Shape::Rounded(28.0)));
        }));
    }
    // Clear glass over the busy and photo backdrops: where refraction shows most.
    for bd in [Backdrop::Busy, Backdrop::Photo] {
        all.push(case(format!("capsule_clear_{}", bd.name()), bd, |s| {
            s.add(glass(CX - 60.0, CY - 22.0, 120.0, 44.0).material(Material::clear()));
        }));
        all.push(case(format!("circle_clear_{}", bd.name()), bd, |s| {
            s.add(glass(CX - 40.0, CY - 40.0, 80.0, 80.0).material(Material::clear()));
        }));
    }
    // Unfrosted clear glass: nothing hides the optics, so the edge refraction and dispersion show.
    for bd in [Backdrop::Busy, Backdrop::Photo] {
        all.push(case(format!("edge_refraction_{}", bd.name()), bd, |s| {
            let m = Material { frost: 0.0, ..Material::clear() };
            s.add(glass(CX - 40.0, CY - 40.0, 80.0, 80.0).material(m));
        }));
    }
    // The light from the right (90 degrees clockwise from the top).
    all.push(case("light_angle_90_photo", Backdrop::Photo, |s| {
        s.set_light_angle(90.0);
        s.add(glass(CX - 40.0, CY - 40.0, 80.0, 80.0).material(Material::clear()));
    }));
    // Two circles merging at several distances (gap between the outlines, in points; negative =
    // overlapping). Container spacing 24 pt: joined under 12, bent in between.
    for (tag, gap) in [("overlap", -12.0), ("g04", 4.0), ("g12", 12.0), ("g20", 20.0), ("g28", 28.0)] {
        all.push(case(format!("merge_{tag}_photo"), Backdrop::Photo, move |s| {
            let c = s.add_container(24.0, 0);
            for x in [CX - 56.0 - gap / 2.0, CX + gap / 2.0] {
                s.add(glass(x, CY - 28.0, 56.0, 56.0).material(Material::clear()).container(c));
            }
        }));
    }
    all.push(case("merge_g04_light", Backdrop::Light, |s| {
        let c = s.add_container(24.0, 0);
        for x in [CX - 58.0, CX + 2.0] {
            s.add(glass(x, CY - 28.0, 56.0, 56.0).container(c));
        }
    }));
    // A pill and a circle fused into one bar: the tinted member keeps its tint across the neck.
    all.push(case("merge_tinted_pair_photo", Backdrop::Photo, |s| {
        let c = s.add_container(24.0, 0);
        s.add(glass(CX - 80.0, CY - 22.0, 90.0, 44.0).container(c));
        s.add(glass(CX + 14.0, CY - 22.0, 44.0, 44.0).material(Material::tinted(Color::BLUE)).container(c));
    }));
    // Glass on glass: a regular panel with two clear buttons, one fully on it, one half over its edge.
    for bd in [Backdrop::Photo, Backdrop::Light] {
        all.push(case(format!("glass_on_glass_{}", bd.name()), bd, |s| {
            s.add(glass(CX - 100.0, CY - 55.0, 200.0, 110.0).shape(Shape::Rounded(30.0)));
            s.add(glass(CX - 80.0, CY - 12.0, 70.0, 36.0).material(Material::clear()).z(1));
            s.add(glass(CX + 40.0, CY - 70.0, 70.0, 36.0).material(Material::clear()).z(1));
        }));
    }
    // Tinted vs clear vs regular, row of four circles.
    for bd in [Backdrop::Light, Backdrop::Dark, Backdrop::Photo] {
        all.push(case(format!("tint_row_{}", bd.name()), bd, |s| {
            let materials = [
                Material::regular(),
                Material::clear(),
                Material::tinted(Color::BLUE),
                Material::tinted(Color::GREEN.with_alpha(0.8)),
            ];
            for (i, m) in materials.into_iter().enumerate() {
                s.add(glass(18.0 + i as f32 * 58.0, CY - 24.0, 48.0, 48.0).material(m));
            }
        }));
    }
    // Pressed button and the lens (the knob) at rest and pressed: swollen, lifted, touch glow.
    all.push(case("pressed_button_photo", Backdrop::Photo, |s| {
        let id: GlassId = s.add(glass(CX - 40.0, CY - 22.0, 80.0, 44.0).interactive());
        s.set_press(id, 1.0);
        s.set_touch(Vec2::new(CX, CY), 40.0, 1.0);
    }));
    for bd in [Backdrop::Photo, Backdrop::Light] {
        all.push(case(format!("lens_pressed_{}", bd.name()), bd, |s| {
            s.add(glass(CX - 36.0, CY - 20.0, 72.0, 40.0).interactive().lens());
            s.pointer_down(Vec2::new(CX, CY));
        }));
        all.push(case(format!("lens_rest_{}", bd.name()), bd, |s| {
            s.add(glass(CX - 36.0, CY - 20.0, 72.0, 40.0).interactive().lens());
        }));
    }
    all
}

/// A fresh renderer's picture of `case`.
pub fn render(gpu: &Gpu, case: &Case) -> Option<Picture> {
    let mut scene = Scene::new();
    scene.appearance.dark = case.backdrop.is_dark();
    (case.build)(&mut scene);
    settle(&mut scene);
    render_scene(gpu, &scene, &case.backdrop.rgba(WIDTH, HEIGHT, SCALE), (WIDTH, HEIGHT), SCALE)
}

pub fn render_scene(
    gpu: &Gpu,
    scene: &Scene,
    backdrop: &[u8],
    size: (u32, u32),
    scale: f32,
) -> Option<Picture> {
    let content = gpu.content(size, backdrop);
    let target = gpu.target(size);
    let mut renderer = Renderer::new(&gpu.device, FORMAT);
    let content_view = content.create_view(&Default::default());
    let target_view = target.create_view(&Default::default());
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer.render(
        &gpu.device,
        &gpu.queue,
        &mut encoder,
        &Frame { content: &content_view, target: &target_view, size, scale, content_changed: true },
        scene,
    );
    gpu.queue.submit([encoder.finish()]);
    gpu.read(&target).map(|rgba| Picture { width: size.0, height: size.1, rgba })
}
