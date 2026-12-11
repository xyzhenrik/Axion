//! Gallery page `floating` (WP-C5): popovers, sheets, alerts, tooltips and the toast.
//!
//! Variants (`--variant`): `popover` (the downloads popover grown out of its glass button),
//! `sheet`, `alert`, `toast`, `tooltip` (the pointer resting on a toolbar button), `open`
//! (`--capture-sequence`: the popover morphing open at frame 10 and closing with Esc at frame
//! 100). A `-reduced` suffix turns Reduce Motion on (`open-reduced`: the cross-fade).

use axion_kit::controls::toast::ToastMessage;
use axion_kit::{
    Align, Chord, Icon, IconSize, InputEvent, Justify, Level, PaintOp, PointerButton, Rect, Response,
    TextRole, Ui,
};

use super::{Msg, State};

/// What this page binds its controls to (`state.floating`).
#[derive(Debug, Default)]
pub struct PageState {
    pub sheet: bool,
    pub alert: bool,
    pub toast: Option<ToastMessage<Msg>>,
    pub history: bool,
}

/// Bright blocks behind the panels, so their glass has something to show.
const BLOCKS: &[[f32; 4]] = &[
    [1.0, 0.55, 0.16, 1.0],
    [0.0, 0.53, 1.0, 1.0],
    [0.2, 0.78, 0.35, 1.0],
    [0.80, 0.19, 0.88, 1.0],
    [0.97, 0.97, 0.98, 1.0],
    [0.07, 0.07, 0.08, 1.0],
];

/// Seconds the `tooltip` variant runs before it may settle.
const TOOLTIP_RUN: f32 = 1.2;

const FILES: &[(&str, &str)] = &[
    ("axion-0.4.1-x86_64.tar.zst", "182 MB — Done"),
    ("Golden Gate wallpaper.heic", "14.2 MB — Done"),
    ("Liquid Glass notes.pdf", "3.1 of 8.4 MB — 2 s left"),
];

fn glass_button(ui: &mut Ui<Msg>, key: &'static str, icon: Icon, tip: &str) -> Response {
    ui.element(key)
        .width(36.0)
        .height(36.0)
        .circle()
        .glass(Level::CHROME)
        .bounce()
        .on_click(Msg::Clicked(key))
        .justify(Justify::Center)
        .align(Align::Center)
        .tooltip(tip)
        .children(|ui| {
            ui.icon(icon).icon_size(IconSize::Toolbar);
        })
        .response()
}

