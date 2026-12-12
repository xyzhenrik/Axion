//! Settings as a modal screen of the browser window (user decision 2, docs/macos/decisions.md):
//! one large panel centred over the dimmed window, built by `crate::settings` with its own
//! messages (`Ui::with_own_messages`). While it is open the kit has the keyboard
//! (`Browser::kit_modal`); the page keeps playing under it, and an idle panel builds nothing.

use axion_config::{Action, CaptureInput, Chord, Config, Modifiers};
use axion_kit::Ui;
use glam::Vec2;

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

pub(crate) fn view(
    ui: &mut Ui<Msg>,
    s: &State,
    settings: &mut SettingsPanel,
    config: &mut Config,
    w: &WindowView,
) {
    if !s.open {
        return;
    }
    let ((), messages) = ui.with_own_messages(|ui| settings.view(ui, config, w.size));
    settings.post(messages);
}

impl Browser {
    /// After a kit frame: the panel's messages, what its bindings wrote, the lists a newly
    /// shown pane reads, its pictures. Returns whether it had messages (the kit builds again).
    pub(super) fn settings_after_kit(&mut self) -> bool {
        let messages = self.settings.take_posted();
        let mut handled = !messages.is_empty();
        for msg in messages {
            for outcome in self.settings.message(msg, &self.config) {
                self.settings_outcome(outcome);
            }
        }
        // A setting written while the pane was built (a live layout switch) re-lays out the
        // chrome behind it and rebuilds the kit in this frame.
        for outcome in self.settings.take_outcomes() {
            handled = true;
            self.settings_outcome(outcome);
        }
        if self.settings.is_open() {
            self.settings.register_images(&mut self.kit);
        }
        // Capture aid (`--open=settings:general@300`): scroll the pane once it is laid out,
        // as a touchpad over the middle of its content would.
        let key = axion_kit::Ui::<()>::key_for(settings::PANEL);
        if let Some(panel) = self.kit.ui_ref().rect_of(key)
            && let Some(by) = self.settings.take_scroll_later()
        {
            let sidebar =
                settings::sidebar_width_for(&settings::scaled_tokens(self.kit.ui_ref().theme()), panel.w);
            let p = Vec2::new(panel.x + sidebar + 0.5 * (panel.w - sidebar), panel.y + 0.5 * panel.h);
            self.kit.pointer_moved(p, true);
            self.kit.scroll(Some(Vec2::new(0.0, by)));
            self.kit.invalidate();
            return true;
        }
        handled
    }

    /// A key while a row of Settings › Keyboard waits for keys: it becomes the binding (see
    /// `settings/keyboard.rs`), before any widget or shortcut sees it. Returns whether it was
    /// taken.
    pub(in crate::browser) fn settings_capture(&mut self, event: &winit::event::KeyEvent) -> bool {
        use winit::keyboard::{Key as WKey, NamedKey};
        if !self.settings.capturing() {
            return false;
        }
        let pressed = event.state.is_pressed();
        let modifier = match &event.logical_key {
            WKey::Named(NamedKey::Control) => Some(Modifiers { ctrl: true, ..Modifiers::default() }),
            WKey::Named(NamedKey::Shift) => Some(Modifiers { shift: true, ..Modifiers::default() }),
            WKey::Named(NamedKey::Alt | NamedKey::AltGraph) => {
                Some(Modifiers { alt: true, ..Modifiers::default() })
            }
            WKey::Named(NamedKey::Super | NamedKey::Meta | NamedKey::Hyper) => {
                Some(Modifiers { logo: true, ..Modifiers::default() })
            }
            _ => None,
        };
        let input = match modifier {
            Some(_) if pressed => CaptureInput::ModifierDown,
            Some(released) => {
                let m = self.modifiers;
                let others = Modifiers {
                    ctrl: m.ctrl && !released.ctrl,
                    shift: m.shift && !released.shift,
                    alt: m.alt && !released.alt,
                    logo: m.logo && !released.logo,
                };
                CaptureInput::ModifierUp { others_held: !others.is_empty() }
            }
            // Releases of other keys and keys without a name of ours are swallowed.
            None if !pressed => return true,
            None => match crate::input::chord(event, self.modifiers) {
                Some(chord) => CaptureInput::Key(chord),
                None => return true,
            },
        };
        if self.settings.capture_key(&input, &mut self.config) {
            self.settings_outcome(settings::Outcome::Changed);
        }
        self.kit.invalidate();
        true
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
