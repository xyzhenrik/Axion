//! Dark mode over bright content: the small glass flips light, and the label on it follows, so
//! it stays readable. Skipped (passes) without a GPU adapter.

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Config, Scheme};
use axion_kit::{FrameInfo, KitTheme, Level, PaintOp, Prim, Rect, SharedText, TextEngine, TextRole, Ui};

fn screen(ui: &mut Ui<()>) {
    let page = ui.element("page").width(300.0).height(100.0).node();
    ui.paint(page, PaintOp::Fill { color: [1.0, 1.0, 1.0, 1.0].into(), inset: 0.0 });
    ui.glass_container("bar", |ui| {
        ui.element("title").width(160.0).height(36.0).capsule().glass(Level::CHROME).children(|ui| {
            ui.label("Readable").text_role(TextRole::Title2);
        });
    })
    .at([40.0, 30.0]);
}

fn draw(compositor: &mut KitCompositor, ui: &Ui<()>, text: &SharedText) {
    let params = glass_params(ui.theme(), 2.0);
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    compositor.render(frame, &mut text.borrow_mut());
}

/// WCAG contrast between the glass beside the label and the label's most distinct pixel.
fn contrast(compositor: &KitCompositor, label: Rect) -> f32 {
    let (width, _, rgba) = compositor.read_back().expect("read back");
    let luminance = |x: u32, y: u32| {
        let i = (4 * (y * width + x)) as usize;
        let lin = |v: u8| axion_glass::srgb_to_linear(f32::from(v) / 255.0);
        0.2126 * lin(rgba[i]) + 0.7152 * lin(rgba[i + 1]) + 0.0722 * lin(rgba[i + 2])
    };
    // Inside the capsule, right of the text.
    let glass = luminance(360, label.center()[1] as u32);
    let ratio = |a: f32, b: f32| (a.max(b) + 0.05) / (a.min(b) + 0.05);
    let mut best = 1.0f32;
    for y in label.y as u32..label.bottom() as u32 {
        for x in label.x as u32..(label.x + 120.0) as u32 {
            best = best.max(ratio(luminance(x, y), glass));
        }
    }
    best
}

#[test]
fn labels_follow_the_flipped_glass() {
    let Some(gpu) = HeadlessGpu::new() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let theme = KitTheme::from_config(&Config::default(), Scheme::Dark);
    let text = SharedText::new(TextEngine::bundled());
    text.borrow_mut().set_theme(&theme);
    let mut ui: Ui<()> = Ui::new(theme);
    ui.set_text_measure(Box::new(text.clone()));
    let info = |time| FrameInfo { viewport: [300.0, 100.0], scale: 2.0, time };
    ui.frame(info(0.0), screen);
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    draw(&mut compositor, &ui, &text);
    let key = Ui::<()>::key_for("bar");
    for _ in 0..16 {
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        if compositor.poll() {
            draw(&mut compositor, &ui, &text);
        }
        if compositor.glass_face(key.0).is_some() {
            break;
        }
    }
    assert_eq!(compositor.glass_face(key.0), Some(true), "the glass over white turns light");
    compositor.invalidate();
    draw(&mut compositor, &ui, &text);
    let label = ui
        .draw_list()
        .prims()
        .find_map(|p| match p {
            Prim::Text { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("label");
    let before = contrast(&compositor, label);

    assert!(ui.sync_glass_faces(|k| compositor.glass_face(k.0)));
    ui.frame(info(0.1), screen);
    draw(&mut compositor, &ui, &text);
    let after = contrast(&compositor, label);
    assert!(before < 2.0, "dark-mode ink on light glass should be unreadable: {before}");
    assert!(after > 4.5, "the label does not stand out: {after}");
}
