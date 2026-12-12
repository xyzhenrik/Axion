//! Gallery page `buttons` (WP-C1): a Golden Gate toolbar (window buttons, glass groups, a
//! prominent button), push buttons in five sizes, glass buttons over colour, icon, help and
//! link buttons, and the window-button styles.
//!
//! Variants (`--variant`): `hover-toolbar`, `press-toolbar`, `hover-share` (a cell of a group),
//! `hover-share-edge` (the shine off centre: it sits under the pointer), `hover-sidebar` (a lone
//! glass button), `hover-lights`, `option` (hover + Option: zoom shows +), `inactive`,
//! `hover-push`, `press-prominent`, `hover-glass`, `press-glass`, `hover-link`, `press-link` and
//! `press-text` (text buttons dim and fill while pressed). Hover on glass shows the
//! shine (`controls.hover_shine`), on flat controls (`hover-push`) the fill (`controls.hover_fill`);
//! a press adds nothing.

use axion_kit::controls::window_buttons::WindowButtonStyle;
use axion_kit::{
    Align, ColorRole, ControlSize, Icon, InputEvent, Level, Modifiers, PaintOp, PointerButton, TextRole, Ui,
};

use taffy::{LengthPercentageAuto, Position};

use super::{Msg, State};

/// What this page binds its controls to (`state.buttons`).
#[derive(Debug, Default)]
pub struct PageState {}

const SIZES: [(&str, ControlSize); 5] = [
    ("Mini", ControlSize::Mini),
    ("Small", ControlSize::Small),
    ("Medium", ControlSize::Medium),
    ("Large", ControlSize::Large),
    ("Extra Large", ControlSize::ExtraLarge),
];

/// Straight sRGB stripes under the glass buttons (warm on purpose: the glass stays neutral).
const STRIPES: [[f32; 4]; 5] = [
    [1.0, 0.553, 0.157, 1.0],
    [0.204, 0.78, 0.349, 1.0],
    [0.0, 0.533, 1.0, 1.0],
    [0.686, 0.322, 0.871, 1.0],
    [0.97, 0.97, 0.98, 1.0],
];

/// Size of the colour band under the glass buttons.
const BAND: [f32; 2] = [640.0, 72.0];

fn toolbar(ui: &mut Ui<Msg>) {
    let layout = ui.theme().layout.clone();
    ui.window_buttons("lights")
        .on_close(Msg::Clicked("close"))
        .on_minimize(Msg::Clicked("minimize"))
        .on_zoom(Msg::Clicked("zoom"))
        .pinned();
    // The bar starts after the window buttons (`traffic_light_content_start`, then one gap).
    let start = layout.traffic_light_content_start - layout.capsule_gap;
    ui.row("toolbar", |ui| {
        ui.element("lights-room").width(start).height(0.0);
        ui.toolbar_button("sidebar", Icon::Sidebar).on_click(Msg::Clicked("sidebar"));
        ui.glass_group("nav", |ui| {
            ui.toolbar_button("back", Icon::ChevronLeft).on_click(Msg::Clicked("back"));
            ui.toolbar_button("forward", Icon::ChevronRight).on_click(Msg::Clicked("forward"));
        })
        .dividers();
        ui.spacer();
        ui.glass_group("actions", |ui| {
            ui.toolbar_button("share", Icon::Share).on_click(Msg::Clicked("share"));
            ui.toolbar_button("new-tab", Icon::Plus).on_click(Msg::Clicked("new-tab"));
            ui.toolbar_button("overview", Icon::TabOverview).on_click(Msg::Clicked("overview"));
        });
        ui.toolbar_button("done", Icon::Check).label("Done").prominent().on_click(Msg::Clicked("done"));
    })
    .height(layout.bar_height)
    .gap(layout.capsule_gap)
    .padding_x(layout.capsule_gap)
    .fill(ColorRole::WindowBackground);
}

fn heading(ui: &mut Ui<Msg>, text: &str) {
    ui.label(text).text_role(TextRole::Headline).secondary();
}

fn push_buttons(ui: &mut Ui<Msg>) {
    heading(ui, "Push buttons");
    for (name, size) in SIZES {
        ui.row(name, |ui| {
            ui.element("name").width(80.0).children(|ui| {
                ui.label(name).secondary().text_role(TextRole::Callout);
            });
            ui.button("push").label("Button").size(size).on_click(Msg::Clicked("push"));
            ui.button("default")
                .label("Default")
                .size(size)
                .default_button()
                .on_click(Msg::Clicked("default"));
            ui.button("destructive")
                .label("Delete")
                .size(size)
                .destructive()
                .on_click(Msg::Clicked("delete"));
            ui.button("erase")
                .label("Erase")
                .size(size)
                .destructive()
                .prominent()
                .on_click(Msg::Clicked("erase"));
            ui.button("disabled").label("Disabled").size(size).enabled(false);
            ui.button("icon").icon(Icon::Gear).size(size).on_click(Msg::Clicked("icon"));
            ui.button("both")
                .icon(Icon::DownloadSimple)
                .label("Download")
                .size(size)
                .on_click(Msg::Clicked("both"));
        })
        .gap(8.0);
    }
}

