//! The Add Account sheet on the kit (E8): an alert with the new account's picture (or a person
//! symbol), Choose Photo… / Remove Photo, the name field, why the last try failed, and Add and
//! Switch / Cancel.

use axion_i18n::tr;
use axion_kit::{Align, ColorRole, Corner, Icon, PaintOp, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::accounts::SheetAction;

/// What the sheet sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Action(SheetAction),
}

/// The sheet as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: bool,
    pub name: String,
    pub error: Option<String>,
    /// The chosen picture's kit image.
    pub photo: Option<u64>,
}

/// The kit image id of the new account's picture.
const PHOTO_ID: u64 = 0xACC0_0000_0000_0001;

pub(crate) fn state(b: &Browser) -> State {
    let s = &b.add_account;
    State {
        open: s.is_open(),
        name: s.raw_name().to_owned(),
        error: s.error().map(str::to_owned),
        photo: s.photo().map(|_| PHOTO_ID),
    }
}

/// Registers the chosen picture with the kit (again when it changed).
pub(crate) fn register_images(b: &mut Browser) {
    if let Some((view, _)) = b.add_account.photo() {
        let view = view.clone();
        let srgb = view.texture().format().is_srgb();
        b.kit.set_image(PHOTO_ID, view, srgb);
    }
}

fn send(action: SheetAction) -> ScreenMsg {
    ScreenMsg::Account(Msg::Action(action))
}

/// The sheet's key.
pub(crate) const KEY: &str = "add-account";

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    if !s.open {
        return;
    }
    let a = ui.theme().theme.controls.alert.clone();
    let d = ui.theme().theme.controls.dialogs.clone();
    let width = a.width - 2.0 * a.text_inset;
    let (photo, error) = (s.photo, s.error.clone());
    let name = &mut s.name;
    let mut open = true;
    let mut create = false;
    ui.alert(KEY, &mut open, |al| {
        al.accessory(|ui| {
            let size = a.icon_size;
            let mut preview = ui.element("preview").width(size).height(size).corner(Corner::Capsule);
            let n = preview.node();
            match photo {
                Some(id) => preview.ui().paint(n, PaintOp::Image { id, opacity: 1.0 }),
                None => {
                    preview.ui().paint(n, PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 });
                    let glyph = d.icon_size;
                    let ink = ColorRole::Accent.into();
                    preview.ui().paint(
                        n,
                        PaintOp::Icon {
                            icon: Icon::PersonAdd,
                            weight: Weight::Regular,
                            size: glyph,
                            color: ink,
                        },
                    );
                }
            }
        });
        al.title(tr("Add Account"));
        al.message(&format!(
            "{}\n{}",
            tr("Its own tabs, history, passwords and settings."),
            tr("A password can be set later in Account Settings.")
        ));
        al.accessory(|ui| {
            ui.column("form", |ui| {
                ui.row("photo", |ui| {
                    ui.button("choose").label(tr("Choose Photo…")).on_click(send(SheetAction::ChoosePhoto));
                    if photo.is_some() {
                        ui.button("remove")
                            .label(tr("Remove Photo"))
                            .on_click(send(SheetAction::RemovePhoto));
                    }
                })
                .gap(d.line_gap)
                .align(Align::Center);
                ui.text_field("name", name)
                    .placeholder(tr("Name"))
                    .on_submit(send(SheetAction::Create))
                    .fill_width();
                if let Some(error) = &error {
                    ui.label(error).text_role(TextRole::Subheadline).color(ColorRole::Destructive);
                }
            })
            .width(width)
            .gap(a.text_gap);
        });
        create = al.button(tr("Add and Switch")).clicked();
        al.button(tr("Cancel")).cancel();
    });
    if create {
        ui.send(send(SheetAction::Create));
    } else if !open {
        ui.send(send(SheetAction::Cancel));
    }
    let field = Ui::<ScreenMsg>::key_for(&format!("{KEY}/text/form/name"));
    if ui.focused().is_none() && ui.rect_of(field).is_some() {
        ui.set_focus(Some(field));
    }
}

impl Browser {
    /// The name field after a kit frame.
    pub(super) fn account_after_kit(&mut self, s: &State) {
        if s.open && self.add_account.is_open() {
            self.add_account.set_name(&s.name);
        }
    }

    pub(super) fn account_message(&mut self, msg: Msg) {
        let Msg::Action(action) = msg;
        self.add_account_action(action);
        self.kit.invalidate();
    }
}
