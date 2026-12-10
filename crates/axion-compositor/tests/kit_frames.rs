//! The kit compositor on a real GPU: idle draws nothing, changes draw, Flat builds no glass.
//! Skipped (passes) without a GPU adapter. Pick one with `AXION_GPU=high|low`.

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::{FrameInfo, Icon, IconSize, KitTheme, Level, Rect, SharedText, TextEngine, TextRole, Ui};

fn toolbar(ui: &mut Ui<()>, title: &str) {
    ui.row("bar", |ui| {
        ui.glass_container("nav", |ui| {
            ui.element("back").width(36.0).height(36.0).capsule().glass(Level::CHROME).children(|ui| {
                ui.icon(Icon::ChevronLeft).icon_size(IconSize::Toolbar);
            });
        });
        ui.label(title).text_role(TextRole::Headline);
    })
    .padding(8.0)
    .gap(8.0);
}

fn make_ui(style: GlassStyle) -> (Ui<()>, SharedText) {
    let mut config = Config::default();
    config.glass.style = style;
    let theme = KitTheme::from_config(&config, Scheme::Light);
    let text = SharedText::new(TextEngine::bundled());
    text.borrow_mut().set_theme(&theme);
    let mut ui = Ui::new(theme);
    ui.set_text_measure(Box::new(text.clone()));
    (ui, text)
}

const VIEWPORT: [f32; 2] = [400.0, 120.0];

/// Builds until nothing moves (entrance animations).
fn settle(ui: &mut Ui<()>, title: &str, time: &mut f32) {
    for _ in 0..600 {
        ui.frame(FrameInfo { viewport: VIEWPORT, scale: 2.0, time: *time }, |ui| toolbar(ui, title));
        *time += 1.0 / 120.0;
        if !ui.wants_frame(*time) {
            break;
        }
    }
}

#[test]
fn idle_draws_no_frames_and_changes_do() {
    let Some(gpu) = HeadlessGpu::new() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };

    // Flat first: no glass renderer may be built in this process before the Liquid part.
    let (mut flat, flat_text) = make_ui(GlassStyle::Flat);
    let mut time = 0.0;
    settle(&mut flat, "Flat", &mut time);
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    let params = glass_params(flat.theme(), 2.0);
    let frame = KitFrame { list: flat.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    let report = compositor.render(frame, &mut flat_text.borrow_mut()).expect("first frame");
    assert_eq!(report.glass_levels, 0);
    assert_eq!(axion_glass::renderers_built(), 0, "Flat mode built a glass renderer");
    assert!(!compositor.glass().is_built());

    // Liquid.
    let (mut ui, text) = make_ui(GlassStyle::Liquid);
    let mut time = 0.0;
    settle(&mut ui, "Title", &mut time);
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    let params = glass_params(ui.theme(), 2.0);
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    let first = compositor.render(frame, &mut text.borrow_mut()).expect("first frame");
    assert_eq!((first.frame, first.glass_levels, first.recaptured), (1, 1, 1));
    assert!(first.text_draws >= 1 && first.prim_draws >= 1, "{first:?}");

    // Idle: the same list, and a rebuilt but identical one, draw nothing.
    for _ in 0..10 {
        let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
        assert!(compositor.render(frame, &mut text.borrow_mut()).is_none());
    }
    ui.invalidate();
    ui.frame(FrameInfo { viewport: VIEWPORT, scale: 2.0, time }, |ui| toolbar(ui, "Title"));
    assert!(!ui.draw_list().changed());
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    assert!(compositor.render(frame, &mut text.borrow_mut()).is_none());
    assert_eq!(compositor.frames_rendered(), 1);

    // A change draws.
    ui.frame(FrameInfo { viewport: VIEWPORT, scale: 2.0, time }, |ui| toolbar(ui, "Other title"));
    assert!(ui.draw_list().changed());
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    let changed = compositor.render(frame, &mut text.borrow_mut()).expect("a changed list draws");
    assert_eq!(changed.frame, 2);
    // Only the title's area was drawn again; it equals a full redraw.
    let full_area = Rect::new(0.0, 0.0, 800.0, 240.0);
    assert!(changed.area.w < full_area.w && changed.area.h <= full_area.h, "{:?}", changed.area);
    let partial = compositor.read_back().expect("read back");
    compositor.invalidate();
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    let whole = compositor.render(frame, &mut text.borrow_mut()).expect("invalidated");
    assert_eq!(whole.area, full_area);
    let redrawn = compositor.read_back().expect("read back");
    let worst = partial.2.iter().zip(&redrawn.2).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    assert!(worst <= 2, "a partial frame differs from a full one by {worst}");

    // A page frame with no page draws nothing; a damaged rect draws; invalidate recaptures.
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: true, glass: Some(&params) };
    assert!(compositor.render(frame, &mut text.borrow_mut()).is_none());
    compositor.invalidate_rect(Rect::new(700.0, 200.0, 20.0, 20.0));
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    let damaged = compositor.render(frame, &mut text.borrow_mut()).expect("damage draws");
    assert_eq!((damaged.area, damaged.glass_levels), (Rect::new(700.0, 200.0, 20.0, 20.0), 0));
    compositor.invalidate();
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    let again = compositor.render(frame, &mut text.borrow_mut()).expect("invalidated");
    assert_eq!(again.recaptured, 1);
    assert_eq!(compositor.frames_rendered(), 5);

    // The frame holds pixels: dark text on a light window.
    let (w, h, rgba) = compositor.read_back().expect("read back");
    assert_eq!((w, h), (800, 240));
    assert!(rgba.chunks(4).any(|p| p[0] < 80), "no dark text pixels");
    assert!(rgba.chunks(4).any(|p| p[0] > 200), "no light pixels");
}
