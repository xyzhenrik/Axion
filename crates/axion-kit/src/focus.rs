//! Keyboard focus: the focus chain (focusable widgets in build order), Tab / Shift-Tab,
//! activation, and Esc closing the topmost dismissable layer (popover, sheet, menu).
//!
//! The focus ring (accent at `controls.focus_ring.opacity`, `width` pt with a `gap` pt gap)
//! shows only after keyboard navigation; a click hides it again.

use axion_config::Chord;

use crate::key::KeyId;

/// The chords the kit handles itself. They are `axion-config` chords, so the app can fill
/// them from its keymap; the defaults are the platform's.
#[derive(Clone, Debug, PartialEq)]
pub struct KitKeys {
    pub next: Vec<Chord>,
    pub previous: Vec<Chord>,
    pub dismiss: Vec<Chord>,
    /// Activates the focused control (a click).
    pub activate: Vec<Chord>,
}

impl Default for KitKeys {
    fn default() -> Self {
        let parse = |chords: &[&str]| chords.iter().filter_map(|c| c.parse().ok()).collect();
        Self {
            next: parse(&["Tab"]),
            previous: parse(&["Shift+Tab"]),
            dismiss: parse(&["Escape"]),
            activate: parse(&["Space", "Enter"]),
        }
    }
}

impl KitKeys {
    pub fn matches(list: &[Chord], chord: &Chord) -> bool {
        list.iter().any(|c| c == chord)
    }
}

/// A focusable widget of the previous build.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FocusEntry {
    pub key: KeyId,
    /// The innermost dismissable layer around it ([`KeyId::NONE`] for the window).
    pub layer: KeyId,
    /// Takes clicks (activate keys click it).
    pub clickable: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keys_parse() {
        let keys = KitKeys::default();
        assert_eq!(keys.next.len(), 1);
        assert_eq!(keys.previous.len(), 1);
        assert_eq!(keys.dismiss.len(), 1);
        assert_eq!(keys.activate.len(), 2);
        let tab: Chord = "Tab".parse().expect("chord");
        let shift_tab: Chord = "Shift+Tab".parse().expect("chord");
        assert!(KitKeys::matches(&keys.next, &tab));
        assert!(!KitKeys::matches(&keys.next, &shift_tab));
    }
}
