//! The glass lab: renders the reference scenes headless to PNG and times the glass passes.
//!
//! ```text
//! cargo run -p axion-glass --release --example glass-lab -- [options]
//!   --scene NAME       render the scene(s) whose name contains NAME (default: all)
//!   --out FILE|DIR     a PNG file for one scene, else a directory (default target/glass-lab)
//!   --sheet FILE       also tile the rendered scenes into one contact sheet (3 per row)
//!   --flat             render with Style::Flat (no glass is drawn, no pipeline is built)
//!   --zoom X,Y,W,H,K   also save <scene>-zoom.png: that px region scaled up K times
//!   --column X,Y0,Y1 / --row Y,X0,X1   print the pixel values along that line
//!   --list             print the scene names
//!   --bench [N]        GPU time (timestamp queries) per scene, N frames (default 240): p50/p99 ms.
//!                      Frames go 128 per submission (steady clocks); the first frame after the
//!                      GPU idled costs more (≈ +0.3 ms on a Radeon 610M) and shows in p99 only
//!                      when N is small.
//!                      AXION_GLASS_STAGES=1 also prints each stage's p50 (backdrop, luma, interior,
//!                      composite = shadows + glass).
//!                      AXION_GLASS_FINE=1 keeps the blur at 1/2 resolution (no coarse blur).
//!   --calibrate        measure the blur pyramid's σ against the requested σ
//! AXION_GPU=high|low|<adapter name>   picks the graphics card (low = the integrated GPU budget case)
//! ```

#[path = "../tests/lab/mod.rs"]
mod lab;

use std::path::PathBuf;

use axion_glass::{
    Accessibility, Appearance, Dirty, Face, Glass, GlassContainer, GlassParams, GlassScene, GlassShape,
    GlassTokens, GpuTimer, LevelId, Rect, ShadowTokens, Style, Target,
};
use lab::{Backdrop, Gpu, Picture};

struct Options {
    scene: String,
    out: Option<PathBuf>,
    sheet: Option<PathBuf>,
    flat: bool,
    list: bool,
    bench: Option<usize>,
    calibrate: bool,
    zoom: Option<[u32; 5]>,
    column: Option<[u32; 3]>,
    row: Option<[u32; 3]>,
}

fn options() -> Result<Options, String> {
    let mut o = Options {
        scene: String::new(),
        out: None,
        sheet: None,
        flat: false,
        list: false,
        bench: None,
        calibrate: false,
        zoom: None,
        column: None,
        row: None,
    };
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--scene" => o.scene = value("--scene")?,
            "--out" => o.out = Some(value("--out")?.into()),
            "--sheet" => o.sheet = Some(value("--sheet")?.into()),
            "--flat" => o.flat = true,
            "--list" => o.list = true,
            "--calibrate" => o.calibrate = true,
            "--column" | "--row" => {
                let v = value("--column/--row")?;
                let n: Vec<u32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                let [a, b, c] = n[..] else { return Err("--column/--row want A,B,C".into()) };
                if arg == "--column" { o.column = Some([a, b, c]) } else { o.row = Some([a, b, c]) }
            }
            "--zoom" => {
                let v = value("--zoom")?;
                let n: Vec<u32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                let [x, y, w, h, k] = n[..] else { return Err("--zoom wants X,Y,W,H,K".into()) };
                o.zoom = Some([x, y, w, h, k.max(1)]);
            }
            "--bench" => {
                let n = args.peek().and_then(|v| v.parse().ok());
                if n.is_some() {
                    args.next();
                }
                o.bench = Some(n.unwrap_or(240));
            }
            other => return Err(format!("unknown option {other}; see the header of examples/glass_lab.rs")),
        }
    }
    Ok(o)
}

