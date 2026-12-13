//! The glass lab: procedural backdrops, reference scenes and a headless renderer. Shared by the
//! `glass-lab` example (PNGs, contact sheet, bench) and the GPU tests.
//!
//! Everything is deterministic: backdrops are pure functions of the pixel position. Pick the GPU
//! with `AXION_GPU=high|low|<part of the adapter name>`.
#![allow(dead_code)] // each user takes a different part

use axion_glass::{
    Accessibility, Appearance, Arrow, ArrowEdge, ContainerId, Dirty, Face, Glass, GlassContainer,
    GlassParams, GlassScene, GlassShape, GlassTokens, LevelId, Morph, Rect, Style, TIMER_FEATURES, Target,
    Variant,
};

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Lab frames are laid out in points and drawn at 2 px per point.
pub const SCALE: f32 = 2.0;
pub const W_PT: f32 = 480.0;
pub const H_PT: f32 = 300.0;

// ------------------------------------------------------------------------------ GPU

pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// The adapter `AXION_GPU` asks for (`high` = discrete, `low` = integrated, or part of an
    /// adapter name), else wgpu's default. `None` without any adapter.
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
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: adapter.features() & TIMER_FEATURES,
            ..Default::default()
        }))
        .ok()?;
        Some(Self { adapter, device, queue })
    }

    pub fn name(&self) -> String {
        let info = self.adapter.get_info();
        format!("{} ({:?})", info.name, info.backend)
    }

    /// A frame target holding `rgba` (sRGB, `size.0 * size.1 * 4` bytes).
    pub fn frame(&self, size: (u32, u32), rgba: &[u8]) -> wgpu::Texture {
        self.frame_with(size, rgba, true)
    }

    /// A frame target; `sampleable` adds `TEXTURE_BINDING`.
    pub fn frame_with(&self, size: (u32, u32), rgba: &[u8], sampleable: bool) -> wgpu::Texture {
        let extra =
            if sampleable { wgpu::TextureUsages::TEXTURE_BINDING } else { wgpu::TextureUsages::empty() };
        let t = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lab frame"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | extra,
            view_formats: &[],
        });
        self.upload(&t, rgba);
        t
    }

    pub fn upload(&self, t: &wgpu::Texture, rgba: &[u8]) {
        self.queue.write_texture(
            t.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * t.width()),
                rows_per_image: None,
            },
            t.size(),
        );
    }

    /// Reads `texture` back (rows are padded while copying, not in the result).
    pub fn read(&self, texture: &wgpu::Texture) -> Option<Picture> {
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
        buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let mapped = buffer.get_mapped_range(..).ok()?;
        let mut rgba = Vec::with_capacity((4 * w * h) as usize);
        for y in 0..h {
            let start = (y * row) as usize;
            rgba.extend_from_slice(&mapped[start..start + (4 * w) as usize]);
        }
        Some(Picture { width: w, height: h, rgba })
    }
}

// ------------------------------------------------------------------------------ pictures

/// An sRGB image.
#[derive(Clone)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        image::save_buffer(path, &self.rgba, self.width, self.height, image::ColorType::Rgba8)
            .map_err(|e| e.to_string())
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let i = (4 * (y * self.width + x)) as usize;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]]
    }

    /// Blends `color` (sRGB) over pixel (x, y) with `alpha`, in linear light.
    pub fn blend(&mut self, x: i32, y: i32, color: [f32; 3], alpha: f32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 || alpha <= 0.0 {
            return;
        }
        let i = (4 * (y as u32 * self.width + x as u32)) as usize;
        for (c, channel) in color.iter().enumerate() {
            let under = axion_glass::srgb_to_linear(f32::from(self.rgba[i + c]) / 255.0);
            let over = axion_glass::srgb_to_linear(*channel);
            let v = axion_glass::linear_to_srgb(under + (over - under) * alpha.min(1.0));
            self.rgba[i + c] = (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
}

// ------------------------------------------------------------------------------ backdrops

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// Safari-like window: uniform toolbar (light) over a web page.
    PageLight,
    /// The same in dark mode (dark toolbar, same page).
    PageDark,
    /// A sunset landscape: smooth, colourful, warm and cool.
    Photo,
    /// Pure #FF8D28 (the neutral test).
    Orange,
    /// Text lines and image blocks: busy content.
    Busy,
    /// A near-black page with a bright red/black logo and white text (the popover bug report).
    DarkLogo,
    /// Safari's light-grey chrome (#E9E9EB, the toolbar measured in a Safari 27 light
    /// screenshot) over a white page with a red band.
    GreyChrome,
    /// The start page's red wallpaper: a deep red to orange diagonal with soft light blobs.
    RedWallpaper,
    /// Black and white vertical stripes over a colour ramp, with a grid of thin lines: shows
    /// minification and edge refraction of the thumb lens plainly.
    Stripes,
    /// A blue switch track (capsule [`TRACK_PT`]) on the light window background.
    TrackLight,
    /// The same track on the dark window background.
    TrackDark,
    /// One flat sRGB colour (0xRRGGBB): the colour-transmission scenes.
    Flat(u32),
}

pub const ORANGE: [u8; 3] = [0xFF, 0x8D, 0x28];
/// The switch track of [`Backdrop::TrackLight`] and [`Backdrop::TrackDark`] (pt) and its colours.
pub const TRACK_PT: Rect = Rect { x: 40.0, y: 110.0, w: 200.0, h: 30.0 };
pub const TRACK_BLUE: u32 = 0x0088FF;
pub const TRACK_WINDOW_LIGHT: u32 = 0xF2F2F7;
pub const TRACK_WINDOW_DARK: u32 = 0x1C1C1E;
/// The lenses of the `lens-track-*` cases (pt): in the middle of the track, and at its end
/// (taller than the track, reaching past its end).
pub const LENS_TRACK_MID_PT: Rect = Rect { x: 90.0, y: 107.0, w: 60.0, h: 36.0 };
pub const LENS_TRACK_END_PT: Rect = Rect { x: 185.0, y: 107.0, w: 60.0, h: 36.0 };
const TOOLBAR_PT: f32 = 52.0;

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hex(c: u32) -> [f32; 3] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}

