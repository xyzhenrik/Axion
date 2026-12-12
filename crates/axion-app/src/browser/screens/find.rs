//! Find on Page on the kit (E8): a panel out of the address field with the search field, the
//! match count, Match Case, previous / next and Done. It stays while the page is clicked (only
//! Esc or Done close it); Return finds the next match, Shift+Return the previous one, and so do
//! Up/Down in the field. See `crate::find` for the search itself.

use axion_i18n::tr;
use axion_kit::{Align, Icon, Response, TextRole, Ui};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::find::FindAction;

/// What the bar sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Action(FindAction),
    /// Return in the field.
    Submit,
}

/// The bar as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: bool,
    pub text: String,
    pub count: String,
    pub match_case: bool,
}

pub(crate) fn state(b: &Browser) -> State {
    let f = &b.find;
    if !f.is_open() {
        return State::default();
    }
    State { open: true, text: f.text().to_owned(), count: f.count().to_owned(), match_case: f.match_case() }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Find(msg)
}

/// The bar's key, and its field's path.
pub(crate) const KEY: &str = "find-bar";
pub(crate) const FIELD: &str = "find-bar/content/field";

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    if !s.open {
        return;
    }
    let anchor = Ui::<ScreenMsg>::key_for(super::toolbar::ADDRESS);
    if ui.rect_of(anchor).is_none() {
        return;
    }
    let d = ui.theme().theme.controls.dialogs.clone();
    let (count, match_case) = (s.count.clone(), s.match_case);
    let text = &mut s.text;
    let anchor = Response { key: anchor, ..Response::default() };
    let mut open = true;
    ui.popover_sticky(KEY, &mut open, &anchor, |ui| {
        ui.row("content", |ui| {
            ui.search_field("field", text)
                .placeholder(tr("Find on Page"))
                .on_submit(send(Msg::Submit))
                .grow(1.0);
            ui.label(&count).text_role(TextRole::Subheadline).secondary();
            let case = ui.button("case").icon(Icon::TextSize).borderless().tooltip(tr("Match Case"));
            let case = if match_case { case.prominent() } else { case };
            case.on_click(send(Msg::Action(FindAction::ToggleMatchCase)));
            ui.button("previous")
                .icon(Icon::ChevronUp)
                .borderless()
                .tooltip(tr("Previous Match"))
                .on_click(send(Msg::Action(FindAction::Previous)));
            ui.button("next")
                .icon(Icon::ChevronDown)
                .borderless()
                .tooltip(tr("Next Match"))
                .on_click(send(Msg::Action(FindAction::Next)));
            ui.button("done").label(tr("Done")).on_click(send(Msg::Action(FindAction::Close)));
        })
        .width(d.wide_width)
        .gap(d.line_gap)
        .align(Align::Center);
    })
    .arrowless();
    if !open {
        ui.send(send(Msg::Action(FindAction::Close)));
    }
}

impl Browser {
    /// The field after a kit frame: a change searches.
    pub(super) fn find_after_kit(&mut self, s: &State) {
        if s.open && self.find.is_open() && s.text != self.find.text() {
            self.find.set_text(&s.text);
            self.find.update(&mut self.engine);
        }
    }

    pub(super) fn find_message(&mut self, msg: Msg) {
        match msg {
            Msg::Action(action) => self.find_action(action),
            // Return: the next match; Shift+Return: the previous one.
            Msg::Submit => self.find.step(&mut self.engine, !self.modifiers.shift),
        }
        self.kit.invalidate();
    }
}
