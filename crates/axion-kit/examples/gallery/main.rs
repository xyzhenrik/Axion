//! The kit gallery: every control on its own page, built headless.
//!
//! ```text
//! cargo run -p axion-kit --example gallery -- --page NAME [--dark] [--flat]
//!     [--reduce-transparency] [--increase-contrast] [--scale 2] [--size 900x600]
//!     [--variant NAME] [--dump] [--capture out.png] [--bench N]
//!     [--capture-sequence DIR [--frames N]]
//! cargo run -p axion-kit --example gallery -- --list
//! ```
//!
//! `AXION_CONFIG_DIR` reads the tokens from that directory's config.toml.
//! `--capture` renders headless with `axion-compositor`'s kit compositor (pick the GPU with
//! `AXION_GPU=high|low|<adapter name>`). `--bench N` then draws N more frames, each with every
//! glass backdrop recaptured, and prints p50/p99 GPU times. `--capture-sequence DIR` writes the
//! first `--frames` frames (120 Hz) as `DIR/frame-NNNN.png`, to measure animations.
//!
//! Every control package has its page file (`page`, `script` and its own `PageState`).

mod buttons;
mod choice;
mod containers;
mod floating;
mod legibility;
mod motion;
mod render;
mod text;
mod values;

use std::path::PathBuf;
use std::process::ExitCode;

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Config, ConfigPaths, GlassStyle, Scheme, load_config};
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
#[allow(dead_code)]
pub struct State {
    pub clicks: u32,
    /// `--variant`: which state a page should show (an open menu, a hovered button).
    pub variant: String,
    pub buttons: buttons::PageState,
    pub values: values::PageState,
    pub choice: choice::PageState,
    pub text: text::PageState,
    pub floating: floating::PageState,
    pub containers: containers::PageState,
    pub motion: motion::PageState,
}

type Build = fn(&mut Ui<Msg>, &mut State);
type Script = fn(&mut Ui<Msg>, &mut State, usize);

fn no_script(_ui: &mut Ui<Msg>, _state: &mut State, _frame: usize) {}

/// Name, builder and script of every page.
const PAGES: &[(&str, Build, Script)] = &[
    ("empty", empty, no_script),
    ("render", render::page, no_script),
    ("legibility", legibility::page, legibility::script),
    ("buttons", buttons::page, buttons::script),
    ("values", values::page, values::script),
    ("choice", choice::page, choice::script),
    ("text", text::page, text::script),
    ("floating", floating::page, floating::script),
    ("containers", containers::page, containers::script),
    ("motion", motion::page, motion::script),
];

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
    variant: String,
    sequence: Option<PathBuf>,
    frames: usize,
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
        variant: String::new(),
        sequence: None,
        frames: 90,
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
            "--variant" => args.variant = value("--variant")?,
            "--capture-sequence" => args.sequence = Some(value("--capture-sequence")?.into()),
            "--frames" => args.frames = value("--frames")?.parse().map_err(|e| format!("--frames: {e}"))?,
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

fn save(compositor: &KitCompositor, out: &std::path::Path) -> Result<(), String> {
    let (w, h, rgba) = compositor.read_back().ok_or("reading the frame back failed")?;
    let picture = image::RgbaImage::from_raw(w, h, rgba).ok_or("bad frame size")?;
    picture.save(out).map_err(|e| format!("writing {}: {e}", out.display()))
}

fn draw(compositor: &mut KitCompositor, ui: &Ui<Msg>, text: &SharedText) {
    let list = ui.draw_list();
    let params = glass_params(ui.theme(), list.scale);
    let frame = KitFrame { list, pages: &[], pages_changed: false, glass: Some(&params) };
    compositor.render(frame, &mut text.borrow_mut());
}

/// A page being run: the `Ui`, its state and the clock.
struct Run {
    ui: Ui<Msg>,
    state: State,
    page: Build,
    script: Script,
    viewport: [f32; 2],
    scale: f32,
    frame: usize,
}

impl Run {
    fn time(&self) -> f32 {
        self.frame as f32 / 120.0
    }

