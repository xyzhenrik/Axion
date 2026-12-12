//! The browser's own alerts on the kit (E8, spec §3.8): the updater's question and its progress
//! (`crate::update_alert`), the restart notice, the GPU setting's and the History sheet's
//! confirmations. A plain question is an alert (the primary button on top); an update in
//! progress, with its bar or its log, is a sheet.

use axion_kit::{Align, ColorRole, PaintOp, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::update_alert::{AlertAction, AlertView, LOG_LINES, Tone};

/// What the alert sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Action(AlertAction),
}

/// The alert as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub view: Option<AlertView>,
}

pub(crate) fn state(b: &Browser) -> State {
    State { view: b.update_alert.view().cloned() }
}

fn send(action: AlertAction) -> ScreenMsg {
    ScreenMsg::Alert(Msg::Action(action))
}

/// The alert's key.
pub(crate) const KEY: &str = "browser-alert";

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, window: &WindowView) {
    let Some(v) = &s.view else { return };
    if v.show_log || v.progress.is_some() {
        sheet(ui, v, window);
    } else {
        alert(ui, v);
    }
}

fn alert(ui: &mut Ui<ScreenMsg>, v: &AlertView) {
    let mut open = true;
    let mut chosen = None;
    ui.alert(KEY, &mut open, |al| {
        if let Some(icon) = v.icon {
            al.icon_colored(icon, if v.error { ColorRole::Destructive } else { ColorRole::Label });
        }
        al.title(&v.title);
        let message = v.lines.iter().filter(|l| !l.is_empty()).cloned().collect::<Vec<_>>().join("\n\n");
        if !message.is_empty() {
            al.message(&message);
        }
        if let Some((text, tone)) = &v.primary {
            let mut b = al.button(text);
            if *tone == Tone::Destructive {
                b = b.destructive();
            }
            if b.clicked() {
                chosen = Some(AlertAction::Primary);
            }
        }
        if let Some(text) = &v.secondary {
            let b = al.button(text);
            let b = if v.dismissable { b.cancel() } else { b };
            if b.clicked() {
                chosen = Some(AlertAction::Secondary);
            }
        }
    });
    match chosen {
        Some(action) => ui.send(send(action)),
        None if !open => ui.send(send(AlertAction::Backdrop)),
        None => {}
    }
}

fn sheet(ui: &mut Ui<ScreenMsg>, v: &AlertView, window: &WindowView) {
    let d = ui.theme().theme.controls.dialogs.clone();
    let sh = ui.theme().theme.controls.sheet.clone();
    let width = d.wide_width.min(window.size.x - 2.0 * (sh.inset + sh.padding)).max(0.0);
    let mut open = true;
    ui.sheet_with(KEY, &mut open, false, |ui| {
        ui.column("body", |ui| {
            ui.row("head", |ui| {
                if let Some(icon) = v.icon {
                    let size = d.icon_size;
                    let color = if v.error { ColorRole::Destructive } else { ColorRole::Accent };
                    let n = ui.element("icon").width(size).height(size).shrink(0.0).node();
                    ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size, color: color.into() });
                }
                ui.label(&v.title).text_role(TextRole::Headline).shrink(1.0);
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
            for line in &v.lines {
                ui.label(line).shrink(1.0);
            }
            if v.progress.is_some() {
                ui.progress("progress", v.progress).fill_width();
            }
            if v.show_log {
                ui.column("log", |ui| {
                    let start = v.log.len().saturating_sub(LOG_LINES);
                    for line in &v.log[start..] {
                        ui.label(line).text_role(TextRole::Caption1).secondary().shrink(1.0);
                    }
                })
                .padding(d.line_gap * 2.0)
                .min_height(d.choice_height * 4.0)
                .corner(axion_kit::Corner::Radius(d.picker_thumb_radius))
                .fill(ColorRole::Fill2)
                .clip();
            }
            if let Some(status) = &v.status {
                ui.label(status).text_role(TextRole::Subheadline).secondary().shrink(1.0);
            }
            ui.row("buttons", |ui| {
                ui.spacer();
                if let Some(text) = &v.secondary {
                    ui.button("secondary").label(text).on_click(send(AlertAction::Secondary));
                }
                if let Some((text, tone)) = &v.primary {
                    let mut b = ui.button("primary").label(text).default_button();
                    if *tone == Tone::Destructive {
                        b = b.destructive();
                    }
                    b.on_click(send(AlertAction::Primary));
                }
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
        })
        .width(width)
        .gap(d.gap)
        .align(Align::Stretch);
    });
    if !open {
        if v.dismissable {
            ui.send(send(AlertAction::Backdrop));
        } else {
            // Not dismissable: it stays (Esc is ignored).
            ui.invalidate();
        }
    }
}

impl Browser {
    pub(super) fn alert_message(&mut self, msg: Msg) {
        let Msg::Action(action) = msg;
        if action == AlertAction::Backdrop && !self.update_alert.is_dismissable() {
            return;
        }
        self.update_alert_action(action);
        self.kit.invalidate();
    }
}
