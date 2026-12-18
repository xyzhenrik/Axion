//! Engine-neutral input → CEF browser-host events.

// The raw flag values are `u32` on Linux and `i32` on Windows: the casts keep one source.
#![allow(clippy::unnecessary_cast)]

use cef::sys::{
    cef_composition_underline_style_t, cef_event_flags_t, cef_key_event_type_t, cef_mouse_button_type_t,
};
use cef::*;

use crate::{InputEvent, Modifiers, MouseButton};

/// "No range": Chromium replaces nothing and puts the text at the caret.
const INVALID_RANGE: Range = Range { from: u32::MAX, to: u32::MAX };

/// Tracks held mouse buttons, which CEF expects as flags on every mouse event (for drags).
#[derive(Default)]
pub(super) struct InputState {
    buttons: u32,
}

impl InputState {
    /// Forgets a held button (its release went somewhere else, e.g. ended a drag).
    pub fn release(&mut self, button: MouseButton) {
        self.buttons &= !(button_flag(button).0 as u32);
    }

    pub fn send(&mut self, host: &BrowserHost, event: &InputEvent) {
        match event {
            InputEvent::MouseMove { pos, modifiers } => {
                host.send_mouse_move_event(Some(&self.mouse(pos.x, pos.y, *modifiers)), 0);
            }
            InputEvent::MouseLeave { modifiers } => {
                host.send_mouse_move_event(Some(&self.mouse(-1.0, -1.0, *modifiers)), 1);
            }
            InputEvent::MouseButton { pos, button, pressed, click_count, modifiers } => {
                let kind = match button {
                    MouseButton::Left => cef_mouse_button_type_t::MBT_LEFT,
                    MouseButton::Middle => cef_mouse_button_type_t::MBT_MIDDLE,
                    MouseButton::Right => cef_mouse_button_type_t::MBT_RIGHT,
                };
                let flag = button_flag(*button);
                if *pressed {
                    self.buttons |= flag.0 as u32;
                } else {
                    self.buttons &= !(flag.0 as u32);
                }
                let event = self.mouse(pos.x, pos.y, *modifiers);
                host.send_mouse_click_event(Some(&event), kind.into(), (!pressed) as _, *click_count as _);
            }
            InputEvent::Wheel { pos, delta, modifiers } => {
                let event = self.mouse(pos.x, pos.y, *modifiers);
                host.send_mouse_wheel_event(Some(&event), delta.x.round() as _, delta.y.round() as _);
            }
            InputEvent::Key { pressed, key_code, native_code, modifiers } => {
                let kind = if *pressed {
                    cef_key_event_type_t::KEYEVENT_RAWKEYDOWN
                } else {
                    cef_key_event_type_t::KEYEVENT_KEYUP
                };
                host.send_key_event(Some(&KeyEvent {
                    type_: kind.into(),
                    modifiers: self.flags(*modifiers),
                    windows_key_code: *key_code,
                    native_key_code: *native_code,
                    ..Default::default()
                }));
            }
            InputEvent::Text { text, key_code, native_code, modifiers } => {
                for unit in text.encode_utf16() {
                    // A typed character carries the key that typed it, as in Chromium's own
                    // key events: CEF takes `windows_key_code` as the key of the `keypress`.
                    // With the character there instead, "." arrived as the Delete key (0x2E),
                    // "h" as Numpad 8, and pages that act on `keypress` keys misbehaved.
                    // On Windows CEF turns a char event into a `WM_CHAR` message, whose `wParam`
                    // (`windows_key_code`) is the character itself, not the key.
                    let from_key = *key_code != 0 && cfg!(not(windows));
                    host.send_key_event(Some(&KeyEvent {
                        type_: cef_key_event_type_t::KEYEVENT_CHAR.into(),
                        modifiers: self.flags(*modifiers),
                        windows_key_code: if from_key { *key_code } else { i32::from(unit) },
                        native_key_code: if from_key { *native_code } else { 0 },
                        character: unit,
                        unmodified_character: unit,
                        ..Default::default()
                    }));
                }
            }
            InputEvent::ImePreedit { text, cursor } => {
                if text.is_empty() {
                    host.ime_cancel_composition();
                    return;
                }
                let composition = crate::ime::composition(text, *cursor);
                let underlines: Vec<CompositionUnderline> = composition
                    .spans
                    .iter()
                    .map(|span| CompositionUnderline {
                        range: Range { from: span.from, to: span.to },
                        // Transparent colours: Chromium underlines in the text's own colour.
                        color: 0,
                        background_color: 0,
                        thick: i32::from(span.thick),
                        style: cef_composition_underline_style_t::CEF_CUS_SOLID.into(),
                        ..Default::default()
                    })
                    .collect();
                let selection = Range { from: composition.selection.0, to: composition.selection.1 };
                host.ime_set_composition(
                    Some(&composition.text.as_str().into()),
                    Some(&underlines),
                    Some(&INVALID_RANGE),
                    Some(&selection),
                );
            }
            InputEvent::ImeCommit { text } => {
                host.ime_commit_text(Some(&text.as_str().into()), Some(&INVALID_RANGE), 0);
            }
            InputEvent::ImeCancel => host.ime_cancel_composition(),
        }
    }

