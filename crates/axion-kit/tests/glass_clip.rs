//! Glass inside a scroll view is cut by the view (and gone once it is scrolled out): a slider's
//! lens knob scrolled above the viewport must not show above it (the tab strip over a Settings
//! panel); one half out is cut at the viewport's edge.

use axion_config::{Config, Scheme};
use axion_kit::{ColorRole, FrameInfo, InputEvent, KitTheme, LAYER_COUNT, Level, PointerButton, Rect, Ui};

const SCALE: f32 = 2.0;
/// The scroll view on screen (pt): below a 120 pt "tab strip".
const VIEW: Rect = Rect { x: 0.0, y: 120.0, w: 300.0, h: 160.0 };

struct Model {
    level: f32,
    on: bool,
}

fn screen(m: &mut Model, ui: &mut Ui<()>) {
    ui.column("page", |ui| {
        ui.column("strip", |_| {}).height(VIEW.y).width(VIEW.w).fill(ColorRole::WindowBackground);
        ui.scroll_view("scroll", |ui| {
            ui.column("gap", |_| {}).height(60.0);
            ui.slider("level", &mut m.level, 0.0..=1.0).width(200.0);
            ui.switch("sw", &mut m.on);
            ui.column("tail", |_| {}).height(400.0);
        })
        .width(VIEW.w)
        .height(VIEW.h)
        .fill(ColorRole::ContentBackground);
    });
}

struct Harness {
    ui: Ui<()>,
    model: Model,
    time: f32,
}

impl Harness {
    fn new() -> Self {
        let theme = KitTheme::from_config(&Config::default(), Scheme::Light);
        let mut h = Self { ui: Ui::new(theme), model: Model { level: 0.5, on: true }, time: 0.0 };
        h.frames(2);
        h
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let info = FrameInfo { viewport: [400.0, 400.0], scale: SCALE, time: self.time };
            let model = &mut self.model;
            self.ui.frame(info, |ui| screen(model, ui));
            self.ui.drain_messages();
            self.time += 1.0 / 120.0;
        }
    }

    /// Presses the knob of the switch and keeps holding: its knob turns to the glass lens.
    fn hold_switch(&mut self) {
        let rect = self.ui.rect_of(Ui::<()>::key_for("page/scroll/viewport/content/sw")).expect("switch");
        self.ui.push_input(InputEvent::PointerMoved(rect.center()));
        self.frames(2);
        self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        self.frames(30);
    }

    fn scroll(&mut self, pt: f32) {
        self.ui.push_input(InputEvent::Scroll([0.0, pt]));
        self.frames(120);
    }

    /// Every glass shape with the clip of its container (px).
    fn glass(&self) -> Vec<(Rect, Option<Rect>)> {
        let mut out = Vec::new();
        for l in 1..LAYER_COUNT - 1 {
            let scene = &self.ui.draw_list().layer(Level::Glass(l as u8)).glass;
            for s in &scene.shapes {
                out.push((s.bounds(), scene.containers[s.container].clip.map(|c| c.rect)));
            }
        }
        out
    }
}

#[test]
fn glass_in_a_scroll_view_is_clipped_to_it() {
    let mut h = Harness::new();
    h.hold_switch();
    assert!(!h.glass().is_empty(), "the held knob is a glass lens");
    let view = Rect::new(VIEW.x * SCALE, VIEW.y * SCALE, VIEW.w * SCALE, VIEW.h * SCALE);
    let mut seen = 0;
    // Scroll by several amounts: the knob above the top edge, half out, fully in.
    for step in [0.0, 40.0, 30.0, 25.0, 60.0, 200.0] {
        h.scroll(step);
        for (bounds, clip) in h.glass() {
            let clip = clip.unwrap_or_else(|| panic!("glass {bounds:?} has no clip"));
            assert_eq!(clip, view, "clipped to the scroll viewport");
            assert!(clip.intersects(&bounds), "glass entirely outside the clip is not emitted: {bounds:?}");
            seen += 1;
        }
    }
    assert!(seen > 0, "the controls have glass in Liquid mode");
}

#[test]
fn glass_scrolled_out_is_not_emitted() {
    let mut h = Harness::new();
    h.hold_switch();
    h.scroll(1000.0);
    assert!(h.glass().is_empty(), "everything scrolled away: {:?}", h.glass());
}
