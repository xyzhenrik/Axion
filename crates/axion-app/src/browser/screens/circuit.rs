//! The Tor circuit popover on the kit (E8): it grows out of the circuit button in the address
//! field and lists the path of the site's circuit (this browser, guard, middle and exit relay,
//! the site) as a rail of dots, then New Tor Circuit for This Site and New Tor Identity. What it
//! shows is `crate::circuit_popover::CircuitView`, gathered anew every frame while it is open.

use axion_i18n::tr;
use axion_kit::{Align, ColorRole, Corner, Icon, PaintOp, Response, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::circuit_popover::{CircuitAction, CircuitView, RowKind};

/// What the popover sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Action(CircuitAction),
    Closed,
}

/// The popover as shown, and the key path of the button it grows out of.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: Option<(CircuitView, String)>,
}

pub(crate) fn state(b: &Browser) -> State {
    if !b.circuit_open {
        return State::default();
    }
    let ui = b.kit.ui_ref();
    let anchor = super::popovers::button_paths(ui, "circuit")
        .into_iter()
        .chain([super::toolbar::ADDRESS.to_owned()])
        .find(|p| ui.rect_of(Ui::<ScreenMsg>::key_for(p)).is_some_and(|r| r.w > 0.0));
    State { open: b.circuit_view().zip(anchor) }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Circuit(msg)
}

/// The popover's key.
pub(crate) const KEY: &str = "circuit-popover";

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, _window: &WindowView) {
    let Some((view, anchor)) = &s.open else { return };
    let d = ui.theme().theme.controls.dialogs.clone();
    let anchor = Response { key: Ui::<ScreenMsg>::key_for(anchor), ..Response::default() };
    let mut open = true;
    ui.popover(KEY, &mut open, &anchor, |ui| {
        ui.column("content", |ui| {
            ui.row("head", |ui| {
                let size = d.prompt_glyph;
                let n = ui.element("symbol").width(size).height(size).shrink(0.0).node();
                let ink = ColorRole::Accent.into();
                ui.paint(n, PaintOp::Icon { icon: Icon::Route, weight: Weight::Regular, size, color: ink });
                ui.label(&view.title).text_role(TextRole::Headline).shrink(1.0);
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
            if let Some(status) = &view.status {
                ui.label(status).text_role(TextRole::Subheadline).secondary().shrink(1.0);
            }
            ui.column("path", |ui| {
                for (i, row) in view.rows.iter().enumerate() {
                    ui.row(("hop", i), |ui| {
                        // The rail's dot (the line between dots is the column's gap).
                        let dot = d.list_glyph;
                        let n = ui.element("dot").width(dot).height(dot).shrink(0.0).node();
                        match (row.kind, &row.badge) {
                            (RowKind::Browser, _) => {
                                let ink = ColorRole::SecondaryLabel.into();
                                ui.paint(
                                    n,
                                    PaintOp::Icon {
                                        icon: Icon::Screen,
                                        weight: Weight::Regular,
                                        size: dot,
                                        color: ink,
                                    },
                                );
                            }
                            (RowKind::Site, _) => {
                                let ink = ColorRole::SecondaryLabel.into();
                                ui.paint(
                                    n,
                                    PaintOp::Icon {
                                        icon: Icon::Globe,
                                        weight: Weight::Regular,
                                        size: dot,
                                        color: ink,
                                    },
                                );
                            }
                            (RowKind::Relay, _) => {
                                ui.paint(
                                    n,
                                    PaintOp::Fill {
                                        color: ColorRole::Accent.into(),
                                        inset: d.line_gap / 2.0,
                                    },
                                );
                            }
                        }
                        if let Some(badge) = &row.badge {
                            ui.row("badge", |ui| {
                                ui.label(badge).text_role(TextRole::Caption1).emphasized();
                            })
                            .padding_x(d.line_gap)
                            .corner(Corner::Capsule)
                            .fill(ColorRole::Fill2);
                        }
                        ui.column("text", |ui| {
                            ui.label(&row.title).shrink(1.0);
                            if !row.detail.is_empty() {
                                ui.label(&row.detail).text_role(TextRole::Subheadline).secondary();
                            }
                        })
                        .shrink(1.0)
                        .min_width(0.0);
                    })
                    .gap(d.line_gap * 2.0)
                    .align(Align::Center);
                }
            })
            .gap(d.line_gap);
            ui.column("actions", |ui| {
                ui.button("new-circuit")
                    .label(tr("New Tor circuit for this site"))
                    .on_click(send(Msg::Action(CircuitAction::NewCircuit)));
                ui.label(tr("Your guard relay may not change")).text_role(TextRole::Subheadline).secondary();
                ui.button("new-identity")
                    .label(tr("New Tor identity"))
                    .on_click(send(Msg::Action(CircuitAction::NewIdentity)));
                ui.label(tr("Reloads every page that uses Tor")).text_role(TextRole::Subheadline).secondary();
            })
            .gap(d.line_gap)
            .align(Align::Start);
        })
        .width(d.wide_width - 2.0 * d.gap)
        .gap(d.gap)
        .align(Align::Stretch);
    });
    if !open {
        ui.send(send(Msg::Closed));
    }
}

impl Browser {
    pub(super) fn circuit_message(&mut self, msg: Msg) {
        match msg {
            Msg::Action(action) => self.circuit_popover_action(action),
            Msg::Closed => self.circuit_open = false,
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
    use crate::circuit_popover::CircuitRow;

    /// The path lists every hop under the button it grows out of.
    #[test]
    fn the_circuit_lists_its_hops() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Dark));
        let w = WindowView {
            size: Vec2::new(1000.0, 700.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&config.window),
        };
        let row = |kind, badge: Option<&str>, title: &str| CircuitRow {
            kind,
            badge: badge.map(str::to_owned),
            title: title.into(),
            detail: String::new(),
        };
        let circuit = CircuitView {
            title: "Circuit for example.com".into(),
            status: None,
            rows: vec![
                row(RowKind::Browser, None, "This browser"),
                row(RowKind::Relay, Some("DE"), "Germany (Guard)"),
                row(RowKind::Relay, Some("NL"), "Netherlands"),
                row(RowKind::Site, None, "example.com"),
            ],
        };
        let s = State { open: Some((circuit, "anchor".into())) };
        for t in [0.0, 0.2, 0.5, 1.0] {
            ui.frame(FrameInfo { viewport: [1000.0, 700.0], scale: 1.0, time: t }, |ui| {
                ui.element("anchor").width(40.0).height(30.0);
                view(ui, &s, &w);
            });
        }
        let paths = ui.key_paths();
        for hop in 0..4 {
            assert!(paths.iter().any(|p| p.ends_with(&format!("path/hop-{hop}"))), "{paths:?}");
        }
    }
}
