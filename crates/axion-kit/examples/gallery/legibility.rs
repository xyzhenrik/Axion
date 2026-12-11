//! Content on small glass takes the colours of the face the glass shows: the same capsules over
//! bright and over dark content (try `--dark` and `--flat`).

use axion_kit::{Align, Icon, IconSize, Justify, Level, PaintOp, TextRole, Ui};

use super::{Msg, State};

const BRIGHT: [f32; 4] = [0.97, 0.97, 0.98, 1.0];
const DARK: [f32; 4] = [0.07, 0.07, 0.08, 1.0];

fn bar(ui: &mut Ui<Msg>, key: &str, top: f32) {
    ui.glass_container(key, |ui| {
        ui.element("back")
            .width(36.0)
            .height(36.0)
            .circle()
            .glass(Level::CHROME)
            .justify(Justify::Center)
            .align(Align::Center)
            .children(|ui| {
                ui.icon(Icon::ChevronLeft).icon_size(IconSize::Toolbar);
            });
        ui.element("title")
            .height(36.0)
            .padding_x(16.0)
            .capsule()
            .glass(Level::CHROME)
            .justify(Justify::Center)
            .align(Align::Center)
            .children(|ui| {
                ui.label("Readable on glass").text_role(TextRole::Headline);
            });
        ui.element("done")
            .height(36.0)
            .padding_x(16.0)
            .capsule()
            .glass(Level::CHROME)
            .glass_tint(axion_kit::ColorRole::Accent)
            .justify(Justify::Center)
            .align(Align::Center)
            .children(|ui| {
                ui.label("Prominent").color(axion_kit::ColorRole::OnAccent);
            });
    })
    .gap(8.0)
    .at([40.0, top]);
}

pub fn page(ui: &mut Ui<Msg>, _state: &mut State) {
    for (key, color) in [("bright", BRIGHT), ("dark", DARK)] {
        let band = ui.element(key).fill_width().height(140.0).node();
        ui.paint(band, PaintOp::Fill { color: color.into(), inset: 0.0 });
    }
    bar(ui, "over-bright", 52.0);
    bar(ui, "over-dark", 192.0);
}

pub fn script(_ui: &mut Ui<Msg>, _state: &mut State, _frame: usize) {}
