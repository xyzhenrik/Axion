//! The kit gallery: every control on its own page, built headless.
//!
//! ```text
//! cargo run -p axion-kit --example gallery -- --page NAME [--dark] [--flat]
//!     [--reduce-transparency] [--increase-contrast] [--scale 2] [--size 900x600]
//!     [--dump] [--capture out.png] [--bench N]
//! cargo run -p axion-kit --example gallery -- --list
//! ```
//!
//! `--capture` renders headless with `axion-compositor`'s kit compositor (pick the GPU with
//! `AXION_GPU=high|low|<adapter name>`). `--bench N` then draws N more frames, each with every
//! glass backdrop recaptured, and prints p50/p99 GPU times.
//!
//! Adding a page (Phase C): put `pub fn page(ui: &mut Ui<Msg>, state: &mut State)` in its own
//! file next to this one, add `mod that_file;` and one line to [`PAGES`].

mod render;

use std::path::PathBuf;
use std::process::ExitCode;

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::{
    ColorRole, DrawList, FrameInfo, Icon, IconSize, KitTheme, Level, Prim, SharedText, TextEngine, TextRole,
    Ui,
};

/// What gallery pages can send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Msg {
    Clicked(&'static str),
}

/// State the pages bind to (`&mut` bindings write here).
#[derive(Debug, Default)]
pub struct State {
    pub clicks: u32,
}

type Page = fn(&mut Ui<Msg>, &mut State);

/// Name and builder of every page.
const PAGES: &[(&str, Page)] = &[("empty", empty), ("render", render::page)];

/// The shell: a toolbar row of chrome glass over a plain content area.
fn empty(ui: &mut Ui<Msg>, _state: &mut State) {
    ui.row("toolbar", |ui| {
        ui.glass_container("nav", |ui| {
            ui.element("back")
                .width(36.0)
                .height(36.0)
                .capsule()
                .glass(Level::CHROME)
                .bounce()
                .on_click(Msg::Clicked("back"))
                .children(|ui| {
                    ui.icon(Icon::CaretLeft).icon_size(IconSize::Toolbar);
                })
                .justify(axion_kit::Justify::Center)
                .align(axion_kit::Align::Center);
        });
        ui.spacer();
        ui.label("Axion kit").text_role(TextRole::Headline);
        ui.spacer();
    })
    .padding(8.0)
    .gap(8.0);
    ui.column("content", |ui| {
        ui.label("Pages arrive with the controls (Phase C).").secondary();
    })
    .grow(1.0)
    .padding(20.0)
    .fill(ColorRole::ContentBackground);
}

struct Args {
    page: String,
    scheme: Scheme,
    flat: bool,
    reduce_transparency: bool,
    increase_contrast: bool,
    scale: f32,
    size: [f32; 2],
    dump: bool,
    capture: Option<PathBuf>,
    bench: usize,
    list: bool,
}

fn parse() -> Result<Args, String> {
    let mut args = Args {
        page: "empty".into(),
        scheme: Scheme::Light,
        flat: false,
        reduce_transparency: false,
        increase_contrast: false,
        scale: 2.0,
        size: [900.0, 600.0],
        dump: false,
        capture: None,
        bench: 0,
        list: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) => (n.to_owned(), Some(v.to_owned())),
            None => (arg.clone(), None),
        };
        let mut value =
            |what: &str| inline.clone().or_else(|| it.next()).ok_or(format!("{what} needs a value"));
        match name.as_str() {
            "--page" => args.page = value("--page")?,
            "--dark" => args.scheme = Scheme::Dark,
            "--flat" => args.flat = true,
            "--reduce-transparency" => args.reduce_transparency = true,
            "--increase-contrast" => args.increase_contrast = true,
            "--scale" => args.scale = value("--scale")?.parse().map_err(|e| format!("--scale: {e}"))?,
            "--size" => {
                let v = value("--size")?;
                let (w, h) = v.split_once('x').ok_or("--size WxH")?;
                args.size = [w.parse().map_err(|e| format!("{e}"))?, h.parse().map_err(|e| format!("{e}"))?];
            }
            "--dump" => args.dump = true,
            "--capture" => args.capture = Some(value("--capture")?.into()),
            "--bench" => args.bench = value("--bench")?.parse().map_err(|e| format!("--bench: {e}"))?,
            "--list" => args.list = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(args)
}

/// Prints the draw list, one line per layer and prim.
fn dump(list: &DrawList) {
    println!("frame {} size {:?} scale {} style {:?}", list.frame, list.size, list.scale, list.glass_style);
    for layer in list.layers() {
        if layer.is_empty() {
            continue;
        }
        println!(
            "{:?}: {} glass shapes in {} containers",
            layer.level,
            layer.glass.shapes.len(),
            layer.glass.containers.len()
        );
        for prim in &layer.prims {
            match prim {
                Prim::Text { rect, text, .. } => println!("  text {:?} at {rect:?}", list.text(*text)),
                other => println!("  {other:?}"),
            }
        }
    }
}

/// p50 and p99 of `values`.
fn percentiles(values: &mut [f64]) -> (f64, f64) {
    values.sort_by(f64::total_cmp);
    let at = |q: f64| values[((values.len() - 1) as f64 * q).round() as usize];
    (at(0.5), at(0.99))
}

