//! The tab bar on the kit (E2, spec §4.3): empty until E2 moves the Separate and Compact tab
//! bars here. See `super` for how an area is written; the old tab row still draws meanwhile.

use axion_kit::Ui;

use super::{Browser, Msg as ScreenMsg, WindowView};

/// The tab bar's own messages.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {}

/// What the tab bar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {}

pub(crate) fn state(_b: &Browser) -> State {
    State {}
}

pub(crate) fn view(_ui: &mut Ui<ScreenMsg>, _s: &State, _window: &WindowView) {}

impl Browser {
    pub(super) fn tab_bar_message(&mut self, msg: Msg) {
        match msg {}
    }
}
