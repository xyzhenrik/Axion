//! The glass lab: renders the reference scenes headless to PNG and times the glass passes.
//!
//! ```text
//! cargo run -p axion-liquid --release --example glass_lab -- [options]
//!   --out=DIR          where the PNGs go (default target/glass-lab)
//!   --only=TEXT        only scenes whose name contains TEXT
//!   --list             print the scene names and exit
//!   --zoom=X,Y,W,H,K   also write NAME_zoom.png: that pixel region, enlarged K times (nearest)
//!   --sheet=FILE       also tile the rendered scenes into one contact sheet (3 per row)
//!   --compare=DIR      with --sheet: put DIR/NAME.png (a earlier run) left of each new picture, 2 per row
//!   --bench            GPU time per scene at 2560 x 1440 (median of 60 frames, ms) instead of PNGs
//!   --bench-frames=N   frames per bench measurement
//! AXION_GPU=high|low|<adapter name>   picks the graphics card (low = the integrated GPU budget case)
//! ```
//!
//! Bench columns: `still` is a frame whose content did not change (the cached blur pyramid is
//! reused: only the glass pass runs), `changed` rebuilds the pyramid too, `pyramid` is their
//! difference. The renderer records everything into one encoder, so passes are separated by
//! scene design and these two modes, not by timestamps inside it.
//!
//! Goldens: `AXION_GOLDEN_UPDATE=1 cargo test -p axion-liquid --test golden -- --test-threads 1`.

#[path = "../tests/lab/mod.rs"]
mod lab;

use std::path::PathBuf;

use axion_liquid::{Color, Frame, Glass, Material, Rect, Renderer, Scene, Shape};
use lab::{Backdrop, Gpu, Picture};

fn main() {
    let mut out = PathBuf::from("target/glass-lab");
    let (mut only, mut zoom, mut sheet, mut compare) = (String::new(), None, None, None::<PathBuf>);
    let (mut list, mut bench, mut frames) = (false, false, 60usize);
    for arg in std::env::args().skip(1) {
        if let Some(v) = arg.strip_prefix("--out=") {
            out = v.into();
        } else if let Some(v) = arg.strip_prefix("--only=") {
            only = v.into();
        } else if let Some(v) = arg.strip_prefix("--zoom=") {
            let n: Vec<u32> = v.split(',').filter_map(|p| p.parse().ok()).collect();
            if n.len() == 5 {
                zoom = Some((n[0], n[1], n[2], n[3], n[4]));
            }
        } else if let Some(v) = arg.strip_prefix("--sheet=") {
            sheet = Some(PathBuf::from(v));
        } else if let Some(v) = arg.strip_prefix("--compare=") {
            compare = Some(PathBuf::from(v));
        } else if let Some(v) = arg.strip_prefix("--bench-frames=") {
            frames = v.parse().unwrap_or(frames);
        } else if arg == "--list" {
            list = true;
        } else if arg == "--bench" {
            bench = true;
        } else {
            eprintln!("unknown option {arg}; see the header of examples/glass_lab.rs");
            std::process::exit(2);
        }
    }
    let cases: Vec<_> = lab::cases().into_iter().filter(|c| c.name.contains(&only)).collect();
    if list {
        cases.iter().for_each(|c| println!("{}", c.name));
        return;
    }
    let Some(gpu) = Gpu::new() else {
        eprintln!("no GPU adapter");
        std::process::exit(1);
    };
    println!("adapter: {}", gpu.name());
    if bench {
        bench_all(&gpu, frames);
        return;
    }
    let mut pictures = Vec::new();
    for case in &cases {
        let Some(picture) = lab::render(&gpu, case) else { continue };
        picture.save(&out.join(format!("{}.png", case.name)));
        if let Some((x, y, w, h, k)) = zoom {
            zoomed(&picture, (x, y, w, h), k).save(&out.join(format!("{}_zoom.png", case.name)));
        }
        println!("{}", case.name);
        if let Some(dir) = &compare {
            let before = Picture::load(&dir.join(format!("{}.png", case.name)));
            pictures.push(before.unwrap_or_else(|| Picture {
                width: picture.width,
                height: picture.height,
                rgba: vec![24; picture.rgba.len()],
            }));
        }
        pictures.push(picture);
    }
    if let Some(path) = sheet {
        contact_sheet(&pictures, if compare.is_some() { 2 } else { 3 }).save(&path);
    }
}

