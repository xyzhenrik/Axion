//! The tab overview on the kit (E4, spec §4.5): empty until E4 moves it here. See `super` for
//! how an area is written; the old overview still draws meanwhile (above the kit).

use axion_kit::Ui;

use super::{Browser, Msg as ScreenMsg, WindowView};

/// The overview's own messages.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {}

/// What the overview shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {}

pub(crate) fn state(_b: &Browser) -> State {
    State {}
}

pub(crate) fn view(_ui: &mut Ui<ScreenMsg>, _s: &State, _window: &WindowView) {}

impl Browser {
    pub(super) fn overview_message(&mut self, msg: Msg) {
        match msg {}
    }
}
