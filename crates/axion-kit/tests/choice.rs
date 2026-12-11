//! Menu metrics measured on rendered pixels (spec §3.6): 24 pt rows, a 22 pt accent highlight
//! 6 pt in from the menu's edge, and no fade when it moves. Skipped (passes) without a GPU.

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::{
    FrameInfo, InputEvent, KitTheme, PaintOp, PointerButton, Rect, Sense, SharedText, TextEngine, Ui,
};

const SCALE: f32 = 2.0;
const VIEW: [f32; 2] = [400.0, 300.0];
/// Where the menu opens (pt).
const AT: [f32; 2] = [40.0, 40.0];

fn screen(ui: &mut Ui<()>) {
    let page = ui.element("page").width(VIEW[0]).height(VIEW[1]).sense(Sense::CLICK);
    let page_node = page.node();
    let target = page.response();
    ui.paint(page_node, PaintOp::Fill { color: [0.0, 0.0, 0.0, 1.0].into(), inset: 0.0 });
    ui.context_menu("menu", &target, |m| {
        m.item("New Tab");
        m.item("New Window");
        m.item("Reopen Closed Tab");
    });
}

struct Bench {
    gpu: HeadlessGpu,
    compositor: KitCompositor,
    text: SharedText,
    ui: Ui<()>,
    t: f32,
}

impl Bench {
    fn new(gpu: HeadlessGpu, style: GlassStyle) -> Self {
        let mut config = Config::default();
        config.glass.style = style;
        let theme = KitTheme::from_config(&config, Scheme::Light);
        let text = SharedText::new(TextEngine::bundled());
        text.borrow_mut().set_theme(&theme);
        let mut ui: Ui<()> = Ui::new(theme);
        ui.set_text_measure(Box::new(text.clone()));
        let compositor = KitCompositor::new(&gpu.device, &gpu.queue);
        Self { gpu, compositor, text, ui, t: 0.0 }
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.ui.frame(FrameInfo { viewport: VIEW, scale: SCALE, time: self.t }, screen);
            self.t += 1.0 / 120.0;
        }
    }

    fn rect(&self, path: &str) -> Rect {
        self.ui.rect_of(Ui::<()>::key_for(path)).unwrap_or_default()
    }

    /// Draws the last frame and reads it back as (width, rgba).
    fn pixels(&mut self) -> (u32, Vec<u8>) {
        let params = glass_params(self.ui.theme(), SCALE);
        for _ in 0..4 {
            let frame = KitFrame {
                list: self.ui.draw_list(),
                pages: &[],
                pages_changed: false,
                glass: Some(&params),
            };
            self.compositor.invalidate();
            self.compositor.render(frame, &mut self.text.borrow_mut());
            let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
            let _ = self.compositor.poll();
        }
        let (w, _, rgba) = self.compositor.read_back().expect("read back");
        (w, rgba)
    }
}

fn px(width: u32, rgba: &[u8], x: u32, y: u32) -> [u8; 3] {
    let i = (4 * (y * width + x)) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

/// The accent blue (#0088FF) and not the white menu or the black page.
fn is_accent(c: [u8; 3]) -> bool {
    c[2] > 200 && c[0] < 80 && c[1] > 90 && c[1] < 180
}

/// Rows `[top, bottom)` of the accent run in column `x`.
fn accent_run(width: u32, rgba: &[u8], x: u32, height: u32) -> Option<(u32, u32)> {
    let top = (0..height).find(|&y| is_accent(px(width, rgba, x, y)))?;
    let bottom = (top..height).find(|&y| !is_accent(px(width, rgba, x, y))).unwrap_or(height);
    Some((top, bottom))
}

fn open_and_hover(b: &mut Bench, row: u32) {
    b.ui.push_input(InputEvent::PointerMoved(AT));
    b.ui.push_input(InputEvent::PointerButton { button: PointerButton::Secondary, pressed: true });
    b.ui.push_input(InputEvent::PointerButton { button: PointerButton::Secondary, pressed: false });
    b.frames(60);
    let target = b.rect(&format!("menu/row-{row}"));
    b.ui.push_input(InputEvent::PointerMoved([target.x + 30.0, target.center()[1]]));
    b.frames(1);
}

fn measure(style: GlassStyle) {
    let Some(gpu) = HeadlessGpu::new() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let mut b = Bench::new(gpu, style);
    b.frames(1);
    open_and_hover(&mut b, 0);
    // The first frame after the move already shows the full highlight (no fade).
    let (w, rgba) = b.pixels();
    let h = (VIEW[1] * SCALE) as u32;
    // Inside the highlight, past its rounded corners and left of the titles.
    let column = ((AT[0] + 14.0) * SCALE) as u32;
    let (top0, bottom0) = accent_run(w, &rgba, column, h).expect("a highlight in the first frame");
    assert!(((bottom0 - top0) as f32 - 22.0 * SCALE).abs() <= 1.0, "highlight height {}", bottom0 - top0);
    let mid = (top0 + bottom0) / 2;
    let full = px(w, &rgba, column, mid);
    assert!(full[0] < 10 && full[2] > 245, "full accent at once: {full:?}");

    // Inset: from the menu's left edge to the highlight's (the page is black).
    let left = (0..w).find(|&x| px(w, &rgba, x, mid).iter().any(|&v| v > 40)).expect("menu edge");
    let accent = (0..w).find(|&x| is_accent(px(w, &rgba, x, mid))).expect("highlight edge");
    let inset = (accent - left) as f32 / SCALE;
    assert!((inset - 6.0).abs() <= 0.75, "highlight inset {inset} pt");
    // The highlight sits 6 pt below the menu's top too.
    let menu_top = (0..h).find(|&y| px(w, &rgba, column, y).iter().any(|&v| v > 40)).expect("menu top");
    let top_inset = (top0 - menu_top) as f32 / SCALE;
    assert!((top_inset - 6.0).abs() <= 0.75, "highlight top inset {top_inset} pt");

    // Row pitch: the next row's highlight is 24 pt lower.
    let target = b.rect("menu/row-1");
    b.ui.push_input(InputEvent::PointerMoved([target.x + 30.0, target.center()[1]]));
    b.frames(1);
    let (w, rgba) = b.pixels();
    let (top1, _) = accent_run(w, &rgba, column, h).expect("a highlight on row 1");
    assert!(((top1 - top0) as f32 - 24.0 * SCALE).abs() <= 1.0, "row pitch {}", top1 - top0);
}

#[test]
fn menu_metrics_on_pixels_flat() {
    measure(GlassStyle::Flat);
}

#[test]
fn menu_metrics_on_pixels_glass() {
    measure(GlassStyle::Liquid);
}