fn main() {
    let o = match options() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let cases: Vec<_> = lab::cases().into_iter().filter(|c| c.name.contains(&o.scene)).collect();
    if o.list {
        cases.iter().for_each(|c| println!("{}", c.name));
        return;
    }
    let Some(gpu) = Gpu::new() else {
        eprintln!("no GPU adapter");
        std::process::exit(1);
    };
    println!("adapter: {}", gpu.name());
    if o.calibrate {
        calibrate(&gpu);
        return;
    }
    if let Some(frames) = o.bench {
        bench(&gpu, &cases, frames);
        return;
    }
    let style = if o.flat { Style::Flat } else { Style::Liquid };
    let mut glass = Glass::new();
    let mut pictures = Vec::new();
    for case in &cases {
        let Some(picture) = lab::render(&gpu, &mut glass, case, style) else {
            eprintln!("{}: render failed", case.name);
            continue;
        };
        let path = match &o.out {
            Some(p) if cases.len() == 1 && p.extension().is_some() => p.clone(),
            Some(dir) => dir.join(format!("{}.png", case.name)),
            None => PathBuf::from("target/glass-lab").join(format!("{}.png", case.name)),
        };
        if let Err(e) = picture.save(&path) {
            eprintln!("{}: {e}", path.display());
        }
        println!("{}", path.display());
        // Pixel values along a vertical (x, y0, y1) or horizontal (y, x0, x1) line.
        for (line, vertical) in [(o.column, true), (o.row, false)] {
            let Some([at, from, to]) = line else { continue };
            println!("{} {at}, {from}..{to}:", if vertical { "column x =" } else { "row y =" });
            for i in from..to.min(if vertical { picture.height } else { picture.width }) {
                let px = if vertical { picture.pixel(at, i) } else { picture.pixel(i, at) };
                println!("  {i}: {px:?}");
            }
        }
        if let Some(z) = o.zoom {
            let zoomed = zoom(&picture, z);
            let zpath = path.with_file_name(format!("{}-zoom.png", case.name));
            if let Err(e) = zoomed.save(&zpath) {
                eprintln!("{}: {e}", zpath.display());
            }
        }
        pictures.push((case.name.clone(), picture));
    }
    if o.flat {
        println!("flat: pipeline built = {}", glass.is_built());
    }
    if let Some(path) = o.sheet {
        if let Err(e) = contact_sheet(&pictures, 3).save(&path) {
            eprintln!("{}: {e}", path.display());
        }
        println!("sheet: {}", path.display());
    }
}

/// Crops `[x, y, w, h]` px and scales it up `k` times with nearest-neighbour sampling.
fn zoom(pic: &Picture, [x, y, w, h, k]: [u32; 5]) -> Picture {
    let (w, h) = (w.min(pic.width.saturating_sub(x)), h.min(pic.height.saturating_sub(y)));
    let mut rgba = Vec::with_capacity((4 * w * h * k * k) as usize);
    for oy in 0..h * k {
        for ox in 0..w * k {
            let i = (4 * ((y + oy / k) * pic.width + x + ox / k)) as usize;
            rgba.extend_from_slice(&pic.rgba[i..i + 4]);
        }
    }
    Picture { width: w * k, height: h * k, rgba }
}

/// Tiles the pictures, `cols` per row, each under a caption with its scene name.
fn contact_sheet(pictures: &[(String, Picture)], cols: u32) -> Picture {
    let Some((_, first)) = pictures.first() else { return Picture { width: 1, height: 1, rgba: vec![0; 4] } };
    let (gap, caption) = (12u32, 36u32);
    let (tw, th) = (first.width, first.height + caption);
    let rows = (pictures.len() as u32).div_ceil(cols);
    let (w, h) = (cols * (tw + gap) + gap, rows * (th + gap) + gap);
    let mut rgba = vec![32u8; (4 * w * h) as usize];
    for px in rgba.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    for (n, (name, p)) in pictures.iter().enumerate() {
        let (ox, oy) = (gap + (n as u32 % cols) * (tw + gap), gap + (n as u32 / cols) * (th + gap));
        text(&mut rgba, w, ox + 4, oy + 8, name);
        for y in 0..p.height.min(first.height) {
            let (src, dst) = ((4 * y * p.width) as usize, (4 * ((oy + caption + y) * w + ox)) as usize);
            let len = (4 * p.width.min(first.width)) as usize;
            rgba[dst..dst + len].copy_from_slice(&p.rgba[src..src + len]);
        }
    }
    Picture { width: w, height: h, rgba }
}

