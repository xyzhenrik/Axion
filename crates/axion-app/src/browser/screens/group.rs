//! The tab group sheet on the kit (E8): New Tab Group / Rename Group as an alert with the name
//! field and a row of colour dots (the chosen one ringed with a check), Save and Cancel.

use axion_i18n::tr;
use axion_kit::{Align, ColorRole, Corner, Icon, Ink, PaintOp, Sense, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::group_sheet::{GroupSheetAction, GroupSheetPurpose};
use crate::tabs::GroupColor;

/// What the sheet sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Action(GroupSheetAction),
}

/// The sheet as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// The title (`None`: closed).
    pub title: Option<String>,
    pub name: String,
    pub color: Option<GroupColor>,
}

pub(crate) fn state(b: &Browser) -> State {
    let g = &b.group_sheet;
    let title = g.purpose().map(|p| match p {
        GroupSheetPurpose::New(_) => tr("New Tab Group").to_owned(),
        GroupSheetPurpose::Edit(_) => tr("Rename Group").to_owned(),
    });
    State { name: g.raw_name().to_owned(), color: title.as_ref().map(|_| g.color()), title }
}

fn send(action: GroupSheetAction) -> ScreenMsg {
    ScreenMsg::Group(Msg::Action(action))
}

/// The sheet's key.
pub(crate) const KEY: &str = "group-sheet";

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    let Some(title) = s.title.clone() else { return };
    let a = ui.theme().theme.controls.alert.clone();
    let d = ui.theme().theme.controls.dialogs.clone();
    let width = a.width - 2.0 * a.text_inset;
    let chosen = s.color;
    let name = &mut s.name;
    let mut open = true;
    let mut save = false;
    ui.alert(KEY, &mut open, |al| {
        al.title(&title);
        al.accessory(|ui| {
            ui.column("accessory", |ui| {
                ui.text_field("name", name)
                    .placeholder(tr("Group Name"))
                    .on_submit(send(GroupSheetAction::Save))
                    .fill_width();
                ui.row("colors", |ui| {
                    for (i, color) in GroupColor::ALL.into_iter().enumerate() {
                        let size = d.color_dot;
                        let mut dot = ui
                            .element(("color", i))
                            .width(size)
                            .height(size)
                            .corner(Corner::Capsule)
                            .sense(Sense::CLICK);
                        let n = dot.node();
                        let ink = Ink::Rgba(axion_kit::rgba(color.color()));
                        dot.ui().paint(n, PaintOp::Fill { color: ink, inset: 0.0 });
                        if chosen == Some(color) {
                            let white = ColorRole::OnAccent.into();
                            let glyph = d.color_check;
                            dot.ui().paint(
                                n,
                                PaintOp::Icon {
                                    icon: Icon::Check,
                                    weight: Weight::Bold,
                                    size: glyph,
                                    color: white,
                                },
                            );
                        }
                        drop(dot.on_click(send(GroupSheetAction::Color(color))));
                    }
                })
                .gap(d.line_gap)
                .align(Align::Center);
            })
            .width(width)
            .gap(a.text_gap * 2.0);
        });
        save = al.button(tr("Save")).clicked();
        al.button(tr("Cancel")).cancel();
    });
    if save {
        ui.send(send(GroupSheetAction::Save));
    } else if !open {
        ui.send(send(GroupSheetAction::Cancel));
    }
    let field = Ui::<ScreenMsg>::key_for(&format!("{KEY}/text/accessory/name"));
    if ui.focused().is_none() && ui.rect_of(field).is_some() {
        ui.set_focus(Some(field));
    }
}

impl Browser {
    /// The name field after a kit frame.
    pub(super) fn group_after_kit(&mut self, s: &State) {
        if s.title.is_some() && self.group_sheet.is_open() {
            self.group_sheet.set_name(&s.name);
        }
    }

    pub(super) fn group_message(&mut self, msg: Msg) {
        let Msg::Action(action) = msg;
        self.group_sheet_action(action);
        self.kit.invalidate();
    }
}
