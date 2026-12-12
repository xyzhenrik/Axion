//! WP-C6 pixel measures on a headless capture (spec §5.1, §5.2): a grouped form box starts 20 pt
//! from the pane's edges with a corner radius of 10, its rows are 37 pt apart (inset
//! separators), and the chosen picture card has a 3 pt accent ring 1 pt away from it. Measured
//! at scale 2 in Flat mode (forms are never glass). Skipped (passes) without a GPU adapter.

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::controls::picker::Picture;
use axion_kit::{ColorRole, FrameInfo, KitTheme, Rect, SharedText, TextEngine, Ui};

const SCALE: f32 = 2.0;
const VIEWPORT: [f32; 2] = [420.0, 260.0];
const CARD: &str = "page/form/s/box/p/controls/pick/option-0/frame/card";

fn screen(ui: &mut Ui<()>) {
    let mut mode = 0u8;
    ui.column("page", |ui| {
        ui.form("form", |ui| {
            ui.form_section("s", |ui| {
                ui.form_row("a", "A", |_| {});
                ui.form_row("b", "B", |_| {});
                ui.form_row("c", "C", |_| {});
                ui.form_row("p", "P", |ui| {
                    ui.picture_picker("pick", &mut mode).option(0, "One", Picture::WindowLight).option(
                        1,
                        "Two",
                        Picture::WindowDark,
                    );
                })
                .align_top();
            });
        });
    })
    .width(VIEWPORT[0])
    .height(VIEWPORT[1])
    .fill(ColorRole::ContentBackground);
}

struct Capture {
    width: u32,
    rgba: Vec<u8>,
    card: Rect,
}

impl Capture {
    fn px(&self, x: u32, y: u32) -> [i32; 3] {
        let i = (4 * (y * self.width + x)) as usize;
        [i32::from(self.rgba[i]), i32::from(self.rgba[i + 1]), i32::from(self.rgba[i + 2])]
    }

    fn darkness(&self, x: u32, y: u32) -> i32 {
        let [r, g, b] = self.px(x, y);
        255 - (r + g + b) / 3
    }

    fn saturated(&self, x: u32, y: u32) -> bool {
        let [r, g, b] = self.px(x, y);
        r.max(g).max(b) - r.min(g).min(b) > 60
    }
}

fn capture() -> Option<Capture> {
    let gpu = HeadlessGpu::new()?;
    let mut config = Config::default();
    config.glass.style = GlassStyle::Flat;
    let theme = KitTheme::from_config(&config, Scheme::Light);
    let text = SharedText::new(TextEngine::bundled());
    text.borrow_mut().set_theme(&theme);
    let mut ui: Ui<()> = Ui::new(theme);
    ui.set_text_measure(Box::new(text.clone()));
    let info = FrameInfo { viewport: VIEWPORT, scale: SCALE, time: 0.0 };
    ui.frame(info, screen);
    ui.frame(FrameInfo { time: 0.1, ..info }, screen);
    let card = ui.rect_of(Ui::<()>::key_for(CARD)).expect("card");
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    let params = glass_params(ui.theme(), SCALE);
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
    compositor.render(frame, &mut text.borrow_mut());
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let (width, _, rgba) = compositor.read_back()?;
    Some(Capture { width, rgba, card })
}

fn px(pt: f32) -> u32 {
    (pt * SCALE).round() as u32
}

#[test]
fn form_box_rows_and_picture_ring_match_the_spec() {
    let Some(c) = capture() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    // The box (#F7F7F7 on white) starts 20 pt in, left and top.
    let mid_y = px(40.0);
    let left = (0..px(60.0)).find(|&x| c.darkness(x, mid_y) >= 4).expect("box edge");
    assert!((left as f32 / SCALE - 20.0).abs() <= 0.5, "left margin {} pt", left as f32 / SCALE);
    let mid_x = px(200.0);
    let top = (0..px(60.0)).find(|&y| c.darkness(mid_x, y) >= 4).expect("box top");
    assert!((top as f32 / SCALE - 20.0).abs() <= 0.5, "top margin {} pt", top as f32 / SCALE);

    // Radius 10: one px below the top edge, a circular corner of radius r px is inset by
    // r − √(r² − (r − 1)²); 9 pt and 11 pt bound it.
    let inset_at = |k: u32| (left..left + px(20.0)).find(|&x| c.darkness(x, top + k) >= 4).map(|x| x - left);
    let inset = inset_at(1).expect("corner") as f32;
    let expected = |r: f32| r - (r * r - (r - 1.0) * (r - 1.0)).sqrt();
    assert!(
        inset >= expected(px(9.0) as f32) - 1.0 && inset <= expected(px(11.0) as f32) + 1.0,
        "corner inset {inset} px (radius 10 pt expects {:.1})",
        expected(px(10.0) as f32)
    );
    assert_eq!(inset_at(px(10.0)), Some(0), "straight below the corner");

    // Rows 37 pt apart: the separators (darker than the box) along a column clear of text (the
    // scan stops before the picture row's selection ring, 2.5 pt off its card).
    let mut lines = Vec::new();
    let mut y = top + 2;
    while y < top + px(37.0 * 3.0 + 2.0) {
        if c.darkness(mid_x, y) >= 20 {
            lines.push(y);
            while c.darkness(mid_x, y) >= 20 {
                y += 1;
            }
        }
        y += 1;
    }
    assert_eq!(lines.len(), 3, "three separators: {lines:?}");
    for pair in lines.windows(2) {
        let pitch = (pair[1] - pair[0]) as f32 / SCALE;
        assert!((pitch - 37.0).abs() <= 0.5, "row pitch {pitch} pt: {lines:?}");
    }
    assert!((lines[0] - top) as f32 / SCALE - 37.0 <= 0.5, "first row 37 pt");
    // Separators stop 10 pt short of the box's sides.
    let sep_y = lines[0];
    assert!(c.darkness(left + px(9.0), sep_y) < 20 && c.darkness(left + px(11.0), sep_y) >= 20);

    // The chosen card: from the left, 3 pt of accent ring, `ring_gap` (2.5 pt) of the box colour,
    // then the card.
    let cy = px(c.card.y + 0.5 * c.card.h);
    let start = px(c.card.x - 8.0);
    let end = px(c.card.x + 2.0);
    let mut runs: Vec<(bool, u32)> = Vec::new();
    for x in start..end {
        let s = c.saturated(x, cy);
        match runs.last_mut() {
            Some((kind, len)) if *kind == s => *len += 1,
            _ => runs.push((s, 1)),
        }
    }
    let ring = runs.iter().position(|r| r.0).expect("ring");
    let (ring_len, gap_len) = (runs[ring].1 as f32 / SCALE, runs[ring + 1].1 as f32 / SCALE);
    assert!((ring_len - 3.0).abs() <= 0.5, "ring {ring_len} pt: {runs:?}");
    let ring_gap = axion_config::Config::default().controls.picker.ring_gap;
    assert!((gap_len - ring_gap).abs() <= 0.5, "gap {gap_len} pt: {runs:?}");
    assert!(runs[ring + 2].0, "the card follows the gap: {runs:?}");
    eprintln!(
        "box at ({left}, {top}) px, corner inset {inset} px, separators {lines:?}, ring {ring_len} pt, gap {gap_len} pt"
    );
}
