//! The hover shine (`controls.hover_shine`) lights only small, button-like glass: glass group
//! cells (also of a wide group) and a small glass button shine; glass wider than `max_width` and
//! `.no_shine()` glass keep their plain rim (and get no flat fill over them either).

use axion_config::{Config, Scheme};
use axion_kit::{Align, ControlSize, FrameInfo, Icon, InputEvent, KitTheme, Level, Prim, Ui};

const SCALE: f32 = 2.0;

fn screen(ui: &mut Ui<()>) {
    ui.column("page", |ui| {
        ui.glass_group("nav", |ui| {
            ui.toolbar_button("back", Icon::ChevronLeft);
            ui.toolbar_button("forward", Icon::ChevronRight);
        });
        // A group wider than `max_width`: its small cells still light it.
        ui.glass_group("wide-group", |ui| {
            for key in ["a", "b", "c", "d", "e", "f"] {
                ui.toolbar_button(key, Icon::Plus);
            }
        });
        ui.button("small").label("Go").size(ControlSize::Large).glass(Level::CHROME);
        ui.button("wide").label("Wide").size(ControlSize::Large).glass(Level::CHROME).width(400.0);
        ui.button("marked").label("No").size(ControlSize::Large).glass(Level::CHROME).no_shine();
    })
    .padding(20.0)
    .gap(16.0)
    // Each at its own width, not stretched across the column.
    .align(Align::Start);
}

struct Harness {
    ui: Ui<()>,
    time: f32,
}

impl Harness {
    fn new() -> Self {
        let theme = KitTheme::from_config(&Config::default(), Scheme::Light);
        let mut h = Self { ui: Ui::new(theme), time: 0.0 };
        h.frames(2);
        h
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let info = FrameInfo { viewport: [600.0, 400.0], scale: SCALE, time: self.time };
            self.ui.frame(info, screen);
            self.ui.drain_messages();
            self.time += 1.0 / 120.0;
        }
    }

    fn hover(&mut self, path: &str) {
        let rect = self.ui.rect_of(Ui::<()>::key_for(path)).unwrap_or_else(|| panic!("{path}"));
        self.ui.push_input(InputEvent::PointerMoved(rect.center()));
        self.frames(60);
    }

    /// Whether any glass shape of the chrome level is lit by the shine.
    fn lit(&self) -> bool {
        self.ui.draw_list().layer(Level::CHROME).glass.shapes.iter().any(|s| s.press.is_some())
    }

    fn rects(&self) -> usize {
        self.ui.draw_list().prims().filter(|p| matches!(p, Prim::Rect { .. })).count()
    }
}

#[test]
fn only_small_glass_shines() {
    let mut h = Harness::new();
    let rest = h.rects();
    assert!(!h.lit(), "nothing shines at rest");
    let group = h.ui.rect_of(Ui::<()>::key_for("page/wide-group")).expect("group");
    assert!(group.w > h.ui.theme().theme.controls.hover_shine.max_width, "{group:?}");
    for path in ["page/nav/back", "page/wide-group/a", "page/small"] {
        h.hover(path);
        assert!(h.lit(), "{path} shines");
    }
    for path in ["page/wide", "page/marked"] {
        h.hover(path);
        assert!(!h.lit(), "{path} keeps its plain rim");
        assert_eq!(h.rects(), rest, "{path}: no hover fill over the glass");
    }
}