fn hash(x: f32, y: f32) -> f32 {
    let h = (x * 127.1 + y * 311.7).sin() * 43_758.547;
    h - h.floor()
}

fn rounded_inside(x: f32, y: f32, r: Rect, rad: f32) -> f32 {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let qx = (x - cx).abs() - (r.w / 2.0 - rad);
    let qy = (y - cy).abs() - (r.h / 2.0 - rad);
    let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad;
    (0.5 - d * SCALE).clamp(0.0, 1.0)
}

/// A web page (pt coordinates, relative to the page's top left).
fn page(x: f32, y: f32) -> [f32; 3] {
    let mut c = hex(0xFFFFFF);
    // A green hero band with an orange "photo" in the middle (like the Safari press image).
    if y < 120.0 {
        c = hex(0x167347);
        let photo = rounded_inside(x, y, Rect::new(150.0, -10.0, 190.0, 130.0), 0.0);
        let clay = rounded_inside(x, y, Rect::new(205.0, 15.0, 80.0, 70.0), 30.0);
        c = mix3(c, mix3(hex(0xE29A2D), hex(0xC9862A), smooth(0.0, 120.0, y)), photo);
        c = mix3(c, hex(0xB58A73), clay * photo);
    } else {
        // Text: headline and lines of grey "words".
        let line = ((y - 130.0) / 14.0).floor();
        let in_line = (y - 130.0) - line * 14.0;
        let row_len = 180.0 + 200.0 * hash(line, 3.0);
        if (2.0..9.0).contains(&in_line) && x > 24.0 && x < 24.0 + row_len {
            let word = ((x - 24.0) / 7.0).floor();
            if hash(word, line) > 0.18 {
                c = if line < 1.0 { hex(0x1D1D1F) } else { hex(0x6E6E73) };
            }
        }
        // A blue image block at the right.
        let block = rounded_inside(x, y, Rect::new(330.0, 140.0, 130.0, 110.0), 10.0);
        let sky = mix3(hex(0x2D6BD8), hex(0x8CC2F2), smooth(140.0, 250.0, y));
        c = mix3(c, sky, block);
    }
    c
}

fn busy(x: f32, y: f32) -> [f32; 3] {
    let mut c = page(x, y + 120.0);
    let block = rounded_inside(x, y, Rect::new(40.0, 40.0, 120.0, 90.0), 12.0);
    c = mix3(c, mix3(hex(0xFF383C), hex(0xFFCC00), smooth(40.0, 160.0, x)), block);
    let block2 = rounded_inside(x, y, Rect::new(200.0, 170.0, 110.0, 100.0), 12.0);
    mix3(c, mix3(hex(0x34C759), hex(0x00C3D0), smooth(170.0, 270.0, y)), block2)
}

/// A dark page (pt): a red disc logo with a black bar through it, a white headline and grey
/// text lines, under a dark toolbar.
fn dark_logo(x: f32, y: f32) -> [f32; 3] {
    if y < TOOLBAR_PT {
        return hex(0x1E1E20);
    }
    let mut c = hex(0x0B0B0C);
    let (lx, ly) = (240.0, 120.0);
    let d = (x - lx).hypot(y - ly);
    let disc = (0.5 - (d - 46.0) * SCALE).clamp(0.0, 1.0);
    c = mix3(c, hex(0xE3262D), disc);
    let bar = rounded_inside(x, y, Rect::new(lx - 50.0, ly - 9.0, 100.0, 18.0), 3.0);
    c = mix3(c, hex(0x000000), bar * disc);
    // White headline and grey text lines below the logo.
    if (186.0..198.0).contains(&y) && (150.0..330.0).contains(&x) {
        c = hex(0xF5F5F7);
    }
    let line = ((y - 214.0) / 14.0).floor();
    let in_line = (y - 214.0) - line * 14.0;
    if y > 214.0 && (2.0..8.0).contains(&in_line) && x > 40.0 && x < 40.0 + 200.0 + 180.0 * hash(line, 5.0) {
        let word = ((x - 40.0) / 7.0).floor();
        if hash(word, line + 9.0) > 0.2 {
            c = hex(0xA1A1A6);
        }
    }
    c
}

/// The red start-page wallpaper (pt).
fn red_wallpaper(x: f32, y: f32) -> [f32; 3] {
    let t = ((x / W_PT) * 0.6 + (y / H_PT) * 0.4).clamp(0.0, 1.0);
    let mut c = mix3(hex(0xB3121B), hex(0xF0402A), smooth(0.0, 0.7, t));
    c = mix3(c, hex(0xFF8A3D), smooth(0.6, 1.0, t));
    let blob = 1.0 - smooth(20.0, 120.0, (x - 0.3 * W_PT).hypot(y - 0.35 * H_PT));
    let blob2 = 1.0 - smooth(10.0, 90.0, (x - 0.8 * W_PT).hypot(y - 0.8 * H_PT));
    c = mix3(c, hex(0xFF6B5A), 0.5 * blob);
    mix3(c, hex(0x7A0A12), 0.5 * blob2)
}

fn stripes(x: f32, y: f32) -> [f32; 3] {
    let ramp = mix3(hex(0xFF383C), hex(0x0088FF), smooth(0.0, W_PT, x));
    let band = ((x / 6.0).floor() as i32).rem_euclid(2) == 0;
    let mut c = if y < H_PT / 2.0 { if band { hex(0x1D1D1F) } else { hex(0xFFFFFF) } } else { ramp };
    if (y % 12.0) < 1.0 && y >= H_PT / 2.0 {
        c = hex(0xFFFFFF);
    }
    c
}

