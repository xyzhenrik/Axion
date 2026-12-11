//! The print sheet on the kit (E8, spec §3.8; macOS's print sheet, cut to Save as PDF): the
//! page's title, then a form with the paper (pop-up), the orientation (segmented), the margins
//! (pop-up), the scale (stepper) and two check boxes, and Cancel / Save as PDF… at the bottom
//! right. A change goes into `[print]` at once (kept for the next time).

use axion_i18n::tr;
use axion_kit::{Align, ColorRole, Icon, PaintOp, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::print_dialog::{MARGINS, PAPERS, SCALE_MAX, SCALE_MIN, SCALE_STEP, margin_name, paper_name};

/// The sheet's choices (indices into `PAPERS` and `MARGINS`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Choices {
    pub paper: usize,
    pub landscape: bool,
    pub margins: usize,
    pub scale: u32,
    pub backgrounds: bool,
    pub header_footer: bool,
}

/// What the sheet sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Changed(Choices),
    Save,
    Cancel,
}

/// The sheet as shown (`page`: the page's title; `None` while closed).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub page: Option<String>,
    pub choices: Choices,
}

pub(crate) fn state(b: &Browser) -> State {
    let p = &b.config.print;
    State {
        page: b.print_dialog.page().map(str::to_owned),
        choices: Choices {
            paper: PAPERS.iter().position(|&x| x == p.paper).unwrap_or(0),
            landscape: p.landscape,
            margins: MARGINS.iter().position(|&x| x == p.margins).unwrap_or(0),
            scale: p.scale_percent,
            backgrounds: p.backgrounds,
            header_footer: p.header_footer,
        },
    }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Print(msg)
}

/// The sheet's key.
pub(crate) const KEY: &str = "print-sheet";

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, window: &WindowView) {
    let mut open = s.page.is_some();
    let page = s.page.clone().unwrap_or_default();
    let before = s.choices;
    let mut c = s.choices;
    let d = ui.theme().theme.controls.dialogs.clone();
    let sh = ui.theme().theme.controls.sheet.clone();
    let width = d.print_width.min(window.size.x - 2.0 * (sh.inset + sh.padding)).max(0.0);
    ui.sheet(KEY, &mut open, |ui| {
        ui.column("body", |ui| {
            ui.row("head", |ui| {
                let size = d.icon_size;
                let n = ui.element("icon").width(size).height(size).shrink(0.0).node();
                let ink = ColorRole::Accent.into();
                ui.paint(
                    n,
                    PaintOp::Icon { icon: Icon::Download, weight: Weight::Regular, size, color: ink },
                );
                ui.column("titles", |ui| {
                    ui.label(tr("Save as PDF")).text_role(TextRole::Headline);
                    ui.label(&page).text_role(TextRole::Subheadline).secondary().shrink(1.0);
                })
                .shrink(1.0)
                .min_width(0.0);
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
            let papers: Vec<&str> = PAPERS.iter().map(|&p| paper_name(p)).collect();
            let margins: Vec<&str> = MARGINS.iter().map(|&m| margin_name(m)).collect();
            let orientations = [tr("Portrait"), tr("Landscape")];
            ui.form_section("options", |ui| {
                ui.form_row("paper", tr("Paper"), |ui| {
                    ui.popup("paper", &mut c.paper, &papers);
                });
                ui.form_row("orientation", tr("Orientation"), |ui| {
                    let mut i = usize::from(c.landscape);
                    ui.segmented("orientation", &mut i, &orientations);
                    c.landscape = i == 1;
                });
                ui.form_row("margins", tr("Margins"), |ui| {
                    ui.popup("margins", &mut c.margins, &margins);
                });
                ui.form_row("scale", tr("Scale"), |ui| {
                    ui.label(&format!("{}%", c.scale));
                    let mut scale = c.scale as f32;
                    let range = SCALE_MIN as f32..=SCALE_MAX as f32;
                    ui.stepper("scale", &mut scale, range, SCALE_STEP as f32);
                    c.scale = scale.round() as u32;
                });
            });
            ui.form_section("extras", |ui| {
                ui.form_switch("backgrounds", tr("Backgrounds"), &mut c.backgrounds);
                ui.form_switch("header-footer", tr("Header and footer"), &mut c.header_footer);
            });
            ui.row("buttons", |ui| {
                ui.spacer();
                ui.button("cancel").label(tr("Cancel")).on_click(send(Msg::Cancel));
                ui.button("save").label(tr("Save as PDF…")).default_button().on_click(send(Msg::Save));
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
        })
        .width(width)
        .gap(d.gap)
        .align(Align::Stretch);
    });
    if c != before {
        ui.send(send(Msg::Changed(c)));
    }
    if s.page.is_some() && !open {
        ui.send(send(Msg::Cancel));
    }
}

impl Browser {
    pub(super) fn print_message(&mut self, msg: Msg) {
        match msg {
            Msg::Changed(c) => {
                let p = &mut self.config.print;
                p.paper = PAPERS.get(c.paper).copied().unwrap_or(p.paper);
                p.landscape = c.landscape;
                p.margins = MARGINS.get(c.margins).copied().unwrap_or(p.margins);
                p.scale_percent = c.scale.clamp(SCALE_MIN, SCALE_MAX);
                p.backgrounds = c.backgrounds;
                p.header_footer = c.header_footer;
                self.config_dirty_since.get_or_insert_with(std::time::Instant::now);
            }
            Msg::Save => self.print_save(),
            Msg::Cancel => self.close_print(),
        }
        self.kit.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use axion_config::Config;
    use axion_kit::controls::window_buttons::WindowButtonColors;
    use axion_kit::{FrameInfo, KitTheme};
    use glam::Vec2;

    use super::*;

    /// The sheet shows every option; its buttons are there.
    #[test]
    fn the_print_sheet_lists_the_options() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let w = WindowView {
            size: Vec2::new(1000.0, 700.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&config.window),
        };
        let s = State { page: Some("A page".into()), choices: Choices { scale: 100, ..Choices::default() } };
        for t in [0.0, 0.2, 0.5, 1.0] {
            ui.frame(FrameInfo { viewport: [1000.0, 700.0], scale: 1.0, time: t }, |ui| view(ui, &s, &w));
        }
        let paths = ui.key_paths();
        for key in ["paper", "orientation", "margins", "scale", "backgrounds", "header-footer", "save"] {
            assert!(paths.iter().any(|p| p.starts_with(KEY) && p.contains(key)), "{key}: {paths:?}");
        }
        assert!(ui.drain_messages().next().is_none(), "nothing changes by itself");
    }
}
