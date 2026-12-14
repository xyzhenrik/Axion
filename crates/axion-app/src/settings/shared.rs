//! The names and groups of the keyboard shortcuts (Settings › Keyboard, the command palette and
//! the shortcuts page list them). The data lives in `axion-config` (`shortcuts.rs`), so the
//! native apps list the same actions under the same names.

use axion_config::Action as KeyAction;
use axion_i18n::tr;

/// Every action in the order Settings › Keyboard and the shortcuts page list them; consecutive
/// actions with the same [`shortcut_group`] share one section.
pub(crate) fn shortcut_actions() -> Vec<KeyAction> {
    KeyAction::listed()
}

/// The heading a shortcut is listed under (translated).
pub(crate) fn shortcut_group(action: KeyAction) -> &'static str {
    tr(shortcut_source_group(action))
}

/// The heading's English text.
pub(crate) fn shortcut_source_group(action: KeyAction) -> &'static str {
    action.group_source()
}

/// The name a row of Settings › Keyboard shows: [`shortcut_name`], with the tab's number for
/// "Select tab n".
pub(crate) fn shortcut_title(action: KeyAction) -> String {
    action.title()
}

/// The name a shortcut is listed under, translated.
pub(crate) fn shortcut_name(action: KeyAction) -> &'static str {
    tr(action.name_source())
}