fn photo(x: f32, y: f32) -> [f32; 3] {
    let (w, h) = (W_PT, H_PT);
    let horizon = 0.6 * h;
    let mut c = if y < horizon {
        let t = y / horizon;
        let sky = mix3(hex(0x1B2F6B), hex(0x7A4C9A), smooth(0.0, 0.55, t));
        mix3(sky, hex(0xF7A14C), smooth(0.45, 1.0, t))
    } else {
        // Water: mirrored sky, darker, with ripples.
        let t = 1.0 - (y - horizon) / (h - horizon);
        let sky = mix3(hex(0x1B2F6B), hex(0xE8904A), t * t);
        let ripple = 0.5 + 0.5 * ((y * 1.7 + (x * 0.05).sin() * 4.0).sin());
        mix3(sky, mix3(sky, hex(0xFFD8A0), 0.35), ripple * t * t * 0.6)
    };
    // Sun with a glow.
    let (sx, sy) = (0.68 * w, 0.4 * h);
    let ds = (x - sx).hypot(y - sy);
    c = mix3(c, hex(0xFFF1C9), (1.0 - smooth(15.0, 17.0, ds)).max(0.0));
    c = mix3(c, hex(0xFFC56E), 0.45 * (1.0 - smooth(17.0, 70.0, ds)) * smooth(15.0, 18.0, ds));
    // Mountains: a far purple ridge and a near dark one.
    let far = horizon - 28.0 - 22.0 * (x * 0.021).sin() - 12.0 * (x * 0.053 + 1.0).sin();
    let near = horizon - 6.0 - 26.0 * (x * 0.013 + 2.0).sin().max(0.0) - 8.0 * (x * 0.07).sin();
    if y > far && y < horizon {
        c = mix3(c, hex(0x5B3F72), 0.85);
    }
    if y > near && y < horizon + 2.0 {
        c = hex(0x261F38);
    }
    let n = (hash(x * 3.1, y * 2.7) - 0.5) * 0.02;
    [c[0] + n, c[1] + n, c[2] + n]
}

impl Backdrop {
    /// sRGB pixels of a `w × h` px frame.
    pub fn rgba(self, w: u32, h: u32) -> Vec<u8> {
        self.rgba_at(w, h, SCALE)
    }

