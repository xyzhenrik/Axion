//! Gallery page `choice` (WP-C3): segmented controls, pop-up buttons, menus, context menus,
//! submenus.
//!
//! Variants (`--variant`): `context` (a context menu with a submenu open), `popup` (a form
//! pop-up open over its button), `toolbar` (a toolbar pop-up open over its glass),
//! `pulldown` (a pull-down menu under a glass button), `drag` (the toolbar segmented lens
//! being dragged), `form-drag` (the form segmented control's selection pressed and dragged:
//! the lens over the labels), `form-hold` (pressed and held still), `keys` (a context menu driven from the keyboard, type-select), `open`
//! (`--capture-sequence`: the context menu popping in about the click, then the toolbar menu
//! about its button).

use axion_kit::{
    Align, Chord, Icon, IconSize, InputEvent, Justify, Level, PaintOp, PointerButton, Rect, Sense, Ui,
};

use super::{Msg, State};

/// What this page binds its controls to (`state.choice`).
#[derive(Debug, Default)]
pub struct PageState {
    pub view: usize,
    pub layout: usize,
    pub size: usize,
    pub engine: usize,
    pub zoom: usize,
    pub sort: usize,
    pub reader: bool,
    pub sidebar: bool,
}

const ENGINES: &[&str] = &["Google", "DuckDuckGo", "Kagi", "Ecosia", "Startpage"];
const ZOOMS: &[&str] = &["75 %", "100 %", "125 %", "150 %"];
const SORTS: &[&str] = &["Name", "Date Added", "Size", "Kind"];

/// Bright blocks behind the menus, so their glass has something to show.
const BLOCKS: &[[f32; 4]] = &[
    [1.0, 0.55, 0.16, 1.0],
    [0.0, 0.53, 1.0, 1.0],
    [0.2, 0.78, 0.35, 1.0],
    [0.80, 0.19, 0.88, 1.0],
    [0.97, 0.97, 0.98, 1.0],
    [0.07, 0.07, 0.08, 1.0],
];

/// A chord written as in the keymap (the page only uses valid literals).
fn chord(s: &str) -> Chord {
    s.parse().expect("chord literals of this page are valid")
}

pub fn page(ui: &mut Ui<Msg>, state: &mut State) {
    let s = &mut state.choice;
    ui.row("toolbar", |ui| {
        ui.segmented("layout", &mut s.layout, &[])
            .icons(&[Icon::SquaresFour, Icon::List, Icon::Sidebar])
            .toolbar();
        ui.popup("zoom", &mut s.zoom, ZOOMS).toolbar();
        ui.spacer();
        let more = ui
            .element("more")
            .width(36.0)
            .height(36.0)
            .circle()
            .glass(Level::CHROME)
            .bounce()
            .on_click(Msg::Clicked("more"))
            .justify(Justify::Center)
            .align(Align::Center)
            .children(|ui| {
                ui.icon(Icon::PageMenu).icon_size(IconSize::Toolbar);
            })
            .response();
        ui.menu_for("more-menu", &more, |m| {
            m.item("New Tab Group").chord(&chord("Ctrl+Shift+N")).on_click(Msg::Clicked("group"));
            m.item("Bookmark All Tabs…").on_click(Msg::Clicked("bookmark"));
            m.separator();
            m.toggle("Show Sidebar", &mut s.sidebar);
            m.submenu("Sort Tabs By", |m| {
                for (i, name) in SORTS.iter().enumerate() {
                    if m.item(name).checked(s.sort == i).clicked() {
                        s.sort = i;
                    }
                }
            });
        });
    })
    .padding(8.0)
    .gap(8.0);

    ui.row("body", |ui| {
        ui.column("form", |ui| {
            field(ui, "view", "View", |ui| {
                ui.segmented("control", &mut s.view, &["Day", "Week", "Month", "Year"]);
            });
            field(ui, "engine", "Search engine", |ui| {
                ui.popup("control", &mut s.engine, ENGINES);
            });
            field(ui, "size", "Small", |ui| {
                ui.segmented("control", &mut s.size, &["S", "M", "L"]).size(axion_kit::ControlSize::Small);
            });
            field(ui, "disabled", "Disabled", |ui| {
                ui.popup("control", &mut s.sort, SORTS).enabled(false);
            });
        })
        .gap(14.0)
        .padding(20.0);

        // A canvas to right-click: coloured blocks under the menus' glass.
        let canvas = ui
            .row("canvas", |ui| {
                for (i, &color) in BLOCKS.iter().enumerate() {
                    let block = ui.element(("block", i as u32)).grow(1.0).fill_height().node();
                    ui.paint(block, PaintOp::Fill { color: color.into(), inset: 0.0 });
                }
            })
            .grow(1.0)
            .fill_height()
            .sense(Sense::CLICK)
            .clip()
            .corner(axion_kit::Corner::Radius(12.0))
            .response();
        let reader = &mut s.reader;
        ui.context_menu("canvas-menu", &canvas, |m| {
            m.item("Open Link in New Tab").chord(&chord("Ctrl+Enter")).on_click(Msg::Clicked("open"));
            m.item("Open Link in New Window").on_click(Msg::Clicked("window"));
            m.item("Open in Private Window").enabled(false);
            m.separator();
            m.item("Copy Link").chord(&chord("Ctrl+c")).on_click(Msg::Clicked("copy"));
            m.submenu("Share", |m| {
                m.item("Copy Link");
                m.item("Mail").menu_icon(Icon::Share);
                m.item("Messages");
                m.item("Notes");
            });
            m.separator();
            m.header("Reading");
            m.toggle("Show Reader", reader);
            m.item("Inspect Element").chord(&chord("Ctrl+Shift+i")).on_click(Msg::Clicked("inspect"));
        });
    })
    .grow(1.0)
    .padding(8.0)
    .align(Align::Stretch);
}

