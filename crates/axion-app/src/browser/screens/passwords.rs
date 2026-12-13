//! Passwords as a modal screen of the browser window (no window of its own: user decision,
//! docs/macos/decisions.md item 2): one large panel centred over the dimmed window, built by
//! `crate::passwords_panel` with its own messages (`Ui::with_own_messages`). While it is open
//! the kit has the keyboard (`Browser::kit_modal`); an idle panel builds nothing.

use axion_config::{Action, Chord};
use axion_kit::Ui;

use super::{Browser, Msg, WindowView};
use crate::passwords::Passwords;
use crate::passwords_panel::{self, PasswordsPanel};
use crate::settings::KeyUse;

/// What makes the panel build again: whether it is open, and its version (its own state and
/// the vault's).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: bool,
    pub version: u64,
}

pub(crate) fn state(b: &Browser) -> State {
    let open = b.passwords_panel.is_open();
    State { open, version: if open { b.passwords_panel.version(&b.passwords.borrow()) } else { 0 } }
}

pub(crate) fn view(
    ui: &mut Ui<Msg>,
    s: &State,
    panel: &mut PasswordsPanel,
    passwords: &Passwords,
    config: &mut axion_config::Config,
    w: &WindowView,
) {
    if !s.open {
        return;
    }
    let ((), messages) = ui.with_own_messages(|ui| panel.view(ui, passwords, config, w.size));
    panel.post(messages);
}

impl Browser {
    /// Before a kit frame: the site icons the panel shows, a file chooser's answer.
    pub(super) fn passwords_before_kit(&mut self) {
        let outcomes = self.passwords_panel.before_frame(
            &mut self.kit,
            &self.passwords.borrow(),
            &self.favicons,
            &self.config,
        );
        for outcome in outcomes {
            self.passwords_panel_outcome(outcome);
        }
    }

    /// After a kit frame: the panel's messages and what its bindings wrote. Returns whether it
    /// had messages (the kit builds again).
    pub(super) fn passwords_after_kit(&mut self) -> bool {
        let messages = self.passwords_panel.take_posted();
        let handled = !messages.is_empty();
        for msg in messages {
            let outcomes =
                self.passwords_panel.message(msg, &mut self.passwords.borrow_mut(), &mut self.config);
            for outcome in outcomes {
                self.passwords_panel_outcome(outcome);
            }
        }
        for outcome in self.passwords_panel.take_outcomes() {
            self.passwords_panel_outcome(outcome);
        }
        handled
    }

    /// A key no kit widget used while Passwords is open: its own, or (but for Quit) nothing,
    /// as the panel is modal. Returns whether it was taken.
    pub(super) fn passwords_key(&mut self, chord: &Chord) -> bool {
        if !self.passwords_panel.is_open() {
            return false;
        }
        let action = self.keymap.action_for(chord);
        match self.passwords_panel.key(action) {
            KeyUse::FocusSearch => {
                self.kit_focus_after_build = Some(passwords_panel::SEARCH_FIELD.to_owned());
            }
            KeyUse::Used => {}
            KeyUse::Unused => return action != Some(Action::Quit),
        }
        self.kit.invalidate();
        true
    }
}