/// A 3 × 5 dot font for captions: lower-case letters, digits, '-' and '.'.
fn glyph(c: char) -> [u8; 5] {
    match c {
        'a' => [2, 5, 7, 5, 5],
        'b' => [6, 5, 6, 5, 6],
        'c' => [3, 4, 4, 4, 3],
        'd' => [6, 5, 5, 5, 6],
        'e' => [7, 4, 6, 4, 7],
        'f' => [7, 4, 6, 4, 4],
        'g' => [3, 4, 5, 5, 3],
        'h' => [5, 5, 7, 5, 5],
        'i' => [7, 2, 2, 2, 7],
        'j' => [1, 1, 1, 5, 2],
        'k' => [5, 5, 6, 5, 5],
        'l' => [4, 4, 4, 4, 7],
        'm' => [5, 7, 7, 5, 5],
        'n' => [6, 5, 5, 5, 5],
        'o' => [2, 5, 5, 5, 2],
        'p' => [6, 5, 6, 4, 4],
        'q' => [2, 5, 5, 6, 3],
        'r' => [6, 5, 6, 5, 5],
        's' => [3, 4, 2, 1, 6],
        't' => [7, 2, 2, 2, 2],
        'u' => [5, 5, 5, 5, 7],
        'v' => [5, 5, 5, 5, 2],
        'w' => [5, 5, 7, 7, 5],
        'x' => [5, 5, 2, 5, 5],
        'y' => [5, 5, 2, 2, 2],
        'z' => [7, 1, 2, 4, 7],
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [6, 1, 2, 4, 7],
        '3' => [6, 1, 2, 1, 6],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 6, 1, 6],
        '6' => [3, 4, 6, 5, 2],
        '7' => [7, 1, 2, 2, 2],
        '8' => [2, 5, 2, 5, 2],
        '9' => [2, 5, 3, 1, 6],
        '-' => [0, 0, 7, 0, 0],
        '.' => [0, 0, 0, 0, 2],
        _ => [0; 5],
    }
}