/// The pixel region `(x, y, w, h)` of `p`, enlarged `k` times without smoothing.
fn zoomed(p: &Picture, (x, y, w, h): (u32, u32, u32, u32), k: u32) -> Picture {
    let (w, h) = (w.min(p.width.saturating_sub(x)), h.min(p.height.saturating_sub(y)));
    let mut rgba = Vec::with_capacity((4 * w * h * k * k) as usize);
    for oy in 0..h * k {
        for ox in 0..w * k {
            let i = (4 * ((y + oy / k) * p.width + x + ox / k)) as usize;
            rgba.extend_from_slice(&p.rgba[i..i + 4]);
        }
    }
    Picture { width: w * k, height: h * k, rgba }
}

fn contact_sheet(pictures: &[Picture], cols: u32) -> Picture {
    let Some(first) = pictures.first() else { return Picture { width: 1, height: 1, rgba: vec![0; 4] } };
    let gap = 4u32;
    let rows = (pictures.len() as u32).div_ceil(cols);
    let (w, h) = (cols * (first.width + gap), rows * (first.height + gap));
    let mut rgba = vec![24u8; (4 * w * h) as usize];
    for (n, p) in pictures.iter().enumerate() {
        let (ox, oy) = ((n as u32 % cols) * (first.width + gap), (n as u32 / cols) * (first.height + gap));
        for y in 0..p.height {
            let (src, dst) = ((4 * y * p.width) as usize, (4 * ((oy + y) * w + ox)) as usize);
            rgba[dst..dst + (4 * p.width) as usize]
                .copy_from_slice(&p.rgba[src..src + (4 * p.width) as usize]);
        }
    }
    Picture { width: w, height: h, rgba }
}

// ------------------------------------------------------------------------------ bench

const BENCH: (u32, u32) = (2560, 1440);

fn button(x: f32, y: f32) -> Glass {
    Glass::new(Rect::new(x, y, 44.0, 44.0)).interactive()
}

/// Typical browser frames at 1440p, 1 px per point.
fn bench_scenes() -> Vec<(&'static str, Scene)> {
    let mut all = Vec::new();
    let mut scene = |name, build: &dyn Fn(&mut Scene)| {
        let mut s = Scene::new();
        build(&mut s);
        lab::settle(&mut s);
        all.push((name, s));
    };
    scene("one capsule", &|s| {
        s.add(Glass::new(Rect::new(1200.0, 700.0, 160.0, 44.0)));
    });
    scene("toolbar: 8 buttons, one container", &|s| {
        let c = s.add_container(16.0, 0);
        for i in 0..8 {
            s.add(button(300.0 + i as f32 * 70.0, 12.0).container(c));
        }
    });
    scene("merging pair (neck)", &|s| {
        let c = s.add_container(24.0, 0);
        s.add(Glass::new(Rect::new(1180.0, 700.0, 56.0, 56.0)).container(c));
        s.add(Glass::new(Rect::new(1244.0, 700.0, 56.0, 56.0)).container(c));
    });
    scene("40 separate buttons", &|s| {
        for i in 0..40 {
            s.add(button(20.0 + (i % 20) as f32 * 120.0, 300.0 + (i / 20) as f32 * 120.0));
        }
    });
    scene("large panel 900 x 700", &|s| {
        s.add(Glass::new(Rect::new(830.0, 360.0, 900.0, 700.0)).shape(Shape::Rounded(30.0)));
    });
    scene("sidebar + bar + buttons", &|s| {
        s.add(Glass::new(Rect::new(8.0, 8.0, 300.0, 1424.0)).shape(Shape::Rounded(30.0)));
        s.add(Glass::new(Rect::new(330.0, 8.0, 1200.0, 52.0)));
        for i in 0..6 {
            s.add(button(1560.0 + i as f32 * 60.0, 12.0));
        }
    });
    scene("glass on glass: panel + 12 buttons above", &|s| {
        s.add(Glass::new(Rect::new(830.0, 360.0, 900.0, 700.0)).shape(Shape::Rounded(30.0)));
        for i in 0..12 {
            s.add(
                Glass::new(Rect::new(
                    860.0 + (i % 6) as f32 * 140.0,
                    400.0 + (i / 6) as f32 * 80.0,
                    120.0,
                    44.0,
                ))
                .material(Material::clear())
                .z(1),
            );
        }
    });
    scene("tinted + clear + regular row", &|s| {
        for (i, m) in
            [Material::regular(), Material::clear(), Material::tinted(Color::BLUE)].into_iter().enumerate()
        {
            s.add(Glass::new(Rect::new(900.0 + i as f32 * 100.0, 700.0, 80.0, 80.0)).material(m));
        }
    });
    all
}