    pub fn mouse(&self, x: f32, y: f32, modifiers: Modifiers) -> MouseEvent {
        MouseEvent { x: x.round() as i32, y: y.round() as i32, modifiers: self.flags(modifiers) }
    }

    fn flags(&self, m: Modifiers) -> u32 {
        event_flags(self.buttons, m)
    }
}

/// CEF's event flags: the held buttons (they must be on every move, or Chromium selects no
/// text while dragging) plus the modifier keys.
fn event_flags(buttons: u32, m: Modifiers) -> u32 {
    let mut flags = buttons;
    for (on, flag) in [
        (m.shift, cef_event_flags_t::EVENTFLAG_SHIFT_DOWN),
        (m.ctrl, cef_event_flags_t::EVENTFLAG_CONTROL_DOWN),
        (m.alt, cef_event_flags_t::EVENTFLAG_ALT_DOWN),
        (m.logo, cef_event_flags_t::EVENTFLAG_COMMAND_DOWN),
    ] {
        if on {
            flags |= flag.0 as u32;
        }
    }
    flags
}

fn button_flag(button: MouseButton) -> cef_event_flags_t {
    match button {
        MouseButton::Left => cef_event_flags_t::EVENTFLAG_LEFT_MOUSE_BUTTON,
        MouseButton::Middle => cef_event_flags_t::EVENTFLAG_MIDDLE_MOUSE_BUTTON,
        MouseButton::Right => cef_event_flags_t::EVENTFLAG_RIGHT_MOUSE_BUTTON,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flag(f: cef_event_flags_t) -> u32 {
        f.0 as u32
    }

    #[test]
    fn held_buttons_are_on_every_event_until_released() {
        let mut state = InputState::default();
        state.buttons |= flag(button_flag(MouseButton::Left));
        assert_eq!(
            event_flags(state.buttons, Modifiers::default()),
            flag(cef_event_flags_t::EVENTFLAG_LEFT_MOUSE_BUTTON)
        );
        state.release(MouseButton::Left);
        assert_eq!(event_flags(state.buttons, Modifiers::default()), 0);
    }

    #[test]
    fn modifiers_combine_with_buttons() {
        let m = Modifiers { shift: true, ctrl: true, ..Default::default() };
        assert_eq!(
            event_flags(flag(cef_event_flags_t::EVENTFLAG_LEFT_MOUSE_BUTTON), m),
            flag(cef_event_flags_t::EVENTFLAG_LEFT_MOUSE_BUTTON)
                | flag(cef_event_flags_t::EVENTFLAG_SHIFT_DOWN)
                | flag(cef_event_flags_t::EVENTFLAG_CONTROL_DOWN)
        );
    }
}
