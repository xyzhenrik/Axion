//! Gallery page `containers` (WP-C6): a System-Settings-like window built from the split view,
//! sidebar, scroll view, grouped form, picture pickers, accent dots and a list with hover
//! actions.
//!
//! Variants (`--variant`): `hover` hovers a list row (its actions show), `hover-sidebar` a sidebar row;
//! `scrolled` scrolls the pane (hard edge, overlay scrollbar); `rubber` pulls the pane past its
//! top; `select` clicks the Dark card and the Pink dot; `collapsed` slides the sidebar shut;
//! `drag` drags a list row (the drag source dims, a message is sent).

use axion_kit::controls::picker::{Hue, Picture, PictureSize, Swatch};
use axion_kit::controls::scroll::scroll_offset_of;
use axion_kit::{Align, ColorRole, ControlSize, Icon, IconSize, InputEvent, PointerButton, TextRole, Ui};

use super::{Msg, State};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Light,
    Dark,
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    Multicolor,
    #[default]
    Blue,
    Purple,
    Pink,
    Red,
    Orange,
    Yellow,
    Green,
    Graphite,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tabs {
    #[default]
    Separate,
    Compact,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Frame {
    #[default]
    Axion,
    System,
}

/// What this page binds its controls to (`state.containers`).
#[derive(Debug)]
pub struct PageState {
    pub pane: u32,
    pub mode: Mode,
    pub accent: Accent,
    pub glass: f32,
    pub tabs: Tabs,
    pub frame: Frame,
    pub tint: bool,
    pub borders: bool,
    pub exceptions: Vec<&'static str>,
}

impl Default for PageState {
    fn default() -> Self {
        Self {
            pane: 1,
            mode: Mode::Light,
            accent: Accent::Blue,
            glass: 0.5,
            tabs: Tabs::Separate,
            frame: Frame::Axion,
            tint: false,
            borders: true,
            exceptions: vec!["example.com", "news.example.org", "video.example.net", "shop.example.io"],
        }
    }
}

/// Sidebar sections: (key, header, items of (key, label, icon, tile hue, badge)).
type Item = (&'static str, &'static str, Icon, Hue, Option<&'static str>);
const SECTIONS: &[(&str, Option<&str>, &[Item])] = &[
    (
        "main",
        None,
        &[
            ("general", "General", Icon::Gear, Hue::Graphite, None),
            ("appearance", "Appearance", Icon::Moon, Hue::Indigo, None),
            ("tabs", "Tabs", Icon::SquaresFour, Hue::Blue, None),
            ("start", "Start Page", Icon::House, Hue::Orange, None),
            ("search", "Search", Icon::MagnifyingGlass, Hue::Teal, None),
        ],
    ),
    (
        "privacy",
        Some("Privacy"),
        &[
            ("privacy", "Privacy", Icon::Hand, Hue::Blue, None),
            ("shields", "Shields", Icon::ShieldCheck, Hue::Orange, None),
            ("passwords", "Passwords", Icon::Key, Hue::Graphite, None),
            ("sites", "Site Settings", Icon::Globe, Hue::Green, None),
        ],
    ),
    (
        "advanced",
        Some("Advanced"),
        &[
            ("performance", "Performance", Icon::Gauge, Hue::Red, None),
            ("languages", "Languages", Icon::Translate, Hue::Blue, None),
            ("downloads", "Downloads", Icon::DownloadSimple, Hue::Mint, Some("3")),
            ("extensions", "Extensions", Icon::PuzzlePiece, Hue::Purple, None),
        ],
    ),
];

const DOTS: [(Accent, Swatch, &str); 9] = [
    (Accent::Multicolor, Swatch::Multicolor, "Multicolor"),
    (Accent::Blue, Swatch::Hue(Hue::Blue), "Blue"),
    (Accent::Purple, Swatch::Hue(Hue::Purple), "Purple"),
    (Accent::Pink, Swatch::Hue(Hue::Pink), "Pink"),
    (Accent::Red, Swatch::Hue(Hue::Red), "Red"),
    (Accent::Orange, Swatch::Hue(Hue::Orange), "Orange"),
    (Accent::Yellow, Swatch::Hue(Hue::Yellow), "Yellow"),
    (Accent::Green, Swatch::Hue(Hue::Green), "Green"),
    (Accent::Graphite, Swatch::Hue(Hue::Graphite), "Graphite"),
];

fn sidebar(ui: &mut Ui<Msg>, s: &mut PageState) {
    ui.sidebar("sidebar", |ui| {
        // Search field stand-in (the real one is WP-C4's).
        ui.row("search", |ui| {
            ui.row("field", |ui| {
                ui.icon(Icon::MagnifyingGlass).color(ColorRole::SecondaryLabel);
                ui.label("Search").secondary();
            })
            .size(ControlSize::Large)
            .grow(1.0)
            .fill(ColorRole::Fill3)
            .padding_x(8.0)
            .gap(6.0);
        })
        .padding_x(10.0);
        ui.row("account", |ui| {
            ui.element("avatar")
                .width(36.0)
                .height(36.0)
                .circle()
                .fill(ColorRole::Fill1)
                .align(Align::Center)
                .justify(axion_kit::Justify::Center)
                .children(|ui| {
                    ui.icon(Icon::User).icon_size(IconSize::Toolbar).color(ColorRole::SecondaryLabel);
                });
            ui.column("who", |ui| {
                ui.label("Axion User").emphasized();
                ui.label("Local account").text_role(TextRole::Subheadline).secondary();
            })
            .gap(1.0);
        })
        .padding_x(18.0)
        .padding_y(10.0)
        .gap(10.0);
        ui.scroll_view("items", |ui| {
            let mut index = 0;
            for &(key, header, items) in SECTIONS {
                let mut section = ui.sidebar_section(key, |ui| {
                    for &(key, label, icon, hue, badge) in items {
                        let mut item = ui
                            .sidebar_item(key, label)
                            .icon_tile(icon, Swatch::Hue(hue))
                            .selected(s.pane == index);
                        if let Some(badge) = badge {
                            item = item.badge(badge);
                        }
                        if item.clicked() {
                            s.pane = index;
                        }
                        index += 1;
                    }
                });
                if let Some(header) = header {
                    section = section.header(header);
                }
                drop(section);
            }
        })
        .grow(1.0);
    })
    .fill_height();
}

fn pane(ui: &mut Ui<Msg>, s: &mut PageState) {
    ui.row("toolbar", |ui| {
        ui.glass_group("nav", |ui| {
            ui.toolbar_button("back", Icon::ChevronLeft);
            ui.toolbar_button("forward", Icon::ChevronRight);
        })
        .dividers();
        ui.label("Appearance").emphasized();
    })
    .height(52.0)
    .padding_x(12.0)
    .gap(12.0)
    .fill(ColorRole::ContentBackground);
    ui.scroll_view("content", |ui| {
        ui.form("form", |ui| {
            ui.form_section("look", |ui| {
                ui.form_row("appearance", "Appearance", |ui| {
                    ui.picture_picker("mode", &mut s.mode)
                        .option(Mode::Light, "Light", Picture::WindowLight)
                        .option(Mode::Dark, "Dark", Picture::WindowDark)
                        .option(Mode::Auto, "Auto", Picture::WindowAuto);
                })
                .align_top();
                ui.form_row("accent", "Colour", |ui| {
                    let mut dots = ui.accent_dots("dots", &mut s.accent);
                    for (value, swatch, name) in DOTS {
                        dots = dots.dot(value, swatch, name);
                    }
                })
                .align_top();
            });
            ui.form_section("glass", |ui| {
                ui.form_row("amount", "", |ui| {
                    ui.icon(Icon::GlassClear).color(ColorRole::SecondaryLabel);
                    ui.slider("slider", &mut s.glass, 0.0..=1.0).ticks(3).width(260.0);
                    ui.icon(Icon::GlassTinted).color(ColorRole::SecondaryLabel);
                });
            })
            .header("Liquid Glass")
            .note("From clear to tinted. Reduce Transparency makes it opaque.");
            ui.form_section("windows", |ui| {
                ui.form_row("tabs", "Tab layout", |ui| {
                    ui.picture_picker("tabs", &mut s.tabs)
                        .picture_size(PictureSize::Large)
                        .option(Tabs::Separate, "Separate", Picture::TabsSeparate)
                        .option(Tabs::Compact, "Compact", Picture::TabsCompact);
                })
                .align_top();
                ui.form_row("frame", "Window frame", |ui| {
                    ui.picture_picker("frame", &mut s.frame)
                        .option(Frame::Axion, "Axion", Picture::FrameAxion)
                        .option(Frame::System, "System", Picture::FrameSystem);
                })
                .align_top();
                ui.form_switch("tint", "Colour in tab bar", &mut s.tint);
                ui.form_switch("borders", "Show borders", &mut s.borders)
                    .subtitle("A thin outline around controls and panels.");
            })
            .header("Windows");
            let mut remove = None;
            ui.form_section("exceptions", |ui| {
                ui.list("sites", |ui| {
                    for (i, site) in s.exceptions.iter().enumerate() {
                        ui.list_row(*site, |ui| {
                            ui.icon(Icon::Globe).color(ColorRole::SecondaryLabel);
                            ui.label(site);
                            ui.spacer();
                            ui.label("Shields off").text_role(TextRole::Subheadline).secondary();
                        })
                        .hover_actions(|ui| {
                            if ui
                                .button("show")
                                .icon(Icon::MagnifyingGlass)
                                .borderless()
                                .size(ControlSize::Small)
                                .clicked()
                            {
                                ui.send(Msg::Clicked("show"));
                            }
                            if ui
                                .button("delete")
                                .icon(Icon::Trash)
                                .borderless()
                                .size(ControlSize::Small)
                                .clicked()
                            {
                                remove = Some(i);
                            }
                        })
                        .on_drag_start(Msg::Clicked("drag"));
                    }
                });
            })
            .header("Shields exceptions")
            .note("Hover a site for its actions; drag it out to share the address.");
            if let Some(i) = remove {
                s.exceptions.remove(i);
            }
        });
    })
    .hard_edge()
    .grow(1.0)
    .fill(ColorRole::ContentBackground);
}

pub fn page(ui: &mut Ui<Msg>, state: &mut State) {
    let collapsed = state.variant == "collapsed";
    let s = &mut state.containers;
    ui.split_view("settings", |ui| sidebar(ui, s)).trailing(|ui| pane(ui, s)).collapsed(collapsed).grow(1.0);
}

/// The centre of the key at `path` (last frame), shifted by the pane's scroll offset.
fn center(ui: &Ui<Msg>, path: &str) -> Option<[f32; 2]> {
    let offset = scroll_offset_of(ui, Ui::<Msg>::key_for("settings/trailing/content"));
    ui.rect_of(Ui::<Msg>::key_for(path)).filter(|r| r.w > 0.0).map(|r| {
        let [x, y] = r.center();
        if path.starts_with("settings/trailing/content/") { [x, y - offset] } else { [x, y] }
    })
}

fn click(ui: &mut Ui<Msg>, path: &str, frame: usize, at: usize) {
    if let Some(p) = center(ui, path) {
        if frame == at {
            ui.push_input(InputEvent::PointerMoved(p));
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        } else if frame == at + 1 {
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        }
    }
}

const FORM: &str = "settings/trailing/content/viewport/content/form";

pub fn script(ui: &mut Ui<Msg>, state: &mut State, frame: usize) {
    let rows = |site: &str| format!("{FORM}/exceptions/box/sites/{site}");
    match state.variant.as_str() {
        "hover" => {
            if frame == 3 {
                // The list sits low in the pane: scroll it into view first.
                if let Some(p) = center(ui, "settings/trailing/content") {
                    ui.push_input(InputEvent::PointerMoved(p));
                    ui.push_input(InputEvent::Scroll([0.0, 600.0]));
                    ui.push_input(InputEvent::ScrollEnd);
                }
            }
            if frame == 120
                && let Some(p) = center(ui, &rows("news.example.org"))
            {
                ui.push_input(InputEvent::PointerMoved(p));
            }
        }
        "hover-sidebar" => {
            // A flat sidebar row: the ordinary hover fill.
            if frame == 3
                && let Some(p) =
                    center(ui, "settings/leading/pane/sidebar/items/viewport/content/privacy/shields")
            {
                ui.push_input(InputEvent::PointerMoved(p));
            }
        }
        "scrolled" => {
            if frame == 3
                && let Some(p) = center(ui, "settings/trailing/content")
            {
                ui.push_input(InputEvent::PointerMoved(p));
                ui.push_input(InputEvent::Scroll([0.0, 120.0]));
            }
            // Keep the scrollbar on screen for the capture.
            if frame > 3 && frame.is_multiple_of(20) {
                let nudge = if frame.is_multiple_of(40) { 0.5 } else { -0.5 };
                ui.push_input(InputEvent::Scroll([0.0, nudge]));
            }
        }
        "rubber" => {
            if frame == 3
                && let Some(p) = center(ui, "settings/trailing/content")
            {
                ui.push_input(InputEvent::PointerMoved(p));
            }
            if (4..100).contains(&frame) {
                ui.push_input(InputEvent::Scroll([0.0, -4.0]));
            } else if frame >= 100 && frame.is_multiple_of(10) {
                ui.push_input(InputEvent::Scroll([0.0, -0.01]));
            }
        }
        "select" => {
            click(ui, &format!("{FORM}/look/box/appearance/controls/mode/option-1/frame/card"), frame, 3);
            click(ui, &format!("{FORM}/look/box/accent/controls/dots/dot-3/swatch"), frame, 8);
            click(ui, "settings/leading/pane/sidebar/items/viewport/content/privacy/shields", frame, 13);
        }
        "drag" => {
            if frame == 3
                && let Some(p) = center(ui, "settings/trailing/content")
            {
                ui.push_input(InputEvent::PointerMoved(p));
                ui.push_input(InputEvent::Scroll([0.0, 600.0]));
                ui.push_input(InputEvent::ScrollEnd);
            }
            if let Some(p) = center(ui, &rows("example.com")) {
                if frame == 120 {
                    ui.push_input(InputEvent::PointerMoved(p));
                    ui.push_input(InputEvent::PointerButton {
                        button: PointerButton::Primary,
                        pressed: true,
                    });
                } else if (121..140).contains(&frame) {
                    ui.push_input(InputEvent::PointerMoved([p[0] + (frame - 120) as f32 * 2.0, p[1]]));
                }
            }
        }
        _ => {}
    }
}