    /// The same at `scale` px per point.
    pub fn rgba_at(self, w: u32, h: u32, scale: f32) -> Vec<u8> {
        let mut out = Vec::with_capacity((4 * w * h) as usize);
        for py in 0..h {
            for px in 0..w {
                let (x, y) = ((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
                let c = match self {
                    Self::PageLight | Self::PageDark => {
                        if y < TOOLBAR_PT {
                            if self == Self::PageLight { hex(0xFFFFFF) } else { hex(0x1E1E20) }
                        } else {
                            page(x, y - TOOLBAR_PT)
                        }
                    }
                    Self::Photo => photo(x * W_PT / (w as f32 / scale), y * H_PT / (h as f32 / scale)),
                    Self::Flat(c) => hex(c),
                    Self::Orange => ORANGE.map(|v| f32::from(v) / 255.0),
                    Self::Busy => busy(x, y),
                    Self::DarkLogo => dark_logo(x, y),
                    Self::GreyChrome => {
                        if y < TOOLBAR_PT {
                            hex(0xE9E9EB)
                        } else if (TOOLBAR_PT + 120.0..TOOLBAR_PT + 160.0).contains(&y) {
                            hex(0xE3262D)
                        } else {
                            hex(0xFFFFFF)
                        }
                    }
                    Self::RedWallpaper => red_wallpaper(x, y),
                    Self::Stripes => stripes(x, y),
                    Self::TrackLight | Self::TrackDark => {
                        let window =
                            if self == Self::TrackLight { TRACK_WINDOW_LIGHT } else { TRACK_WINDOW_DARK };
                        let on = rounded_inside(x, y, TRACK_PT, 0.5 * TRACK_PT.h);
                        mix3(hex(window), hex(TRACK_BLUE), on)
                    }
                };
                out.extend(c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
                out.push(255);
            }
        }
        out
    }
}

// ------------------------------------------------------------------------------ glyphs

/// Content drawn on glass after the glass (stand-ins for icons and text rows).
#[derive(Clone, Debug)]
pub enum Glyph {
    ChevronLeft([f32; 2]),
    ChevronRight([f32; 2]),
    Sidebar([f32; 2]),
    Plus([f32; 2]),
    Tabs([f32; 2]),
    Share([f32; 2]),
    /// A text row stand-in: start, length.
    Row([f32; 2], f32),
    /// Small text in the address field.
    Address([f32; 2], f32),
}

/// A glyph on a container: drawn in the container's label colour, `alpha` = content opacity.
#[derive(Clone, Debug)]
pub struct Ink {
    pub glyph: Glyph,
    pub container: usize,
    pub alpha: f32,
}

fn segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (pa, ba) = ([p[0] - a[0], p[1] - a[1]], [b[0] - a[0], b[1] - a[1]]);
    let h = ((pa[0] * ba[0] + pa[1] * ba[1]) / (ba[0] * ba[0] + ba[1] * ba[1]).max(1e-6)).clamp(0.0, 1.0);
    (pa[0] - ba[0] * h).hypot(pa[1] - ba[1] * h)
}

/// Strokes the segments (pt) into the picture with round caps.
fn stroke(pic: &mut Picture, segments: &[([f32; 2], [f32; 2])], width: f32, color: [f32; 3], alpha: f32) {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (a, b) in segments {
        x0 = x0.min(a[0]).min(b[0]);
        y0 = y0.min(a[1]).min(b[1]);
        x1 = x1.max(a[0]).max(b[0]);
        y1 = y1.max(a[1]).max(b[1]);
    }
    let pad = width;
    for py in ((y0 - pad) * SCALE) as i32..=((y1 + pad) * SCALE) as i32 {
        for px in ((x0 - pad) * SCALE) as i32..=((x1 + pad) * SCALE) as i32 {
            let p = [(px as f32 + 0.5) / SCALE, (py as f32 + 0.5) / SCALE];
            let d = segments.iter().map(|(a, b)| segment_distance(p, *a, *b)).fold(f32::MAX, f32::min);
            let cov = (0.5 - (d - width / 2.0) * SCALE).clamp(0.0, 1.0);
            pic.blend(px, py, color, cov * alpha);
        }
    }
}

pub fn draw_glyph(pic: &mut Picture, glyph: &Glyph, color: [f32; 3], alpha: f32) {
    let w = 1.5;
    let at = |c: [f32; 2], dx: f32, dy: f32| [c[0] + dx, c[1] + dy];
    match glyph {
        Glyph::ChevronLeft(c) => stroke(
            pic,
            &[(at(*c, 2.5, -6.0), at(*c, -3.5, 0.0)), (at(*c, -3.5, 0.0), at(*c, 2.5, 6.0))],
            1.8,
            color,
            alpha,
        ),
        Glyph::ChevronRight(c) => stroke(
            pic,
            &[(at(*c, -2.5, -6.0), at(*c, 3.5, 0.0)), (at(*c, 3.5, 0.0), at(*c, -2.5, 6.0))],
            1.8,
            color,
            alpha,
        ),
        Glyph::Plus(c) => stroke(
            pic,
            &[(at(*c, -7.0, 0.0), at(*c, 7.0, 0.0)), (at(*c, 0.0, -7.0), at(*c, 0.0, 7.0))],
            1.6,
            color,
            alpha,
        ),
        Glyph::Sidebar(c) => {
            let (l, r, t, b) = (-9.0, 9.0, -7.0, 7.0);
            let box_ = [
                (at(*c, l, t), at(*c, r, t)),
                (at(*c, r, t), at(*c, r, b)),
                (at(*c, r, b), at(*c, l, b)),
                (at(*c, l, b), at(*c, l, t)),
                (at(*c, -3.0, t), at(*c, -3.0, b)),
                (at(*c, -7.0, -3.5), at(*c, -5.0, -3.5)),
                (at(*c, -7.0, 0.0), at(*c, -5.0, 0.0)),
            ];
            stroke(pic, &box_, w, color, alpha);
        }
        Glyph::Tabs(c) => {
            let front = [
                (at(*c, -8.0, -3.0), at(*c, 4.0, -3.0)),
                (at(*c, 4.0, -3.0), at(*c, 4.0, 8.0)),
                (at(*c, 4.0, 8.0), at(*c, -8.0, 8.0)),
                (at(*c, -8.0, 8.0), at(*c, -8.0, -3.0)),
                (at(*c, -4.0, -7.0), at(*c, 8.0, -7.0)),
                (at(*c, 8.0, -7.0), at(*c, 8.0, 4.0)),
            ];
            stroke(pic, &front, w, color, alpha);
        }
        Glyph::Share(c) => {
            let s = [
                (at(*c, -4.0, -2.0), at(*c, -7.0, -2.0)),
                (at(*c, -7.0, -2.0), at(*c, -7.0, 9.0)),
                (at(*c, -7.0, 9.0), at(*c, 7.0, 9.0)),
                (at(*c, 7.0, 9.0), at(*c, 7.0, -2.0)),
                (at(*c, 7.0, -2.0), at(*c, 4.0, -2.0)),
                (at(*c, 0.0, -9.0), at(*c, 0.0, 4.0)),
                (at(*c, -3.5, -5.5), at(*c, 0.0, -9.0)),
                (at(*c, 0.0, -9.0), at(*c, 3.5, -5.5)),
            ];
            stroke(pic, &s, w, color, alpha);
        }
        Glyph::Row(start, len) => stroke(pic, &[(*start, at(*start, *len, 0.0))], 6.0, color, alpha * 0.8),
        Glyph::Address(start, len) => {
            stroke(pic, &[(*start, at(*start, *len, 0.0))], 5.0, color, alpha * 0.75)
        }
    }
}

// ------------------------------------------------------------------------------ scenes

/// Shape builders in points.
fn pt(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x * SCALE, y * SCALE, w * SCALE, h * SCALE)
}

pub struct Case {
    pub name: String,
    pub backdrop: Backdrop,
    pub appearance: Appearance,
    pub amount: f32,
    pub access: Accessibility,
    pub tokens: GlassTokens,
    pub scene: GlassScene,
    pub ink: Vec<Ink>,
    /// See `GlassParams::fast_interior`.
    pub fast_interior: bool,
    /// See `GlassParams::coarse_blur`.
    pub coarse_blur: bool,
    /// Give the frame `TEXTURE_BINDING` (the renderer then blurs it directly and copies only the
    /// edge bands); without it the renderer copies the whole region.
    pub sampleable_frame: bool,
    /// Device pixels per point of this case (the frame is `W_PT × H_PT` points).
    pub scale: f32,
}

impl Case {
    fn new(name: impl Into<String>, backdrop: Backdrop, appearance: Appearance) -> Self {
        Self {
            name: name.into(),
            backdrop,
            appearance,
            amount: 0.5,
            access: Accessibility::default(),
            tokens: GlassTokens::default(),
            scene: GlassScene::new(),
            ink: Vec::new(),
            fast_interior: true,
            coarse_blur: true,
            sampleable_frame: true,
            scale: SCALE,
        }
    }

    pub fn params(&self) -> GlassParams {
        let mut params =
            GlassParams::resolve(&self.tokens, self.appearance, self.amount, self.access, self.scale);
        params.fast_interior = self.fast_interior;
        params.coarse_blur = self.coarse_blur;
        params
    }

