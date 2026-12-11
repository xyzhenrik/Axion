//! The renderer's own page (WP-B2): every text style, icons in their weights, a glass capsule
//! group over a colourful backdrop, a shadowed card and a clipped box. Not a control page: it
//! checks that the compositor draws what the kit emits.

use axion_kit::{
    Align, ColorRole, Corner, IconSize, Justify, Level, PaintOp, TextAlign, TextRole, Ui, Weight,
};

use super::{Msg, State};

const ROLES: [(&str, TextRole); 11] = [
    ("Large Title", TextRole::LargeTitle),
    ("Title 1", TextRole::Title1),
    ("Title 2", TextRole::Title2),
    ("Title 3", TextRole::Title3),
    ("Headline", TextRole::Headline),
    ("Body", TextRole::Body),
    ("Callout", TextRole::Callout),
    ("Subheadline", TextRole::Subheadline),
    ("Footnote", TextRole::Footnote),
    ("Caption 1", TextRole::Caption1),
    ("Caption 2", TextRole::Caption2),
];

/// Straight sRGB stripes under the glass (warm hues on purpose: the glass must stay neutral).
const STRIPES: [[f32; 4]; 6] = [
    [1.0, 0.553, 0.157, 1.0],
    [1.0, 0.231, 0.188, 1.0],
    [0.204, 0.78, 0.349, 1.0],
    [0.0, 0.533, 1.0, 1.0],
    [0.686, 0.322, 0.871, 1.0],
    [1.0, 0.8, 0.0, 1.0],
];

const ICONS: [axion_kit::Icon; 8] = [
    axion_kit::Icon::Sidebar,
    axion_kit::Icon::ChevronLeft,
    axion_kit::Icon::Share,
    axion_kit::Icon::Plus,
    axion_kit::Icon::TabOverview,
    axion_kit::Icon::Search,
    axion_kit::Icon::Gear,
    axion_kit::Icon::Shield,
];

pub fn page(ui: &mut Ui<Msg>, _state: &mut State) {
    ui.row("page", |ui| {
        // Left: the type scale.
        ui.column("styles", |ui| {
            for (name, role) in ROLES {
                ui.row(name, |ui| {
                    ui.label(name).text_role(role);
                    ui.label("Emphasized").text_role(role).emphasized().secondary();
                })
                .gap(10.0);
            }
            ui.label(
                "Body text wraps inside its box when it is longer than the width it was given, \
                 and is drawn with exactly the lines it was measured with.",
            )
            .max_width(300.0);
        })
        .gap(6.0)
        .width(420.0);

        // Right: icons, glass, shadow, clip.
        ui.column("pieces", |ui| {
            for weight in Weight::ALL {
                ui.row(("icons", weight as u64), |ui| {
                    for icon in ICONS {
                        ui.icon(icon).weight(weight).icon_size(IconSize::Toolbar);
                    }
                })
                .gap(14.0);
            }
            ui.row("backdrop", |ui| {
                for (i, color) in STRIPES.iter().enumerate() {
                    let stripe = ui.element(("stripe", i as u64)).width(56.0).height(96.0).node();
                    ui.paint(stripe, PaintOp::Fill { color: (*color).into(), inset: 0.0 });
                }
            })
            .corner(Corner::Radius(12.0))
            .clip();
            ui.row("card-row", |ui| {
                let card = ui
                    .element("card")
                    .width(150.0)
                    .height(80.0)
                    .corner(Corner::Radius(12.0))
                    .children(|ui| {
                        ui.label("Card").text_role(TextRole::Headline);
                        ui.label("shadow + fill").secondary();
                    })
                    .justify(Justify::Center)
                    .align(Align::Center)
                    .vertical()
                    .node();
                ui.paint(
                    card,
                    PaintOp::Shadow { offset_y: 4.0, blur: 18.0, color: [0.0, 0.0, 0.0, 0.25].into() },
                );
                let fill = ColorRole::WindowBackground.into();
                ui.paint(card, PaintOp::Fill { color: fill, inset: 0.0 });

                ui.element("clipped")
                    .width(150.0)
                    .height(80.0)
                    .corner(Corner::Radius(20.0))
                    .clip()
                    .fill(ColorRole::Fill2)
                    .children(|ui| {
                        ui.label("A clip cuts this long line at the rounded edge of its box")
                            .text_role(TextRole::Title3)
                            .align_text(TextAlign::Start);
                    })
                    .align(Align::Center);
            })
            .gap(20.0);
        })
        .gap(14.0)
        .padding(4.0);
    })
    .gap(24.0)
    .padding(20.0)
    .align(Align::Start)
    .grow(1.0)
    .fill(ColorRole::ContentBackground);

    // The glass toolbar floats over the stripes (window pt).
    ui.glass_container("glass", |ui| {
        for (i, icon) in [axion_kit::Icon::ChevronLeft, axion_kit::Icon::ChevronRight].iter().enumerate() {
            ui.element(("nav", i as u64))
                .width(40.0)
                .height(36.0)
                .capsule()
                .glass(Level::CHROME)
                .justify(Justify::Center)
                .align(Align::Center)
                .children(|ui| {
                    ui.icon(*icon).icon_size(IconSize::Toolbar);
                });
        }
        ui.element("label")
            .height(36.0)
            .padding_x(16.0)
            .capsule()
            .glass(Level::CHROME)
            .justify(Justify::Center)
            .align(Align::Center)
            .children(|ui| {
                ui.label("Liquid Glass").text_role(TextRole::Headline);
            });
        ui.element("plus")
            .width(36.0)
            .height(36.0)
            .circle()
            .glass(Level::CHROME)
            .glass_tint(ColorRole::Accent)
            .justify(Justify::Center)
            .align(Align::Center)
            .children(|ui| {
                ui.icon(axion_kit::Icon::Plus).icon_size(IconSize::Toolbar).color(ColorRole::OnAccent);
            });
    })
    .gap(6.0)
    .at([490.0, 146.0]);
}