/// Renders the list headless and writes a PNG; then checks that an unchanged list draws no
/// frame, and benches when asked.
fn capture(ui: &Ui<Msg>, text: &SharedText, out: &std::path::Path, bench: usize) -> Result<(), String> {
    let gpu = HeadlessGpu::new().ok_or("no GPU adapter")?;
    eprintln!("gallery: rendering on {}", gpu.name());
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    let list = ui.draw_list();
    let params = glass_params(ui.theme(), list.scale);
    let frame = KitFrame { list, pages: &[], pages_changed: false, glass: Some(&params) };
    compositor.render(frame, &mut text.borrow_mut()).ok_or("the first frame drew nothing")?;
    // Small glass flips light/dark once its backdrop probe is back.
    for _ in 0..8 {
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        if compositor.poll() {
            compositor.render(frame, &mut text.borrow_mut());
        }
    }
    let (w, h, rgba) = compositor.read_back().ok_or("reading the frame back failed")?;
    let picture = image::RgbaImage::from_raw(w, h, rgba).ok_or("bad frame size")?;
    picture.save(out).map_err(|e| format!("writing {}: {e}", out.display()))?;

    // Idle: the same list again must not draw.
    let before = compositor.frames_rendered();
    if compositor.render(frame, &mut text.borrow_mut()).is_some() || compositor.frames_rendered() != before {
        return Err("an unchanged list drew a frame".into());
    }
    eprintln!("gallery: idle frame skipped ({before} frames drawn)");

    if bench > 0 {
        if !compositor.set_timing(true) {
            eprintln!("gallery: this GPU has no timestamp queries; bench skipped");
            return Ok(());
        }
        // Full: everything drawn, every glass backdrop captured and blurred again. Small change:
        // a 200 × 30 pt area in the top left drawn again (the glass is left alone).
        let small = axion_kit::Rect::new(0.0, 0.0, 200.0 * list.scale, 30.0 * list.scale);
        for (mode, invalidate) in [("full frame", true), ("small change", false)] {
            let mut totals = Vec::with_capacity(bench);
            let mut cpu = Vec::with_capacity(bench);
            let mut recaptured = 0;
            let mut last = Vec::new();
            for _ in 0..bench {
                if invalidate {
                    compositor.invalidate();
                } else {
                    compositor.invalidate_rect(small);
                }
                let start = std::time::Instant::now();
                let report = compositor.render(frame, &mut text.borrow_mut());
                cpu.push(start.elapsed().as_secs_f64() * 1e3);
                recaptured += report.map_or(0, |r| r.recaptured);
                last = compositor.take_timings();
                totals.push(last.iter().map(|(_, ms)| ms).sum::<f64>());
            }
            let (p50, p99) = percentiles(&mut totals);
            let (c50, c99) = percentiles(&mut cpu);
            println!(
                "bench {mode}, {bench} frames, {}x{} px on {}: GPU p50 {p50:.3} ms p99 {p99:.3} ms; \
                 CPU (build + encode) p50 {c50:.3} ms p99 {c99:.3} ms",
                list.size[0],
                list.size[1],
                gpu.name()
            );
            let parts: Vec<String> = last.iter().map(|(label, ms)| format!("{label} {ms:.3}")).collect();
            println!("  {recaptured} glass recaptures; last frame: {}", parts.join(", "));
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("gallery: {e}");
            return ExitCode::from(2);
        }
    };
    if args.list {
        for (name, _) in PAGES {
            println!("{name}");
        }
        return ExitCode::SUCCESS;
    }
    let Some(&(_, page)) = PAGES.iter().find(|(name, _)| *name == args.page) else {
        eprintln!("gallery: no page {:?} (try --list)", args.page);
        return ExitCode::from(2);
    };

    let mut config = Config::default();
    if args.flat {
        config.glass.style = GlassStyle::Flat;
    }
    config.preferences.accessibility.reduce_transparency = args.reduce_transparency;
    config.preferences.accessibility.increase_contrast = args.increase_contrast;
    let theme = KitTheme::from_config(&config, args.scheme);
    let text = SharedText::new(TextEngine::new());
    text.borrow_mut().set_theme(&theme);
    let mut ui: Ui<Msg> = Ui::new(theme);
    ui.set_text_measure(Box::new(text.clone()));
    let mut state = State::default();

    // Build until everything has settled (entrance animations), at 120 Hz.
    let mut time = 0.0;
    let mut frames = 0;
    loop {
        let info = FrameInfo { viewport: args.size, scale: args.scale, time };
        ui.frame(info, |ui| page(ui, &mut state));
        for msg in ui.drain_messages() {
            let Msg::Clicked(_) = msg;
            state.clicks += 1;
        }
        frames += 1;
        time += 1.0 / 120.0;
        if !ui.wants_frame(time) || frames >= 600 {
            break;
        }
    }

    let list = ui.draw_list();
    if args.dump {
        dump(list);
    }
    if let Some(out) = &args.capture {
        if let Err(e) = capture(&ui, &text, out, args.bench) {
            eprintln!("gallery: {e}");
            return ExitCode::FAILURE;
        }
        println!("wrote {}", out.display());
    }
    ExitCode::SUCCESS
}
