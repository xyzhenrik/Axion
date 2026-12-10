//! The kit gallery: every control on its own page, built headless.
//!
//! ```text
//! cargo run -p axion-kit --example gallery -- --page NAME [--dark] [--flat]
//!     [--reduce-transparency] [--increase-contrast] [--scale 2] [--size 900x600]
//!     [--dump] [--capture out.png]
//! cargo run -p axion-kit --example gallery -- --list
//! ```
//!
//! Adding a page (Phase C): put `pub fn page(ui: &mut Ui<Msg>, state: &mut State)` in its own
//! file next to this one, add `mod that_file;` and one line to [`PAGES`].

use std::path::PathBuf;
use std::process::ExitCode;

use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::{ColorRole, DrawList, FrameInfo, Icon, IconSize, KitTheme, Level, Prim, TextRole, Ui};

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
const PAGES: &[(&str, Page)] = &[("empty", empty)];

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

/// Renders the list to a PNG. The compositor (WP-B2) plugs in here.
fn capture(_list: &DrawList, out: &std::path::Path) -> Result<(), String> {
    Err(format!("cannot write {}: headless rendering arrives with the compositor (WP-B2)", out.display()))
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
    let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, args.scheme));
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
        if let Err(e) = capture(list, out) {
            eprintln!("gallery: {e}");
            return ExitCode::FAILURE;
        }
        println!("wrote {}", out.display());
    }
    ExitCode::SUCCESS
}
