//! WP-C1 pixel measures on a headless capture (spec §3.2, §3.13): a toolbar glass group is 42 pt
//! tall (macOS's 36 raised about 15 %, user decision 2026-12-11), and the traffic lights are
//! Apple's 14 pt discs at a pitch of 23 pt, the first centred at (25, 30) in the 60 pt toolbar
//! row. Measured at scale 2. Skipped (passes) without a GPU adapter.

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::{FrameInfo, Icon, KitTheme, PaintOp, SharedText, TextEngine, Ui};

const SCALE: f32 = 2.0;
const VIEWPORT: [f32; 2] = [320.0, 120.0];

fn screen(ui: &mut Ui<()>) {
    let page = ui.element("page").width(VIEWPORT[0]).height(VIEWPORT[1]).node();
    ui.paint(page, PaintOp::Fill { color: [1.0, 1.0, 1.0, 1.0].into(), inset: 0.0 });
    ui.window_buttons("lights").pinned();
    ui.row("bar", |ui| {
        ui.glass_group("nav", |ui| {
            ui.toolbar_button("back", Icon::ChevronLeft);
            ui.toolbar_button("forward", Icon::ChevronRight);
        })
        .dividers();
    })
    .at([120.0, 40.0]);
}

struct Capture {
    width: u32,
    rgba: Vec<u8>,
}

impl Capture {
    fn px(&self, x: u32, y: u32) -> [i32; 3] {
        let i = (4 * (y * self.width + x)) as usize;
        [i32::from(self.rgba[i]), i32::from(self.rgba[i + 1]), i32::from(self.rgba[i + 2])]
    }
}

fn capture(style: GlassStyle, scheme: Scheme) -> Option<Capture> {
    let gpu = HeadlessGpu::new()?;
    let mut config = Config::default();
    config.glass.style = style;
    let theme = KitTheme::from_config(&config, scheme);
    let text = SharedText::new(TextEngine::bundled());
    text.borrow_mut().set_theme(&theme);
    let mut ui: Ui<()> = Ui::new(theme);
    ui.set_text_measure(Box::new(text.clone()));
    let info = FrameInfo { viewport: VIEWPORT, scale: SCALE, time: 0.0 };
    ui.frame(info, screen);
    ui.frame(FrameInfo { time: 0.1, ..info }, screen);
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    let draw = |compositor: &mut KitCompositor, ui: &Ui<()>| {
        let params = glass_params(ui.theme(), SCALE);
        let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
        compositor.render(frame, &mut text.borrow_mut());
    };
    draw(&mut compositor, &ui);
    for _ in 0..4 {
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        if compositor.poll() {
            draw(&mut compositor, &ui);
        }
    }
    let (width, _, rgba) = compositor.read_back()?;
    Some(Capture { width, rgba })
}

/// Runs of saturated (coloured) pixels along row `y`: (start, length) in px.
fn coloured_runs(c: &Capture, y: u32, x_end: u32) -> Vec<(u32, u32)> {
    let mut runs = Vec::new();
    let mut start = None;
    for x in 0..x_end {
        let [r, g, b] = c.px(x, y);
        let saturated = r.max(g).max(b) - r.min(g).min(b) > 60;
        match (saturated, start) {
            (true, None) => start = Some(x),
            (false, Some(s)) => {
                runs.push((s, x - s));
                start = None;
            }
            _ => {}
        }
    }
    runs
}

fn check_lights(c: &Capture) {
    let y = (30.0 * SCALE) as u32;
    let runs = coloured_runs(c, y, (120.0 * SCALE) as u32);
    assert_eq!(runs.len(), 3, "three lights: {runs:?}");
    let centres: Vec<f32> = runs.iter().map(|&(s, l)| s as f32 + 0.5 * l as f32).collect();
    for &(_, len) in &runs {
        let d = len as f32 / SCALE;
        assert!((d - 14.0).abs() <= 1.0, "diameter {d} pt: {runs:?}");
    }
    assert!((centres[0] / SCALE - 25.0).abs() <= 0.5, "first centre {centres:?}");
    for pair in centres.windows(2) {
        let pitch = (pair[1] - pair[0]) / SCALE;
        assert!((pitch - 23.0).abs() <= 0.5, "pitch {pitch} pt: {centres:?}");
    }
}

/// Height (pt) of the non-white run through column `x` that contains row `y`.
fn height_at(c: &Capture, x: u32, y: u32) -> f32 {
    let differs = |y: u32| {
        let [r, g, b] = c.px(x, y);
        (255 - r).max(255 - g).max(255 - b) > 6
    };
    assert!(differs(y), "not on the capsule");
    let (mut top, mut bottom) = (y, y);
    while top > 0 && differs(top - 1) {
        top -= 1;
    }
    while differs(bottom + 1) {
        bottom += 1;
    }
    (bottom - top + 1) as f32 / SCALE
}

#[test]
fn capsule_is_42_and_lights_are_14_at_a_pitch_of_23() {
    let Some(flat) = capture(GlassStyle::Flat, Scheme::Light) else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    // The capsule's left cap edge, away from the glyphs: x = 120 + 4 pt, centre y = 40 + 21.
    let x = (124.0 * SCALE) as u32;
    let y = (61.0 * SCALE) as u32;
    let h = height_at(&flat, (141.0 * SCALE) as u32, y);
    assert!((h - 42.0).abs() <= 0.5, "capsule height {h} pt");
    assert!(height_at(&flat, x, y) < 42.0, "rounded ends");
    check_lights(&flat);

    // Liquid glass: the lights do not depend on the glass.
    if let Some(liquid) = capture(GlassStyle::Liquid, Scheme::Dark) {
        check_lights(&liquid);
    }
}