pub fn page(ui: &mut Ui<Msg>, state: &mut State) {
    // The gallery stops building once nothing moves; a moving value carries it through the
    // tooltip delay.
    if state.variant.starts_with("tooltip") && ui.time() < TOOLTIP_RUN {
        let now = ui.time();
        let _ = ui.animated("clock", now, axion_kit::MotionToken::Layout);
    }
    let s = &mut state.floating;
    ui.row("toolbar", |ui| {
        let downloads = glass_button(ui, "downloads", Icon::DownloadCircle, "Show Downloads");
        ui.popover_for("downloads-popover", &downloads, |ui| {
            ui.row("header", |ui| {
                ui.label("Downloads").text_role(TextRole::Headline);
                ui.spacer();
                ui.link("clear", "Clear").on_click(Msg::Clicked("clear"));
            });
            for (i, (name, detail)) in FILES.iter().enumerate() {
                ui.row(("file", i as u32), |ui| {
                    ui.icon(Icon::File).icon_size(IconSize::Toolbar);
                    ui.column("text", |ui| {
                        ui.label(name);
                        ui.label(detail).text_role(TextRole::Subheadline).secondary();
                    });
                })
                .gap(10.0)
                .height(44.0);
            }
        });
        ui.spacer();
        glass_button(ui, "shields", Icon::ShieldCheck, "Shields: 12 trackers blocked on this page");
        glass_button(ui, "share", Icon::Share, "Share");
    })
    .padding(8.0)
    .gap(8.0);

    ui.row("body", |ui| {
        ui.column("buttons", |ui| {
            if ui.button("sheet").label("Show Sheet…").clicked() {
                s.sheet = true;
            }
            if ui.button("alert").label("Show Alert…").clicked() {
                s.alert = true;
            }
            if ui.button("toast").label("Show Toast").clicked() {
                s.toast = Some(
                    ToastMessage::new("Download finished")
                        .icon(Icon::DownloadCircle)
                        .action("Show", Msg::Clicked("show-download")),
                );
            }
        })
        .gap(10.0)
        .padding(20.0);
        ui.row("canvas", |ui| {
            for (i, &color) in BLOCKS.iter().enumerate() {
                let block = ui.element(("block", i as u32)).grow(1.0).fill_height().node();
                ui.paint(block, PaintOp::Fill { color: color.into(), inset: 0.0 });
            }
        })
        .grow(1.0)
        .fill_height()
        .clip()
        .corner(axion_kit::Corner::Radius(12.0));
    })
    .grow(1.0)
    .padding(8.0)
    .align(Align::Stretch);

    let history = &mut s.history;
    let sheet_open = &mut s.sheet;
    let mut close = false;
    ui.sheet("clear-sheet", sheet_open, |ui| {
        ui.column("content", |ui| sheet_content(ui, history, &mut close)).gap(6.0);
    });
    if close {
        s.sheet = false;
    }

    ui.alert("clear-alert", &mut s.alert, |a| {
        a.icon(Icon::Warning);
        a.title("Clear all browsing history?");
        a.message("This removes the history of every account on this device. You can't undo this.");
        a.button("Clear History").destructive().on_click(Msg::Clicked("cleared"));
        a.button("Cancel").cancel();
    });

    ui.toast("toast", &mut s.toast);
}

fn sheet_content(ui: &mut Ui<Msg>, history: &mut bool, close: &mut bool) {
    ui.label("Clear Browsing Data").text_role(TextRole::Headline);
    ui.label("Clearing removes the history, cookies and other website data of the chosen time range.")
        .secondary()
        .max_width(380.0);
    ui.row("range", |ui| {
        ui.label("Time range:").width(110.0);
        ui.label("the last hour").emphasized();
    })
    .padding_y(12.0);
    ui.row("actions", |ui| {
        ui.spacer();
        if ui.button("cancel").label("Cancel").clicked() {
            *close = true;
        }
        if ui.button("clear").label("Clear History").default_button().clicked() {
            *history = true;
            *close = true;
        }
    })
    .gap(8.0);
}

fn rect(ui: &Ui<Msg>, path: &str) -> Rect {
    ui.rect_of(Ui::<Msg>::key_for(path)).unwrap_or_default()
}

fn click(ui: &mut Ui<Msg>, p: [f32; 2]) {
    ui.push_input(InputEvent::PointerMoved(p));
    ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
    ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
}

fn key(ui: &mut Ui<Msg>, name: &str) {
    let chord: Chord = name.parse().expect("chord literals of this page are valid");
    ui.push_input(InputEvent::Key { chord, pressed: true });
}

pub fn script(ui: &mut Ui<Msg>, state: &mut State, frame: usize) {
    let variant = state.variant.clone();
    let (base, reduced) = match variant.strip_suffix("-reduced") {
        Some(base) => (base, true),
        None => (variant.as_str(), false),
    };
    if frame == 0 && reduced {
        let mut theme = ui.theme().clone();
        theme.motion.reduce.enabled = true;
        ui.set_theme(theme);
    }
    match (base, frame) {
        ("popover", 2) | ("open", 10) => click(ui, rect(ui, "toolbar/downloads").center()),
        ("open", 100) => key(ui, "Escape"),
        ("sheet", 2) => click(ui, rect(ui, "body/buttons/sheet").center()),
        ("alert", 2) => click(ui, rect(ui, "body/buttons/alert").center()),
        ("toast", 2) => click(ui, rect(ui, "body/buttons/toast").center()),
        ("tooltip", 2) => ui.push_input(InputEvent::PointerMoved(rect(ui, "toolbar/shields").center())),
        _ => {}
    }
}
