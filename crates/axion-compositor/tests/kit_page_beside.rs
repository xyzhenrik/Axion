//! Glass in a bar beside the page (`Builder::backdrop_clip`) shows only the bar: over a white
//! and over a black page the bar's pixels are the same. Without the clip the page's light
//! reaches the bar's glass (the check that the test sees anything). Skipped (passes) without a
//! GPU adapter; pick one with `AXION_GPU=high|low`.

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::{FrameInfo, Ink, KitTheme, Level, PaintOp, SharedText, TextEngine, Ui};

const VIEWPORT: [f32; 2] = [400.0, 120.0];
const SCALE: f32 = 2.0;
const BAR: f32 = 52.0;

/// A toolbar with a wide glass capsule near its bottom edge, the page right under it.
fn window(ui: &mut Ui<()>, page: [f32; 4], clip: bool) {
    ui.column("window", |ui| {
        let bar = ui.row("bar", |ui| {
            ui.element("field").width(300.0).height(36.0).capsule().glass(Level::CHROME);
        });
        let bar = bar.width(VIEWPORT[0]).height(BAR).padding(8.0);
        if clip {
            bar.backdrop_clip();
        } else {
            drop(bar);
        }
        let n = ui.element("page").width(VIEWPORT[0]).height(VIEWPORT[1] - BAR).node();
        ui.paint(n, PaintOp::Fill { color: Ink::Rgba(page), inset: 0.0 });
    });
}

/// The frame's pixels (RGBA rows of the whole window).
fn render(gpu: &HeadlessGpu, page: [f32; 4], clip: bool) -> (u32, Vec<u8>) {
    let mut config = Config::default();
    config.glass.style = GlassStyle::Liquid;
    let theme = KitTheme::from_config(&config, Scheme::Light);
    let text = SharedText::new(TextEngine::bundled());
    text.borrow_mut().set_theme(&theme);
    let mut ui = Ui::new(theme);
    ui.set_text_measure(Box::new(text.clone()));
    let mut time = 0.0;
    for _ in 0..600 {
        ui.frame(FrameInfo { viewport: VIEWPORT, scale: SCALE, time }, |ui| window(ui, page, clip));
        time += 1.0 / 120.0;
        if !ui.wants_frame(time) {
            break;
        }
    }
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    let params = glass_params(ui.theme(), SCALE);
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    compositor.render(frame, &mut text.borrow_mut()).expect("a frame");
    let (w, _, rgba) = compositor.read_back().expect("read back");
    (w, rgba)
}

/// The largest channel difference inside the bar.
fn bar_difference(a: &(u32, Vec<u8>), b: &(u32, Vec<u8>)) -> u8 {
    let rows = (BAR * SCALE) as usize;
    let len = rows * a.0 as usize * 4;
    a.1[..len].iter().zip(&b.1[..len]).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
}

#[test]
fn bar_glass_does_not_take_the_pages_light() {
    let Some(gpu) = HeadlessGpu::new() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let (white, black) = ([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
    let clipped = bar_difference(&render(&gpu, white, true), &render(&gpu, black, true));
    assert!(clipped <= 1, "the bar's glass changed with the page by {clipped}");
    let open = bar_difference(&render(&gpu, white, false), &render(&gpu, black, false));
    assert!(open > 4, "without the clip the page should show in the glass (differs by {open})");
}