fn glass_buttons(ui: &mut Ui<Msg>) {
    heading(ui, "Glass buttons");
    ui.row("glass-band", |ui| {
        // The stripes lie behind the buttons (absolute, filling the band).
        let stripes = ui
            .row("stripes", |ui| {
                for (i, color) in STRIPES.iter().enumerate() {
                    let stripe = ui.element(("stripe", i as u32)).width(BAND[0] / 5.0).height(BAND[1]).node();
                    ui.paint(stripe, PaintOp::Fill { color: (*color).into(), inset: 0.0 });
                }
            })
            .node();
        let style = ui.style_mut(stripes);
        style.position = Position::Absolute;
        style.inset.left = LengthPercentageAuto::length(0.0);
        style.inset.top = LengthPercentageAuto::length(0.0);
        ui.button("glass")
            .label("Glass")
            .size(ControlSize::Large)
            .glass(Level::CHROME)
            .on_click(Msg::Clicked("g"));
        ui.button("prominent")
            .label("Prominent")
            .size(ControlSize::Large)
            .glass(Level::CHROME)
            .prominent()
            .on_click(Msg::Clicked("gp"));
        ui.button("destructive")
            .label("Delete")
            .size(ControlSize::Large)
            .glass(Level::CHROME)
            .destructive()
            .on_click(Msg::Clicked("gd"));
        ui.button("icon")
            .icon(Icon::Share)
            .size(ControlSize::ExtraLarge)
            .glass(Level::CHROME)
            .on_click(Msg::Clicked("gi"));
        ui.button("xl")
            .icon(Icon::Play)
            .label("Play")
            .size(ControlSize::ExtraLarge)
            .glass(Level::CHROME)
            .prominent()
            .on_click(Msg::Clicked("gx"));
    })
    .width(BAND[0])
    .height(BAND[1])
    .gap(14.0)
    .padding_x(24.0);
}

fn other_buttons(ui: &mut Ui<Msg>) {
    heading(ui, "Icon, help and link");
    ui.row("other", |ui| {
        ui.button("trash").icon(Icon::Trash).borderless().on_click(Msg::Clicked("trash"));
        ui.button("more").icon(Icon::DotsThree).borderless().on_click(Msg::Clicked("more"));
        ui.button("pin")
            .icon(Icon::PushPin)
            .borderless()
            .size(ControlSize::Large)
            .on_click(Msg::Clicked("pin"));
        ui.help_button("help").on_click(Msg::Clicked("help"));
        ui.link("learn", "Learn more…").on_click(Msg::Clicked("link"));
        ui.link("record", "Jetzt aufnehmen").on_click(Msg::Clicked("record"));
        ui.button("remove").label("Entfernen").borderless().on_click(Msg::Clicked("remove"));
    })
    .gap(12.0);
}

fn window_button_styles(ui: &mut Ui<Msg>) {
    heading(ui, "Window buttons");
    ui.row("styles", |ui| {
        for (name, look) in [
            ("Golden Gate", WindowButtonStyle::Mac),
            ("Tahoe (flat)", WindowButtonStyle::MacFlat),
            ("Adwaita", WindowButtonStyle::Adwaita),
        ] {
            ui.column(name, |ui| {
                ui.window_buttons("lights").look(look);
                ui.label(name).text_role(TextRole::Footnote).secondary();
            })
            .gap(6.0)
            .align(Align::Start);
        }
        ui.column("fullscreen", |ui| {
            ui.window_buttons("lights").fullscreen(true);
            ui.label("Fullscreen").text_role(TextRole::Footnote).secondary();
        })
        .gap(6.0)
        .align(Align::Start);
    })
    .gap(32.0)
    .align(Align::Start);
}

pub fn page(ui: &mut Ui<Msg>, _state: &mut State) {
    toolbar(ui);
    ui.column("content", |ui| {
        push_buttons(ui);
        glass_buttons(ui);
        other_buttons(ui);
        window_button_styles(ui);
    })
    .grow(1.0)
    .gap(10.0)
    .padding(20.0)
    .fill(ColorRole::ContentBackground);
}

/// Where the pointer goes for a variant (pt from the target's centre), and whether it presses.
fn target(variant: &str) -> Option<(&'static str, bool, [f32; 2])> {
    let (path, press) = match variant {
        "hover-share-edge" => return Some(("toolbar/actions/share", false, [-12.0, -8.0])),
        "hover-share" => ("toolbar/actions/share", false),
        "hover-sidebar" => ("toolbar/sidebar", false),
        "hover-toolbar" => ("toolbar/nav/forward", false),
        "press-toolbar" => ("toolbar/nav/forward", true),
        "hover-lights" | "option" => ("lights/minimize", false),
        "hover-push" => ("content/Medium/push", false),
        "press-prominent" => ("content/Large/default", true),
        "hover-glass" => ("content/glass-band/glass", false),
        "press-glass" => ("content/glass-band/glass", true),
        "hover-link" => ("content/other/record", false),
        "press-link" => ("content/other/record", true),
        "press-text" => ("content/other/remove", true),
        _ => return None,
    };
    Some((path, press, [0.0, 0.0]))
}

/// Runs before frame `frame` (120 Hz): script input (`ui.push_input(..)`) or state changes for
/// captures; `state.variant` holds `--variant`.
pub fn script(ui: &mut Ui<Msg>, state: &mut State, frame: usize) {
    if frame != 2 {
        return;
    }
    if state.variant == "inactive" {
        ui.push_input(InputEvent::WindowFocused(false));
    }
    if state.variant == "option" {
        ui.push_input(InputEvent::Modifiers(Modifiers { alt: true, ..Modifiers::default() }));
    }
    if let Some((path, press, [dx, dy])) = target(&state.variant)
        && let Some(rect) = ui.rect_of(Ui::<Msg>::key_for(path))
    {
        let [x, y] = rect.center();
        ui.push_input(InputEvent::PointerMoved([x + dx, y + dy]));
        if press {
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        }
    }
}
