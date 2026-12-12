//! Glyphs in buttons are centred: the ink of every icon (measured on a supersampled raster at
//! the exact placement the compositor uses) lies within a quarter pixel of its button's centre,
//! across icon sizes and display scales. Chevrons are shifted a little toward the side they
//! point to (see `custom.txt`), still inside the same tolerance.

use axion_config::{Config, Scheme};
use axion_icons::{Icon, Weight};
use axion_kit::icons::rasterize_placed;
use axion_kit::{ControlSize, FrameInfo, IconPlace, KitTheme, Prim, Ui};

const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];
/// Supersampling of the measuring raster (steps of 1/8 px).
const SS: u32 = 8;
const TOLERANCE: f32 = 0.25;

type Screen = Box<dyn Fn(&mut Ui<()>)>;

/// One button: its key path and how to build it.
struct Case {
    name: String,
    button: &'static str,
    screen: Screen,
}

fn cases() -> Vec<Case> {
    let mut v: Vec<Case> = Vec::new();
    let icons = [
        Icon::X,
        Icon::Close,
        Icon::ChevronLeft,
        Icon::ChevronRight,
        Icon::ChevronDown,
        Icon::ChevronUp,
        Icon::Plus,
        Icon::Minus,
    ];
    for icon in icons {
        for d in [20.0f32, 24.0, 28.0, 34.0, 40.0] {
            v.push(Case {
                name: format!("toolbar {icon:?} {d}"),
                button: "page/b",
                screen: Box::new(move |ui| {
                    ui.column("page", |ui| {
                        ui.toolbar_button("b", icon).diameter(d);
                    })
                    .padding(7.3);
                }),
            });
        }
        v.push(Case {
            name: format!("glass group {icon:?}"),
            button: "page/g/b",
            screen: Box::new(move |ui| {
                ui.column("page", |ui| {
                    ui.glass_group("g", |ui| {
                        ui.toolbar_button("b", icon);
                    });
                })
                .padding(5.5);
            }),
        });
        for size in [ControlSize::Small, ControlSize::Large] {
            v.push(Case {
                name: format!("icon button {icon:?} {size:?}"),
                button: "page/b",
                screen: Box::new(move |ui| {
                    ui.column("page", |ui| {
                        ui.button("b").icon(icon).size(size);
                    })
                    .padding(3.3);
                }),
            });
        }
    }
    v
}

/// The ink's centre in the button's pixel space, measured as the compositor places the icon.
fn ink_centre(icon: Icon, weight: Weight, rect: axion_kit::Rect, rotation: f32) -> [f32; 2] {
    let place = IconPlace::new(rect.center(), rect.w.min(rect.h));
    let steps = f32::from(axion_kit::icons::SUBPIXEL);
    let shift = place.sub.map(|s| f32::from(s) / steps);
    let big = place.px * SS;
    let scale = SS as f32;
    // A square with room for the shift (one real pixel).
    let side = big + SS;
    let mask = rasterize_placed(icon, weight, big, rotation, [shift[0] * scale, shift[1] * scale], SS)
        .expect("a mask");
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in 0..side {
        for x in 0..side {
            if mask[(y * side + x) as usize] >= 128 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    assert!(x1 > x0, "{icon:?} has ink");
    [
        place.origin[0] as f32 + 0.5 * (x0 + x1) as f32 / scale,
        place.origin[1] as f32 + 0.5 * (y0 + y1) as f32 / scale,
    ]
}

#[test]
fn glyphs_are_centred_in_their_buttons_at_every_size_and_scale() {
    let mut worst = (0.0f32, String::new());
    for case in cases() {
        for scale in SCALES {
            let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
            let info = FrameInfo { viewport: [200.0, 200.0], scale, time: 0.0 };
            ui.frame(info, |ui| (case.screen)(ui));
            ui.frame(FrameInfo { time: 0.5, ..info }, |ui| (case.screen)(ui));
            let button = ui.rect_of(Ui::<()>::key_for(case.button)).expect("button");
            let centre = [(button.x + 0.5 * button.w) * scale, (button.y + 0.5 * button.h) * scale];
            let list = ui.draw_list();
            let mut found = 0;
            for prim in list.prims() {
                if let Prim::Icon { icon, weight, rect, rotation, .. } = prim {
                    found += 1;
                    let ink = ink_centre(*icon, *weight, *rect, *rotation);
                    let off = [ink[0] - centre[0], ink[1] - centre[1]];
                    let e = off[0].abs().max(off[1].abs());
                    if e > worst.0 {
                        worst = (e, format!("{} at {scale}x: {off:?}", case.name));
                    }
                    assert!(
                        e <= TOLERANCE,
                        "{} at {scale}x: ink off by ({:+.2}, {:+.2}) px",
                        case.name,
                        off[0],
                        off[1]
                    );
                }
            }
            assert!(found >= 1, "{}: no icon drawn", case.name);
        }
    }
    println!("worst: {worst:?}");
}

/// The traffic lights' glyphs (shown while the pointer is on the group).
#[test]
fn window_button_glyphs_are_centred_in_their_discs() {
    use axion_kit::InputEvent;
    for scale in SCALES {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let screen = |ui: &mut Ui<()>| {
            ui.column("page", |ui| {
                ui.window_buttons("lights");
            })
            .padding(11.7);
        };
        let info = FrameInfo { viewport: [300.0, 200.0], scale, time: 0.0 };
        ui.frame(info, screen);
        let disc = ui.rect_of(Ui::<()>::key_for("page/lights/close")).expect("disc");
        ui.push_input(InputEvent::PointerMoved(disc.center()));
        for i in 1..30 {
            ui.frame(FrameInfo { time: 0.1 * i as f32, ..info }, screen);
        }
        for name in ["close", "minimize", "zoom"] {
            let disc = ui.rect_of(Ui::<()>::key_for(&format!("page/lights/{name}"))).expect("disc");
            let centre = [(disc.x + 0.5 * disc.w) * scale, (disc.y + 0.5 * disc.h) * scale];
            // The glyph whose box lies on the disc's centre.
            let ink = ui
                .draw_list()
                .prims()
                .filter_map(|p| match p {
                    Prim::Icon { icon, weight, rect, rotation, color } if color[3] > 0.5 => {
                        let c = rect.center();
                        let d = (c[0] - centre[0]).abs().max((c[1] - centre[1]).abs());
                        (d < 4.0).then(|| ink_centre(*icon, *weight, *rect, *rotation))
                    }
                    _ => None,
                })
                .next();
            let ink = ink.unwrap_or_else(|| panic!("{name} glyph at {scale}x"));
            let off = [ink[0] - centre[0], ink[1] - centre[1]];
            assert!(off[0].abs() <= TOLERANCE && off[1].abs() <= TOLERANCE, "{name} at {scale}x: {off:?}");
        }
    }
}