fn text(rgba: &mut [u8], width: u32, x0: u32, y0: u32, s: &str) {
    let dot = 4u32;
    for (i, c) in s.chars().enumerate() {
        for (row, bits) in glyph(c.to_ascii_lowercase()).iter().enumerate() {
            for col in 0..3u32 {
                if bits & (4 >> col) == 0 {
                    continue;
                }
                let (x, y) = (x0 + i as u32 * 4 * dot + col * dot, y0 + row as u32 * dot);
                for dy in 0..dot {
                    for dx in 0..dot {
                        let at = (4 * ((y + dy) * width + x + dx)) as usize;
                        if at + 3 < rgba.len() {
                            rgba[at..at + 3].copy_from_slice(&[225, 225, 228]);
                        }
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------ calibration

/// Tokens that reduce the glass to its blurred backdrop (no tint, rim, lensing or shadow).
fn plain_tokens(sigma_pt: f32) -> GlassTokens {
    let no_shadow = ShadowTokens { offset_y: 0.0, sigma: 1.0, opacity: 0.0 };
    GlassTokens {
        floor_weight_light: [0.0; 3],
        floor_weight_dark: [0.0; 3],
        colour_transmission: 1.0,
        dark_low_chroma: 1.0,
        text_contrast: 1.0,
        blur_sigma: sigma_pt,
        blur_scale: [1.0; 3],
        refraction: 0.0,
        edge_clarity: 0.0,
        rim_light: 0.0,
        rim_dark: 0.0,
        specular: 0.0,
        dark_edge_light: 0.0,
        dark_edge_dark: 0.0,
        shadow_small: no_shadow,
        shadow_large: no_shadow,
        ..GlassTokens::default()
    }
}

fn calibrate(gpu: &Gpu) {
    let size = (1024u32, 256u32);
    let mut rgba = Vec::with_capacity((4 * size.0 * size.1) as usize);
    for _y in 0..size.1 {
        for x in 0..size.0 {
            let v = if x < size.0 / 2 { 0 } else { 255 };
            rgba.extend([v, v, v, 255]);
        }
    }
    let mut glass = Glass::new();
    println!("requested σ px | levels offset | measured σ px");
    for sigma in [2.0f32, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 20.0, 26.0, 32.0, 40.0, 52.0] {
        let target = gpu.frame(size, &rgba);
        let view = target.create_view(&Default::default());
        let params =
            GlassParams::resolve(&plain_tokens(sigma), Appearance::Light, 0.5, Accessibility::default(), 1.0);
        let mut scene = GlassScene::new();
        let k = scene.container(GlassContainer::new(1, 0.0));
        scene.add(GlassShape::rounded(Rect::new(256.0, 64.0, 512.0, 128.0), 0.0, k));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        glass.draw_level(
            Style::Liquid,
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            Target { texture: &target, view: &view },
            LevelId(1),
            &scene,
            &params,
            Dirty::All,
            None,
        );
        gpu.queue.submit([encoder.finish()]);
        let Some(pic) = gpu.read(&target) else { continue };
        let row: Vec<f32> = (256..768)
            .map(|x| axion_glass::srgb_to_linear(f32::from(pic.pixel(x, 128)[0]) / 255.0))
            .collect();
        let cross = |level: f32| {
            row.windows(2)
                .position(|w| w[0] < level && w[1] >= level)
                .map(|i| i as f32 + (level - row[i]) / (row[i + 1] - row[i]).max(1e-6))
        };
        let plan = axion_glass::BlurPlan::for_sigma(sigma);
        if let (Some(a), Some(b)) = (cross(0.1), cross(0.9)) {
            println!("{sigma:>14.1} | {:>6} {:>6.3} | {:>8.2}", plan.levels, plan.offset, (b - a) / 2.563);
        }
    }
}

// ------------------------------------------------------------------------------ bench

/// Browser-sized scenes at 2560 × 1440 (2 px per pt) from plan §8, plus whether the backdrop
/// under them changes every frame (video) or stays (cached).
fn browser_scenes() -> Vec<(&'static str, GlassScene, Dirty<'static>)> {
    let s = 2.0;
    let r = |x: f32, y: f32, w: f32, h: f32| Rect::new(x * s, y * s, w * s, h * s);
    let toolbar = || {
        let mut scene = GlassScene::new();
        for (i, (x, w)) in [(78.0, 52.0), (138.0, 76.0), (420.0, 440.0), (1100.0, 92.0)].iter().enumerate() {
            let k = scene.container(GlassContainer::new(i as u64, 0.0).face(Face::Auto));
            scene.add(GlassShape::capsule(r(*x, 8.0, *w, 36.0), k));
        }
        scene
    };
    let mut menu = GlassScene::new();
    let k = menu.container(GlassContainer::new(10, 0.0));
    menu.add(GlassShape::rounded(r(400.0, 60.0, 600.0, 500.0), 24.0, k));
    let mut sidebar = GlassScene::new();
    let k = sidebar.container(GlassContainer::new(11, 0.0));
    sidebar.add(GlassShape::rounded(r(8.0, 8.0, 300.0, 704.0), 32.0, k));
    vec![
        ("1440p toolbar Glass(1), cached", toolbar(), Dirty::Nothing),
        ("1440p toolbar Glass(1), invalidated", toolbar(), Dirty::All),
        ("1440p menu 600x500pt Glass(2) over video", menu, Dirty::All),
        ("1440p overlay sidebar Glass(2) over video", sidebar, Dirty::All),
    ]
}

/// Frames per submission in the bench.
const BATCH: usize = 128;

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    sorted[((sorted.len() - 1) as f64 * p).round() as usize]
}

#[allow(clippy::too_many_arguments)]
fn measure(
    gpu: &Gpu,
    timer: &mut GpuTimer,
    glass: &mut Glass,
    content: &wgpu::Texture,
    scene: &GlassScene,
    params: &GlassParams,
    dirty: Dirty<'_>,
    frames: usize,
) -> (f64, f64, f64, f64) {
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench frame"),
        size: content.size(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: lab::FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let (mut totals, mut backdrops) = (Vec::new(), Vec::new());
    let mut stages: std::collections::BTreeMap<&str, Vec<f64>> = Default::default();
    // Frames are recorded BATCH at a time into one submission so the GPU stays busy (and clocked
    // up) the way it is in the browser's frame loop, instead of idling between measured frames.
    let warmup = BATCH;
    let mut done = 0;
    let mut first = true;
    while done < frames + warmup {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        timer.reset();
        for _ in 0..BATCH {
            // The compositor's lower layers: a fresh copy of the content every frame.
            encoder.copy_texture_to_texture(content.as_image_copy(), target.as_image_copy(), content.size());
            let dirty = if first { Dirty::All } else { dirty };
            first = false;
            glass.draw_level(
                Style::Liquid,
                &gpu.device,
                &gpu.queue,
                &mut encoder,
                Target { texture: &target, view: &view },
                LevelId(1),
                scene,
                params,
                dirty,
                Some(timer),
            );
        }
        timer.resolve(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        glass.after_submit(&gpu.device);
        let stamps = timer.read(&gpu.device);
        // Deltas labelled "start" span the content copy between frames: not glass time.
        let (mut total, mut backdrop) = (0.0, 0.0);
        let before = done;
        for (label, ms) in stamps {
            if done >= warmup && label != "start" {
                stages.entry(label).or_default().push(ms);
            }
            match label {
                "backdrop" => {
                    backdrop = ms;
                    total += ms;
                }
                // The luma probe and the half-resolution interior pass are glass time too.
                "luma" | "interior" => total += ms,
                "composite" => {
                    total += ms;
                    if done >= warmup {
                        totals.push(total);
                        backdrops.push(backdrop);
                    }
                    done += 1;
                    (total, backdrop) = (0.0, 0.0);
                }
                _ => {}
            }
        }
        if done == before {
            break;
        }
    }
    totals.sort_by(f64::total_cmp);
    backdrops.sort_by(f64::total_cmp);
    if std::env::var_os("AXION_GLASS_STAGES").is_some() {
        for (label, mut v) in stages {
            v.sort_by(f64::total_cmp);
            eprintln!("    stage {label:<10} p50 {:.3} ms", percentile(&v, 0.5));
        }
    }
    (
        percentile(&totals, 0.5),
        percentile(&totals, 0.99),
        percentile(&backdrops, 0.5),
        percentile(&backdrops, 0.99),
    )
}

fn bench(gpu: &Gpu, cases: &[lab::Case], frames: usize) {
    let Some(mut timer) = GpuTimer::new(&gpu.device, &gpu.queue, 5 * BATCH as u32 + 1) else {
        eprintln!("this adapter has no timestamp queries inside encoders");
        return;
    };
    let mut glass = Glass::new();
    println!("{:<46} {:>9} {:>9} {:>12} {:>12}", "scene", "p50 ms", "p99 ms", "backdrop p50", "backdrop p99");
    let size = (2560u32, 1440u32);
    let content = gpu.frame(size, &Backdrop::Photo.rgba(size.0, size.1));
    let mut params =
        GlassParams::resolve(&GlassTokens::default(), Appearance::Light, 0.5, Accessibility::default(), 2.0);
    // AXION_GLASS_FINE=1: the blur kept at 1/2 resolution everywhere (to compare).
    params.coarse_blur = std::env::var_os("AXION_GLASS_FINE").is_none();
    for (name, scene, dirty) in browser_scenes() {
        let (p50, p99, b50, b99) =
            measure(gpu, &mut timer, &mut glass, &content, &scene, &params, dirty, frames);
        println!("{name:<46} {p50:>9.3} {p99:>9.3} {b50:>12.3} {b99:>12.3}");
    }
    let lab_size = lab::frame_size();
    for case in cases {
        let content = gpu.frame(lab_size, &case.backdrop.rgba(lab_size.0, lab_size.1));
        let params = case.params();
        for (tag, dirty) in [("cached", Dirty::Nothing), ("invalidated", Dirty::All)] {
            let (p50, p99, b50, b99) =
                measure(gpu, &mut timer, &mut glass, &content, &case.scene, &params, dirty, frames / 2);
            println!(
                "{:<46} {p50:>9.3} {p99:>9.3} {b50:>12.3} {b99:>12.3}",
                format!("lab {} ({tag})", case.name)
            );
        }
    }
}