    fn ink(&mut self, container: usize, glyph: Glyph) {
        self.ink.push(Ink { glyph, container, alpha: 1.0 });
    }
}

/// Safari 27 toolbar: sidebar button, back/forward group, address field, actions group.
fn toolbar(case: &mut Case, y: f32) {
    let s = &mut case.scene;
    let small = |s: &mut GlassScene, id| s.container(GlassContainer::new(id, 0.0).face(Face::Auto));
    let c0 = small(s, 1);
    s.add(GlassShape::capsule(pt(78.0, y, 52.0, 36.0), c0));
    let c1 = small(s, 2);
    s.add(GlassShape::capsule(pt(138.0, y, 76.0, 36.0), c1));
    let c2 = small(s, 3);
    s.add(GlassShape::capsule(pt(222.0, y, 150.0, 36.0), c2));
    let c3 = small(s, 4);
    s.add(GlassShape::capsule(pt(380.0, y, 92.0, 36.0), c3));
    let cy = y + 18.0;
    case.ink(c0, Glyph::Sidebar([96.0, cy]));
    case.ink(c0, Glyph::ChevronRight([117.0, cy]));
    case.ink(c1, Glyph::ChevronLeft([157.0, cy]));
    case.ink(c1, Glyph::ChevronRight([195.0, cy]));
    case.ink(c2, Glyph::Address([262.0, cy], 70.0));
    case.ink(c3, Glyph::Share([398.0, cy]));
    case.ink(c3, Glyph::Plus([426.0, cy]));
    case.ink(c3, Glyph::Tabs([454.0, cy]));
}

fn menu(case: &mut Case, rect: Rect, alpha: f32) {
    let c = case.scene.container(GlassContainer::new(20, 0.0));
    case.scene.add(GlassShape::rounded(rect, 12.0 * SCALE, c));
    let rows = ((rect.h / SCALE - 16.0) / 24.0).floor().max(0.0) as usize;
    for i in 0..rows {
        let y = rect.y / SCALE + 20.0 + 24.0 * i as f32;
        let len = 60.0 + 70.0 * hash(i as f32, 7.0);
        case.ink.push(Ink {
            glyph: Glyph::Row([rect.x / SCALE + 18.0, y], len.min(rect.w / SCALE - 40.0)),
            container: c,
            alpha,
        });
    }
}

/// The backdrops of the `col-*` cases.
pub const COLOUR_BACKDROPS: [(&str, Backdrop); 9] = [
    ("red", Backdrop::RedWallpaper),
    ("orange", Backdrop::Orange),
    ("blue", Backdrop::Flat(0x1E6BE6)),
    ("green", Backdrop::Flat(0x2EAA4A)),
    ("purple", Backdrop::Flat(0x8B4FD0)),
    ("photo", Backdrop::Photo),
    ("white", Backdrop::Flat(0xFFFFFF)),
    ("black", Backdrop::Flat(0x000000)),
    ("grey", Backdrop::Flat(0x808080)),
];

/// Two Auto capsules, a popover (large, rounded) and a menu.
fn colour_scene(case: &mut Case) {
    for (i, y) in [24.0f32, 80.0].into_iter().enumerate() {
        let k = case.scene.container(GlassContainer::new(60 + i as u64, 0.0).face(Face::Auto));
        case.scene.add(GlassShape::capsule(pt(24.0, y, 100.0, 36.0), k));
        case.ink(k, Glyph::ChevronLeft([50.0, y + 18.0]));
        case.ink(k, Glyph::ChevronRight([96.0, y + 18.0]));
    }
    let k = case.scene.container(GlassContainer::new(62, 0.0));
    case.scene.add(GlassShape::rounded(pt(24.0, 150.0, 120.0, 130.0), 14.0 * SCALE, k));
    case.ink(k, Glyph::Row([40.0, 176.0], 70.0));
    case.ink(k, Glyph::Row([40.0, 204.0], 50.0));
    menu(case, pt(170.0, 24.0, 280.0, 250.0), 1.0);
}

/// Apple spring (duration d, bounce b) from 0 to 1, at time t (s): the morph's progress.
pub fn spring(t: f32, d: f32, b: f32) -> f32 {
    let w = std::f32::consts::TAU / d;
    let z = 1.0 - b;
    if z >= 1.0 {
        return 1.0 - (-w * t).exp() * (1.0 + w * t);
    }
    let wd = w * (1.0 - z * z).sqrt();
    1.0 - (-z * w * t).exp() * ((wd * t).cos() + z * w / wd * (wd * t).sin())
}

pub fn cases() -> Vec<Case> {
    let mut all = Vec::new();

    // Capsule groups on a white (and a dark) toolbar.
    for (name, bd, ap) in [
        ("capsules-white", Backdrop::PageLight, Appearance::Light),
        ("capsules-dark", Backdrop::PageDark, Appearance::Dark),
    ] {
        let mut c = Case::new(name, bd, ap);
        toolbar(&mut c, 8.0);
        all.push(c);
    }

    // Sidebar (large glass, never flips) over a photo.
    for (name, ap) in [("sidebar-photo-light", Appearance::Light), ("sidebar-photo-dark", Appearance::Dark)] {
        let mut c = Case::new(name, Backdrop::Photo, ap);
        let k = c.scene.container(GlassContainer::new(30, 0.0));
        c.scene.add(GlassShape::rounded(pt(8.0, 8.0, 180.0, H_PT - 16.0), 16.0 * SCALE, k));
        for i in 0..8 {
            let len = 50.0 + 60.0 * hash(i as f32, 1.0);
            c.ink(k, Glyph::Row([26.0, 44.0 + 26.0 * i as f32], len));
        }
        all.push(c);
    }

    // A menu over pure orange: the neutral test's look.
    for (name, ap) in [("menu-orange-light", Appearance::Light), ("menu-orange-dark", Appearance::Dark)] {
        let mut c = Case::new(name, Backdrop::Orange, ap);
        menu(&mut c, pt(150.0, 30.0, 200.0, 230.0), 1.0);
        // A small Auto capsule too: small glass over orange.
        let k = c.scene.container(GlassContainer::new(21, 0.0).face(Face::Auto));
        c.scene.add(GlassShape::capsule(pt(30.0, 30.0, 90.0, 36.0), k));
        c.ink(k, Glyph::ChevronLeft([55.0, 48.0]));
        c.ink(k, Glyph::ChevronRight([95.0, 48.0]));
        all.push(c);
    }

    // Colour transmission: capsules, a popover and a menu over coloured backdrops, light and dark,
    // at the slider's 0.5 (and 0 and 1 for the `-a0`/`-a1` variants).
    for (name, bd) in COLOUR_BACKDROPS {
        for (ap_name, ap) in [("light", Appearance::Light), ("dark", Appearance::Dark)] {
            for (suffix, amount) in [("", 0.5f32), ("-a0", 0.0), ("-a1", 1.0)] {
                let mut c = Case::new(format!("col-{name}-{ap_name}{suffix}"), bd, ap);
                c.amount = amount;
                colour_scene(&mut c);
                all.push(c);
            }
        }
    }

    // Two drops merging (one container) next to a pair that must not (two containers).
    {
        let mut c = Case::new("merge-drops", Backdrop::Busy, Appearance::Light);
        let k = c.scene.container(GlassContainer::new(40, 24.0 * SCALE));
        c.scene.add(GlassShape::circle(pt(60.0, 100.0, 80.0, 80.0), k));
        c.scene.add(GlassShape::circle(pt(146.0, 112.0, 56.0, 56.0), k));
        let a = c.scene.container(GlassContainer::new(41, 24.0 * SCALE));
        let b = c.scene.container(GlassContainer::new(42, 24.0 * SCALE));
        c.scene.add(GlassShape::circle(pt(270.0, 100.0, 80.0, 80.0), a));
        c.scene.add(GlassShape::circle(pt(356.0, 112.0, 56.0, 56.0), b));
        all.push(c);
    }

    // Press glow: a three-button capsule group (one container, merged), middle one pressed.
    for (name, bd, ap) in [
        ("press-glow-light", Backdrop::PageLight, Appearance::Light),
        ("press-glow-photo-dark", Backdrop::Photo, Appearance::Dark),
    ] {
        let mut c = Case::new(name, bd, ap);
        let k = c.scene.container(GlassContainer::new(50, 0.0).face(Face::Auto));
        c.scene.add(
            GlassShape::capsule(pt(150.0, 8.0, 136.0, 36.0), k).press([218.0 * SCALE, 26.0 * SCALE], 1.0),
        );
        c.ink(k, Glyph::ChevronLeft([172.0, 26.0]));
        c.ink(k, Glyph::Plus([218.0, 26.0]));
        c.ink(k, Glyph::ChevronRight([264.0, 26.0]));
        // And a large pressed panel below.
        let p = c.scene.container(GlassContainer::new(51, 0.0));
        c.scene.add(
            GlassShape::rounded(pt(120.0, 90.0, 240.0, 150.0), 18.0 * SCALE, p)
                .press([200.0 * SCALE, 150.0 * SCALE], 1.0),
        );
        all.push(c);
    }

    // Morph frames: a toolbar button opening a menu (motion.morph_open d 0.48 b 0.10).
    for t in [0.0f32, 0.05, 0.1, 0.2, 0.4, 0.6] {
        let mut c = Case::new(format!("morph-t{t:.2}"), Backdrop::PageLight, Appearance::Light);
        let progress = spring(t, 0.48, 0.10);
        let anchor = pt(380.0, 8.0, 44.0, 36.0);
        let panel = pt(250.0, 52.0, 210.0, 200.0);
        let m = Morph::new(anchor, 18.0 * SCALE, panel, 12.0 * SCALE, 16.0 * SCALE).frame(progress, false);
        let k = c.scene.container(GlassContainer::new(60, m.spacing));
        c.scene.add(GlassShape::capsule(anchor, k));
        c.scene.add(GlassShape::rounded(m.rect, m.radius, k).lensing(m.lensing));
        c.ink(k, Glyph::Plus([402.0, 26.0]));
        let rows = 7;
        for i in 0..rows {
            let y = m.rect.y / SCALE + 20.0 + 24.0 * i as f32;
            if y > m.rect.bottom() / SCALE - 12.0 {
                break;
            }
            let len = (60.0 + 70.0 * hash(i as f32, 7.0)).min(m.rect.w / SCALE - 40.0).max(0.0);
            c.ink.push(Ink {
                glyph: Glyph::Row([m.rect.x / SCALE + 18.0, y], len),
                container: k,
                alpha: m.content_opacity,
            });
        }
        all.push(c);
    }

    // The Liquid Glass amount, accessibility, clear glass over media, and a small-glass flip.
    for (name, amount) in [("amount-0-clear", 0.0f32), ("amount-1-tinted", 1.0)] {
        let mut c = Case::new(name, Backdrop::Photo, Appearance::Light);
        c.amount = amount;
        menu(&mut c, pt(150.0, 30.0, 200.0, 230.0), 1.0);
        all.push(c);
    }
    for (name, rt, ic) in [("reduce-transparency", true, false), ("increase-contrast", false, true)] {
        let mut c = Case::new(name, Backdrop::Photo, Appearance::Dark);
        c.access = Accessibility { reduce_transparency: rt, increase_contrast: ic, show_borders: false };
        menu(&mut c, pt(150.0, 30.0, 200.0, 230.0), 1.0);
        all.push(c);
    }
    {
        let mut c = Case::new("clear-over-media", Backdrop::Photo, Appearance::Dark);
        let k = c.scene.container(GlassContainer::new(70, 8.0 * SCALE));
        for (i, x) in [150.0f32, 210.0, 270.0].iter().enumerate() {
            let shape = GlassShape::circle(pt(*x, 220.0, 50.0, 50.0), k).variant(Variant::Clear);
            c.scene.add(if i == 1 { shape.tint([0.0, 0.533, 1.0], 0.0) } else { shape });
        }
        c.ink(k, Glyph::ChevronLeft([175.0, 245.0]));
        c.ink(k, Glyph::Plus([235.0, 245.0]));
        c.ink(k, Glyph::ChevronRight([295.0, 245.0]));
        all.push(c);
    }
    {
        let mut c = Case::new("tinted-primary", Backdrop::PageLight, Appearance::Light);
        let k = c.scene.container(GlassContainer::new(80, 0.0));
        c.scene.add(GlassShape::capsule(pt(170.0, 110.0, 140.0, 40.0), k).tint([0.0, 0.533, 1.0], 1.0));
        let d = c.scene.container(GlassContainer::new(81, 0.0));
        c.scene.add(GlassShape::capsule(pt(170.0, 200.0, 140.0, 40.0), d).tint([0.0, 0.533, 1.0], 1.0));
        all.push(c);
    }
    {
        // Small glass in light mode over the dark water flips to its dark face; over the bright
        // sky it stays light.
        let mut c = Case::new("small-flip", Backdrop::Photo, Appearance::Light);
        let a = c.scene.container(GlassContainer::new(90, 0.0).face(Face::Auto));
        c.scene.add(GlassShape::capsule(pt(60.0, 250.0, 90.0, 36.0), a));
        c.ink(a, Glyph::ChevronLeft([85.0, 268.0]));
        c.ink(a, Glyph::ChevronRight([125.0, 268.0]));
        let b = c.scene.container(GlassContainer::new(91, 0.0).face(Face::Auto));
        c.scene.add(GlassShape::capsule(pt(300.0, 130.0, 90.0, 36.0), b));
        c.ink(b, Glyph::ChevronLeft([325.0, 148.0]));
        c.ink(b, Glyph::ChevronRight([365.0, 148.0]));
        all.push(c);
    }

    // Edge scenes (the "blur missing at the sides" report): a popover with its arrow over a dark
    // page with a bright logo (dark and light) and over a photo, its anchor capsule in the bar.
    for (name, bd, ap) in [
        ("popover-logo-dark", Backdrop::DarkLogo, Appearance::Dark),
        ("popover-logo-light", Backdrop::DarkLogo, Appearance::Light),
        ("popover-photo", Backdrop::Photo, Appearance::Light),
    ] {
        let mut c = Case::new(name, bd, ap);
        let a = c.scene.container(GlassContainer::new(100, 0.0).face(Face::Auto));
        c.scene.add(GlassShape::capsule(pt(222.0, 8.0, 36.0, 36.0), a));
        c.ink(a, Glyph::Plus([240.0, 26.0]));
        let p = c.scene.container(GlassContainer::new(101, 0.0));
        let arrow = Arrow {
            x: 240.0 * SCALE,
            edge: ArrowEdge::Top,
            width: 20.0 * SCALE,
            height: 10.0 * SCALE,
            tip_radius: 2.5 * SCALE,
            base_radius: 4.0 * SCALE,
        };
        c.scene.add(GlassShape::rounded(pt(150.0, 62.0, 200.0, 150.0), 12.0 * SCALE, p).arrow(arrow));
        for i in 0..5 {
            let len = 60.0 + 70.0 * hash(i as f32, 7.0);
            c.ink(p, Glyph::Row([168.0, 84.0 + 24.0 * i as f32], len));
        }
        all.push(c);
    }
    // Light mode over white, Safari's grey chrome, a photo and the red start-page wallpaper
    // (plus dark over the wallpaper): toolbar capsules, a popover with its arrow and a menu,
    // to compare the light material and its rim (one piece, no band around it).
    for (name, bd, ap) in [
        ("light-white", Backdrop::PageLight, Appearance::Light),
        ("light-grey", Backdrop::GreyChrome, Appearance::Light),
        ("light-photo", Backdrop::Photo, Appearance::Light),
        ("light-red-wallpaper", Backdrop::RedWallpaper, Appearance::Light),
        ("dark-red-wallpaper", Backdrop::RedWallpaper, Appearance::Dark),
    ] {
        let mut c = Case::new(name, bd, ap);
        toolbar(&mut c, 8.0);
        let p = c.scene.container(GlassContainer::new(130, 0.0));
        let arrow = Arrow {
            x: 426.0 * SCALE,
            edge: ArrowEdge::Top,
            width: 20.0 * SCALE,
            height: 10.0 * SCALE,
            tip_radius: 2.5 * SCALE,
            base_radius: 4.0 * SCALE,
        };
        c.scene.add(GlassShape::rounded(pt(300.0, 62.0, 170.0, 130.0), 12.0 * SCALE, p).arrow(arrow));
        for i in 0..4 {
            let len = 50.0 + 60.0 * hash(i as f32, 7.0);
            c.ink(p, Glyph::Row([316.0, 84.0 + 24.0 * i as f32], len));
        }
        menu(&mut c, pt(40.0, 70.0, 200.0, 180.0), 1.0);
        all.push(c);
    }
    {
        // A narrow capsule (an address-field-sized pill) over text.
        let mut c = Case::new("capsule-narrow-text", Backdrop::PageLight, Appearance::Light);
        let k = c.scene.container(GlassContainer::new(110, 0.0).face(Face::Auto));
        c.scene.add(GlassShape::capsule(pt(30.0, 182.0, 150.0, 24.0), k));
        let d = c.scene.container(GlassContainer::new(111, 0.0).face(Face::Auto));
        c.scene.add(GlassShape::capsule(pt(200.0, 186.0, 28.0, 28.0), d));
        all.push(c);
    }
    {
        // A large panel touching the window's left and top edges, over busy content.
        let mut c = Case::new("panel-window-edge", Backdrop::Busy, Appearance::Light);
        let k = c.scene.container(GlassContainer::new(120, 0.0));
        c.scene.add(GlassShape::rounded(pt(0.0, 0.0, 260.0, 200.0), 16.0 * SCALE, k));
        let r = c.scene.container(GlassContainer::new(121, 0.0));
        c.scene.add(GlassShape::rounded(pt(300.0, 60.0, 180.0, 240.0), 16.0 * SCALE, r));
        all.push(c);
    }
    // Thumb lenses (pressed switch knob, slider knob, segmented selection): clear, unblurred,
    // minified, refracting and splitting colour at the rim; `-half` is halfway into the lens.
    for (name, bd, ap) in [
        ("lens-stripes", Backdrop::Stripes, Appearance::Light),
        ("lens-text", Backdrop::PageLight, Appearance::Light),
        ("lens-photo", Backdrop::Photo, Appearance::Dark),
    ] {
        for (suffix, lensing) in [("", 1.0f32), ("-half", 0.5)] {
            let mut c = Case::new(format!("{name}{suffix}"), bd, ap);
            let lens = |s: GlassShape| s.variant(Variant::Lens).lensing(lensing);
            let y = if bd == Backdrop::PageLight { 186.0 } else { 120.0 };
            for (i, (x, w, h)) in [(60.0f32, 46.0f32, 31.0f32), (180.0, 48.0, 34.0), (300.0, 110.0, 36.0)]
                .into_iter()
                .enumerate()
            {
                let k = c.scene.container(GlassContainer::new(130 + i as u64, 0.0));
                c.scene.add(lens(GlassShape::capsule(pt(x, y - 0.5 * h, w, h), k)));
            }
            let k = c.scene.container(GlassContainer::new(135, 0.0));
            c.scene.add(lens(GlassShape::capsule(pt(60.0, 60.0 + y.min(150.0), 80.0, 80.0), k)));
            all.push(c);
        }
    }
    // A held switch knob on its blue track: one lens in the middle of the track, one at its
    // end, taller than the track and past it (the colour and fringe report).
    for (name, bd, ap) in [
        ("lens-track-light", Backdrop::TrackLight, Appearance::Light),
        ("lens-track-dark", Backdrop::TrackDark, Appearance::Dark),
    ] {
        let mut c = Case::new(name, bd, ap);
        for (i, rect) in [LENS_TRACK_MID_PT, LENS_TRACK_END_PT].into_iter().enumerate() {
            let k = c.scene.container(GlassContainer::new(140 + i as u64, 0.0));
            c.scene.add(GlassShape::capsule(pt(rect.x, rect.y, rect.w, rect.h), k).variant(Variant::Lens));
        }
        all.push(c);
    }
    // The bottom-edge report: a menu and popovers (arrow up and arrow down) and a small capsule
    // over a dark page and a photo, at 1, 1.25 and 2 px per point, without ink (the edge only).
    for scale in [1.0f32, 1.25, 2.0] {
        for (name, bd, ap) in [
            ("edge-logo-dark", Backdrop::DarkLogo, Appearance::Dark),
            ("edge-photo-dark", Backdrop::Photo, Appearance::Dark),
            ("edge-photo-light", Backdrop::Photo, Appearance::Light),
        ] {
            let mut c = Case::new(format!("{name}-x{scale}"), bd, ap);
            c.scale = scale;
            let r = |x: f32, y: f32, w: f32, h: f32| Rect::new(x * scale, y * scale, w * scale, h * scale);
            let m = c.scene.container(GlassContainer::new(200, 0.0));
            c.scene.add(GlassShape::rounded(r(20.0, 60.0, 130.0, 200.0), 12.0 * scale, m));
            let arrow = |x: f32, edge| Arrow {
                x: x * scale,
                edge,
                width: 20.0 * scale,
                height: 10.0 * scale,
                tip_radius: 2.5 * scale,
                base_radius: 4.0 * scale,
            };
            let up = c.scene.container(GlassContainer::new(201, 0.0));
            c.scene.add(
                GlassShape::rounded(r(180.0, 40.0, 130.0, 100.0), 12.0 * scale, up)
                    .arrow(arrow(245.0, ArrowEdge::Top)),
            );
            let down = c.scene.container(GlassContainer::new(202, 0.0));
            c.scene.add(
                GlassShape::rounded(r(180.0, 170.0, 130.0, 90.0), 12.0 * scale, down)
                    .arrow(arrow(245.0, ArrowEdge::Bottom)),
            );
            let cap = c.scene.container(GlassContainer::new(203, 0.0).face(Face::Auto));
            c.scene.add(GlassShape::capsule(r(340.0, 120.0, 110.0, 36.0), cap));
            let cap2 = c.scene.container(GlassContainer::new(204, 0.0));
            c.scene.add(GlassShape::capsule(r(340.0, 200.0, 110.0, 36.0), cap2));
            all.push(c);
        }
    }
    all
}

// ------------------------------------------------------------------------------ rendering

pub fn frame_size() -> (u32, u32) {
    frame_size_at(SCALE)
}

pub fn frame_size_at(scale: f32) -> (u32, u32) {
    ((W_PT * scale).round() as u32, (H_PT * scale).round() as u32)
}

/// Renders a case: backdrop, glass level 1, then the ink. Auto containers get a second frame so
/// the luma probe's flip decision is applied (like the browser one frame later).
pub fn render(gpu: &Gpu, glass: &mut Glass, case: &Case, style: Style) -> Option<Picture> {
    let size = frame_size_at(case.scale);
    let backdrop = case.backdrop.rgba_at(size.0, size.1, case.scale);
    let target = gpu.frame_with(size, &backdrop, case.sampleable_frame);
    let view = target.create_view(&Default::default());
    let params = case.params();
    let auto = case.scene.containers.iter().any(|c| c.face == Face::Auto);
    for pass in 0..if auto { 2 } else { 1 } {
        if pass > 0 {
            gpu.upload(&target, &backdrop);
        }
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        glass.draw_level(
            style,
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            Target { texture: &target, view: &view },
            LevelId(1),
            &case.scene,
            &params,
            Dirty::All,
            None,
        );
        gpu.queue.submit([encoder.finish()]);
        glass.after_submit(&gpu.device);
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        glass.after_submit(&gpu.device);
    }
    let mut pic = gpu.read(&target)?;
    for ink in &case.ink {
        let id = case.scene.containers.get(ink.container).map(|c| (c.id, c.face));
        let light = match id {
            Some((id, Face::Auto)) => {
                glass.renderer().and_then(|r| r.flip(id)).unwrap_or(case.appearance == Appearance::Light)
            }
            Some((_, Face::Fixed(f))) => f > 0.5,
            _ => case.appearance == Appearance::Light,
        };
        let color = if light { [0.11, 0.11, 0.12] } else { [0.96, 0.96, 0.97] };
        draw_glyph(&mut pic, &ink.glyph, color, 0.85 * ink.alpha);
    }
    Some(pic)
}

/// Id helper for tests.
pub fn id(n: u64) -> ContainerId {
    ContainerId(n)
}