fn bench_all(gpu: &Gpu, frames: usize) {
    let backdrop = Backdrop::Photo.rgba(BENCH.0, BENCH.1, 1.0);
    let content = gpu.content(BENCH, &backdrop);
    let target = gpu.target(BENCH);
    let (content_view, target_view) =
        (content.create_view(&Default::default()), target.create_view(&Default::default()));
    let timed = gpu.device.features().contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);
    println!(
        "{} x {} px, scale 1, {} frames each, {} timing\n",
        BENCH.0,
        BENCH.1,
        frames,
        if timed { "GPU timestamp" } else { "wall clock" }
    );
    println!("{:<44} {:>9} {:>9} {:>9}", "scene (ms)", "still", "changed", "pyramid");
    let queries = gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
        label: None,
        ty: wgpu::QueryType::Timestamp,
        count: 2,
    });
    let resolve = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let period = f64::from(gpu.queue.get_timestamp_period());
    for (name, scene) in bench_scenes() {
        let mut renderer = Renderer::new(&gpu.device, lab::FORMAT);
        let mut measure = |changed: bool| -> f64 {
            let mut samples = Vec::new();
            for i in 0..frames + 8 {
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                if timed {
                    encoder.write_timestamp(&queries, 0);
                }
                renderer.render(
                    &gpu.device,
                    &gpu.queue,
                    &mut encoder,
                    &Frame {
                        content: &content_view,
                        target: &target_view,
                        size: BENCH,
                        scale: 1.0,
                        content_changed: changed,
                    },
                    &scene,
                );
                let started = std::time::Instant::now();
                if timed {
                    encoder.write_timestamp(&queries, 1);
                    encoder.resolve_query_set(&queries, 0..2, &resolve, 0);
                    encoder.copy_buffer_to_buffer(&resolve, 0, &readback, 0, 16);
                }
                gpu.queue.submit([encoder.finish()]);
                let ms = if timed {
                    readback.map_async(wgpu::MapMode::Read, .., |r| r.expect("map"));
                    gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok();
                    let ticks: Vec<u64> = {
                        let mapped = readback.get_mapped_range(..).expect("mapped");
                        mapped.as_chunks::<8>().0.iter().map(|c| u64::from_le_bytes(*c)).collect()
                    };
                    readback.unmap();
                    (ticks[1].saturating_sub(ticks[0])) as f64 * period / 1.0e6
                } else {
                    gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok();
                    started.elapsed().as_secs_f64() * 1e3
                };
                if i >= 8 {
                    samples.push(ms);
                }
            }
            samples.sort_by(f64::total_cmp);
            samples[samples.len() / 2]
        };
        // Warm the pyramid once so `still` really reuses it.
        measure(true);
        let still = measure(false);
        let changed = measure(true);
        println!("{name:<44} {still:>9.3} {changed:>9.3} {:>9.3}", changed - still);
    }
}
