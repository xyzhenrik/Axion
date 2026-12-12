//! Settings as a modal screen of the browser window (user decision 2, docs/macos/decisions.md):
//! one large panel centred over the dimmed window, built by `crate::settings` with its own
//! messages (`Ui::with_own_messages`). While it is open the kit has the keyboard
//! (`Browser::kit_modal`); the page keeps playing under it, and an idle panel builds nothing.

use axion_config::{Action, Chord, Config};
use axion_kit::Ui;

use super::{Browser, Msg, WindowView};
use crate::settings::{self, KeyUse, SettingsPanel};

/// What makes the panel build again: whether it is open, and its data's version (bumped by
/// every change the browser pushes and every message of its own).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: bool,
    pub version: u64,
}

pub(crate) fn state(b: &Browser) -> State {
    let open = b.settings.is_open();
    State { open, version: if open { b.settings.version() } else { 0 } }
}

/// What the panel builds with: the browser's Settings and its config.
pub(crate) struct Host<'a> {
    pub settings: &'a mut SettingsPanel,
    pub config: &'a mut Config,
}

pub(crate) fn view(ui: &mut Ui<Msg>, s: &State, host: Option<Host<'_>>, w: &WindowView) {
    let Some(host) = host.filter(|_| s.open) else { return };
    let ((), messages) = ui.with_own_messages(|ui| host.settings.view(ui, host.config, w.size));
    host.settings.post(messages);
}

impl Browser {
    /// After a kit frame: the panel's messages, what its bindings wrote, the lists a newly
    /// shown pane reads, its pictures. Returns whether it had messages (the kit builds again).
    pub(super) fn settings_after_kit(&mut self) -> bool {
        let messages = self.settings.take_posted();
        let handled = !messages.is_empty();
        for msg in messages {
            for outcome in self.settings.message(msg, &self.config) {
                self.settings_outcome(outcome);
            }
        }
        for outcome in self.settings.take_outcomes() {
            self.settings_outcome(outcome);
        }
        if self.settings.is_open() {
            self.settings.register_images(&mut self.kit);
        }
        handled
    }

    /// A key no kit widget used while Settings is open: Settings' own, or (but for Quit)
    /// nothing, as the panel is modal. Returns whether it was taken.
    pub(super) fn settings_key(&mut self, chord: &Chord) -> bool {
        if !self.settings.is_open() {
            return false;
        }
        let action = self.keymap.action_for(chord);
        match self.settings.key(action) {
            KeyUse::FocusSearch => self.kit_focus_after_build = Some(settings::SEARCH_FIELD.to_owned()),
            KeyUse::Used => {}
            KeyUse::Unused => return action != Some(Action::Quit),
        }
        self.kit.invalidate();
        true
    }
}
