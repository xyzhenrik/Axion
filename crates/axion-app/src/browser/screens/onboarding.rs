//! The welcome tour as a modal screen of the browser window (like Settings and Passwords, user
//! decision 2, docs/macos/decisions.md): one large panel centred over the dimmed window, built by
//! `crate::onboarding` with its own messages (`Ui::with_own_messages`). While it is open the kit
//! has the keyboard (`Browser::kit_modal`); an idle panel builds nothing.

use axion_config::{Action, Chord, Config};
use axion_kit::Ui;

use super::{Browser, Msg, WindowView};
use crate::onboarding::Tour;

/// What makes the panel build again: whether it is open, and its version (every message of its
/// own and everything the browser tells it).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: bool,
    pub version: u64,
}

pub(crate) fn state(b: &Browser) -> State {
    let open = b.onboarding.is_open();
    State { open, version: if open { b.onboarding.version() } else { 0 } }
}

pub(crate) fn view(ui: &mut Ui<Msg>, s: &State, tour: &mut Tour, config: &mut Config, w: &WindowView) {
    if !s.open {
        return;
    }
    let ((), messages) = ui.with_own_messages(|ui| tour.view(ui, config, w.size));
    tour.post(messages);
}

impl Browser {
    /// After a kit frame: the panel's messages and what its bindings wrote. Returns whether it
    /// had any (the kit builds again).
    pub(super) fn onboarding_after_kit(&mut self) -> bool {
        let messages = self.onboarding.take_posted();
        let mut handled = !messages.is_empty();
        for msg in messages {
            for outcome in self.onboarding.message(msg) {
                self.onboarding_outcome(outcome);
            }
        }
        // A change made while the card was built (the layout cards write the config at once)
        // must lay the chrome behind the modal out again and rebuild the kit in this frame:
        // without the pass the old bars stay until something else wakes the window.
        for outcome in self.onboarding.take_outcomes() {
            handled = true;
            self.onboarding_outcome(outcome);
        }
        handled
    }

    /// A key no kit widget used while the tour is open: Enter and the arrows are its own, and
    /// (but for Quit) nothing else works, as the panel is modal. Returns whether it was taken.
    pub(super) fn onboarding_key(&mut self, chord: &Chord) -> bool {
        if !self.onboarding.is_open() {
            return false;
        }
        match self.onboarding.key(chord) {
            Some(outcomes) => {
                for outcome in outcomes {
                    self.onboarding_outcome(outcome);
                }
            }
            None if self.keymap.action_for(chord) == Some(Action::Quit) => return false,
            None => {}
        }
        self.kit.invalidate();
        true
    }
}