    /// One 120 Hz frame.
    fn step(&mut self) {
        (self.script)(&mut self.ui, &mut self.state, self.frame);
        let info = FrameInfo { viewport: self.viewport, scale: self.scale, time: self.time() };
        let (page, state) = (self.page, &mut self.state);
        self.ui.frame(info, |ui| page(ui, state));
        for msg in self.ui.drain_messages() {
            let Msg::Clicked(_) = msg;
            self.state.clicks += 1;
        }
        self.frame += 1;
    }

    /// Takes the faces small glass flipped to, and rebuilds when one changed.
    fn follow_glass(&mut self, compositor: &mut KitCompositor, gpu: &HeadlessGpu, text: &SharedText) {
        for _ in 0..8 {
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            if compositor.poll() {
                if self.ui.sync_glass_faces(|key| compositor.glass_face(key.0)) {
                    self.step();
                }
                draw(compositor, &self.ui, text);
            }
        }
    }
}

fn sequence(run: &mut Run, text: &SharedText, dir: &std::path::Path, frames: usize) -> Result<(), String> {
    let gpu = HeadlessGpu::new().ok_or("no GPU adapter")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    for n in 0..frames {
        run.step();
        draw(&mut compositor, &run.ui, text);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        if compositor.poll() {
            run.ui.sync_glass_faces(|key| compositor.glass_face(key.0));
        }
        save(&compositor, &dir.join(format!("frame-{n:04}.png")))?;
    }
    println!("wrote {frames} frames to {}", dir.display());
    Ok(())
}

/// Renders the page headless and writes a PNG; then checks that an unchanged list draws no
/// frame, and benches when asked.
fn capture(run: &mut Run, text: &SharedText, out: &std::path::Path, bench: usize) -> Result<(), String> {
    let gpu = HeadlessGpu::new().ok_or("no GPU adapter")?;
    eprintln!("gallery: rendering on {}", gpu.name());
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    draw(&mut compositor, &run.ui, text);
    run.follow_glass(&mut compositor, &gpu, text);
    save(&compositor, out)?;
    let list = run.ui.draw_list();
    let params = glass_params(run.ui.theme(), list.scale);
    let frame = KitFrame { list, pages: &[], pages_changed: false, glass: Some(&params) };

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
        for (name, ..) in PAGES {
            println!("{name}");
        }
        return ExitCode::SUCCESS;
    }
    let Some(&(_, page, script)) = PAGES.iter().find(|(name, ..)| *name == args.page) else {
        eprintln!("gallery: no page {:?} (try --list)", args.page);
        return ExitCode::from(2);
    };

    // `AXION_CONFIG_DIR`: tokens from that directory's config.toml (to tune them without a
    // rebuild); else the defaults.
    let mut config = match std::env::var_os("AXION_CONFIG_DIR") {
        Some(dir) => match load_config(&ConfigPaths::in_dir(dir.into())) {
            Ok(config) => config,
            Err(e) => {
                eprintln!("gallery: {e}");
                return ExitCode::from(2);
            }
        },
        None => Config::default(),
    };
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
    let state = State { variant: args.variant.clone(), ..State::default() };
    let mut run = Run { ui, state, page, script, viewport: args.size, scale: args.scale, frame: 0 };

    if let Some(dir) = &args.sequence {
        return match sequence(&mut run, &text, dir, args.frames) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("gallery: {e}");
                ExitCode::FAILURE
            }
        };
    }

    // Build until everything has settled (entrance animations); scripts get 30 frames at least.
    loop {
        run.step();
        if run.frame >= 600 || (run.frame >= 30 && !run.ui.wants_frame(run.time())) {
            break;
        }
    }

    if args.dump {
        dump(run.ui.draw_list());
    }
    if let Some(out) = &args.capture {
        if let Err(e) = capture(&mut run, &text, out, args.bench) {
            eprintln!("gallery: {e}");
            return ExitCode::FAILURE;
        }
        println!("wrote {}", out.display());
    }
    ExitCode::SUCCESS
}