/// A label and a control in a form row.
fn field(ui: &mut Ui<Msg>, key: &str, title: &str, control: impl FnOnce(&mut Ui<Msg>)) {
    ui.row(key, |ui| {
        ui.label(title).width(110.0);
        control(ui);
    })
    .gap(12.0);
}

fn rect(ui: &Ui<Msg>, path: &str) -> Rect {
    ui.rect_of(Ui::<Msg>::key_for(path)).unwrap_or_default()
}

fn move_to(ui: &mut Ui<Msg>, p: [f32; 2]) {
    ui.push_input(InputEvent::PointerMoved(p));
}

fn click(ui: &mut Ui<Msg>, button: PointerButton, p: [f32; 2]) {
    move_to(ui, p);
    ui.push_input(InputEvent::PointerButton { button, pressed: true });
    ui.push_input(InputEvent::PointerButton { button, pressed: false });
}

fn key(ui: &mut Ui<Msg>, name: &str) {
    ui.push_input(InputEvent::Key { chord: chord(name), pressed: true });
}

/// Points into the context menu's rows (row `i` of the menu or its submenu).
fn row_center(ui: &Ui<Msg>, panel: &str, i: u32) -> [f32; 2] {
    rect(ui, &format!("{panel}/row-{i}")).center()
}

pub fn script(ui: &mut Ui<Msg>, state: &mut State, frame: usize) {
    let variant = state.variant.clone();
    let canvas = rect(ui, "body/canvas");
    let context_at = [canvas.x + 0.30 * canvas.w, canvas.y + 40.0];
    let menu = "body/canvas-menu";
    match (variant.as_str(), frame) {
        ("context", 2) => click(ui, PointerButton::Secondary, context_at),
        ("context", 10) => {
            let p = row_center(ui, menu, 4);
            move_to(ui, [p[0] - 30.0, p[1]]);
        }
        ("context", 14) => {
            let p = row_center(ui, menu, 4);
            move_to(ui, [p[0] + 40.0, p[1] + 1.0]);
        }
        ("context", 20) => {
            let p = row_center(ui, &format!("{menu}/row-4/submenu"), 1);
            move_to(ui, p);
        }
        ("popup", 2) => click(ui, PointerButton::Primary, rect(ui, "body/form/engine/control").center()),
        ("popup", 10) => {
            let p = row_center(ui, "body/form/engine/control/menu", 3);
            move_to(ui, p);
        }
        ("toolbar", 2) => click(ui, PointerButton::Primary, rect(ui, "toolbar/zoom").center()),
        ("pulldown", 2) => click(ui, PointerButton::Primary, rect(ui, "toolbar/more").center()),
        ("pulldown", 60) => {
            let p = row_center(ui, "toolbar/more-menu", 3);
            move_to(ui, p);
        }
        ("drag", 2) => {
            let seg = rect(ui, "toolbar/layout");
            move_to(ui, [seg.x + 22.0, seg.center()[1]]);
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        }
        ("drag", 4..=40) => {
            let seg = rect(ui, "toolbar/layout");
            let t = (frame - 4) as f32 / 36.0;
            move_to(ui, [seg.x + 22.0 + t * 30.0, seg.center()[1]]);
        }
        ("form-drag" | "form-hold", 2) => {
            let seg = rect(ui, "body/form/view/control/segment-0");
            move_to(ui, seg.center());
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        }
        ("form-drag", 4..=40) => {
            let seg = rect(ui, "body/form/view/control/segment-0");
            let t = (frame - 4) as f32 / 36.0;
            move_to(ui, [seg.center()[0] + t * 0.6 * seg.w, seg.center()[1]]);
        }
        // Shift+F10 in the app; the page opens it with a secondary click.
        ("keys", 2) => click(ui, PointerButton::Secondary, context_at),
        ("keys", 8) => key(ui, "Down"),
        ("keys", 10) => key(ui, "Down"),
        ("keys", 14) => ui.push_input(InputEvent::Text("co".into())),
        ("open", 2) => click(ui, PointerButton::Secondary, context_at),
        ("open", 60) => key(ui, "Escape"),
        ("open", 70) => click(ui, PointerButton::Primary, rect(ui, "toolbar/zoom").center()),
        _ => {}
    }
}
