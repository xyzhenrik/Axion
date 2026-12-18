//! The keyboard shortcuts as data for every frontend: the order and groups Settings › Keyboard
//! lists the actions in, their names (English catalog keys), and the macOS form of the chords.
//!
//! On macOS a chord of the keymap reads Ctrl as Command, Alt as Option and Super as Control
//! (the reverse of how the defaults were moved from Safari to Linux, see `keymap.rs`). Where
//! that mechanical reading is not Safari's chord, [`mac_default_bindings`] uses Safari's own, so
//! the Mac app keeps the shortcuts Mac users know; a chord the user set in `[keymap]` is read
//! mechanically.

use std::collections::BTreeMap;

use axion_i18n::{tr, tr_mark};

use crate::{Action, Chord, Key, Keymap};

impl Action {
    /// Every action in the order Settings › Keyboard and the shortcuts page list them;
    /// consecutive actions with the same [`Action::group_source`] share one section.
    pub fn listed() -> Vec<Action> {
        use Action::*;
        let mut actions = vec![NewTab, NewPrivateTab, CloseTab, ReopenClosedTab, NextTab, PreviousTab];
        actions.extend((1..=8).map(SelectTab));
        actions.extend([
            SelectLastTab,
            TabOverview,
            SearchTabs,
            PinTab,
            FocusAddressBar,
            CycleFocus,
            FocusToolbar,
            Back,
            Forward,
            Reload,
            HardReload,
            Stop,
            GoHome,
            Find,
            FindNext,
            FindPrevious,
            ZoomIn,
            ZoomOut,
            ZoomReset,
            ToggleReader,
            TranslatePage,
            Print,
            Screenshot,
            Paste,
            PastePlainText,
            MediaMenu,
            BookmarkPage,
            ShowBookmarks,
            ShowHistory,
            ShowDownloads,
            OpenPlaylist,
            PlaylistAdd,
            AddToReadingList,
            NewWindow,
            NewPrivateWindow,
            CloseWindow,
            MinimizeWindow,
            ToggleMaximize,
            ToggleFullscreen,
            RenameGroup,
            ToggleSidebar,
            OpenSettings,
            OpenHelp,
            CommandPalette,
            SearchEverything,
            VoiceSearch,
            ContextMenu,
            Quit,
            OpenPasswords,
            Lock,
            ToggleNetwork,
            DevTools,
            DevToolsConsole,
            ViewSource,
            ToggleResponsiveMode,
            TaskManager,
            MediaPlayPause,
            MediaSeekBack,
            MediaSeekForward,
            MediaVolumeUp,
            MediaVolumeDown,
            MediaMute,
            MediaFullscreen,
            MediaExitFullscreen,
            MediaCaptions,
            MediaPictureInPicture,
            MediaSlower,
            MediaFaster,
        ]);
        actions
    }

    /// The English heading the action is listed under (a catalog key).
    pub fn group_source(self) -> &'static str {
        use Action::*;
        match self {
            NewTab | NewPrivateTab | CloseTab | ReopenClosedTab | SearchTabs | NextTab | PreviousTab
            | PinTab | TabOverview | SelectTab(_) | SelectLastTab => tr_mark("Tabs"),
            FocusAddressBar | CycleFocus | FocusToolbar | Back | Forward | Reload | HardReload | Stop
            | GoHome => tr_mark("Navigation"),
            Find | FindNext | FindPrevious | ZoomIn | ZoomOut | ZoomReset | ToggleReader | TranslatePage
            | Paste | PastePlainText | Print | Screenshot | MediaMenu => tr_mark("Page"),
            BookmarkPage | ShowBookmarks | ShowHistory | ShowDownloads | OpenPlaylist | PlaylistAdd
            | AddToReadingList => tr_mark("Bookmarks & History"),
            NewWindow | NewPrivateWindow | CloseWindow | MinimizeWindow | ToggleMaximize
            | ToggleFullscreen | ToggleSidebar | OpenSettings | OpenHelp | RenameGroup | CommandPalette
            | SearchEverything | VoiceSearch | ContextMenu | Quit => tr_mark("Windows"),
            OpenPasswords | Lock | ToggleNetwork => tr_mark("Privacy"),
            DevTools | DevToolsConsole | ViewSource | ToggleResponsiveMode | TaskManager => {
                tr_mark("Developer")
            }
            MediaPlayPause
            | MediaSeekBack
            | MediaSeekForward
            | MediaVolumeUp
            | MediaVolumeDown
            | MediaMute
            | MediaFullscreen
            | MediaExitFullscreen
            | MediaCaptions
            | MediaPictureInPicture
            | MediaSlower
            | MediaFaster => tr_mark("Media (fullscreen video)"),
        }
    }

    /// The action's English name (a catalog key); "Select tab" for every `SelectTab(n)`.
    pub fn name_source(self) -> &'static str {
        use Action::*;
        match self {
            NewTab => tr_mark("New tab"),
            NewPrivateTab => tr_mark("New private tab"),
            NewWindow => tr_mark("New window"),
            NewPrivateWindow => tr_mark("New private window"),
            CloseTab => tr_mark("Close tab"),
            ReopenClosedTab => tr_mark("Reopen closed tab"),
            SearchTabs => tr_mark("Search tabs"),
            NextTab => tr_mark("Next tab"),
            PreviousTab => tr_mark("Previous tab"),
            Stop => tr_mark("Stop loading"),
            GoHome => tr_mark("Go to homepage"),
            ShowDownloads => tr_mark("Show downloads"),
            MediaExitFullscreen => tr_mark("Media exit fullscreen"),
            PinTab => tr_mark("Pin tab"),
            TabOverview => tr_mark("Tab overview"),
            SelectTab(_) => tr_mark("Select tab"),
            SelectLastTab => tr_mark("Select last tab"),
            FocusAddressBar => tr_mark("Focus address bar"),
            CycleFocus => tr_mark("Move focus between page and controls"),
            FocusToolbar => tr_mark("Focus toolbar"),
            OpenHelp => tr_mark("Open help"),
            RenameGroup => tr_mark("Rename tab group"),
            Back => tr_mark("Back"),
            Forward => tr_mark("Forward"),
            Reload => tr_mark("Reload"),
            HardReload => tr_mark("Hard reload"),
            Find => tr_mark("Find"),
            FindNext => tr_mark("Find next"),
            FindPrevious => tr_mark("Find previous"),
            Paste => tr_mark("Paste"),
            PastePlainText => tr_mark("Paste plain text"),
            ZoomIn => tr_mark("Zoom in"),
            ZoomOut => tr_mark("Zoom out"),
            ZoomReset => tr_mark("Zoom reset"),
            BookmarkPage => tr_mark("Bookmark page"),
            ShowBookmarks => tr_mark("Show bookmarks"),
            ShowHistory => tr_mark("Show history"),
            OpenPlaylist => tr_mark("Open playlist"),
            PlaylistAdd => tr_mark("Playlist add"),
            AddToReadingList => tr_mark("Add to reading list"),
            ToggleReader => tr_mark("Toggle reader view"),
            TranslatePage => tr_mark("Translate page"),
            OpenPasswords => tr_mark("Open passwords"),
            ToggleSidebar => tr_mark("Toggle sidebar"),
            OpenSettings => tr_mark("Open settings"),
            ContextMenu => tr_mark("Context menu"),
            CommandPalette => tr_mark("Command palette"),
            SearchEverything => tr_mark("Search everything"),
            VoiceSearch => tr_mark("Voice search"),
            ToggleFullscreen => tr_mark("Toggle fullscreen"),
            Quit => tr_mark("Quit"),
            CloseWindow => tr_mark("Close window"),
            MinimizeWindow => tr_mark("Minimize window"),
            ToggleMaximize => tr_mark("Maximize or restore window"),
            Lock => tr_mark("Lock"),
            ToggleNetwork => tr_mark("Toggle network connection"),
            MediaMenu => tr_mark("Media options"),
            DevTools => tr_mark("Developer tools"),
            DevToolsConsole => tr_mark("Developer console"),
            ViewSource => tr_mark("View source"),
            ToggleResponsiveMode => tr_mark("Responsive design mode"),
            TaskManager => tr_mark("Task manager"),
            Print => tr_mark("Print or save as PDF"),
            Screenshot => tr_mark("Screenshot"),
            MediaPlayPause => tr_mark("Media play pause"),
            MediaSeekBack => tr_mark("Media seek back"),
            MediaSeekForward => tr_mark("Media seek forward"),
            MediaVolumeUp => tr_mark("Media volume up"),
            MediaVolumeDown => tr_mark("Media volume down"),
            MediaMute => tr_mark("Media mute"),
            MediaFullscreen => tr_mark("Media fullscreen"),
            MediaCaptions => tr_mark("Media captions"),
            MediaPictureInPicture => tr_mark("Media picture in picture"),
            MediaSlower => tr_mark("Media slower"),
            MediaFaster => tr_mark("Media faster"),
        }
    }

    /// The name a row of Settings › Keyboard shows, translated, with the tab's number for
    /// "Select tab n".
    pub fn title(self) -> String {
        match self {
            Action::SelectTab(n) => axion_i18n::format_named(tr("Select tab {n}"), &[("n", &n)]),
            other => tr(other.name_source()).to_owned(),
        }
    }
}

/// A chord as macOS writes it: the key and the four Mac modifiers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MacChord {
    /// A lower-case character (`t`, `[`, `+`) or a key name of [`Key::Named`] (`Left`, `Tab`,
    /// `Escape`, `F11`).
    pub key: String,
    pub command: bool,
    pub option: bool,
    pub control: bool,
    pub shift: bool,
}

impl MacChord {
    /// The mechanical reading of a keymap chord: Ctrl is Command, Alt is Option, Super is
    /// Control.
    pub fn from_chord(chord: &Chord) -> MacChord {
        let m = chord.modifiers;
        let key = match &chord.key {
            Key::Char(c) => c.to_string(),
            Key::Named(n) => n.clone(),
        };
        MacChord { key, command: m.ctrl, option: m.alt, control: m.logo, shift: m.shift }
    }

    /// The chord as Mac menus show it: `⌃⌥⇧⌘T` (modifiers in Apple's order, then the key).
    pub fn symbols(&self) -> String {
        let mut out = String::new();
        for (on, symbol) in [(self.control, '⌃'), (self.option, '⌥'), (self.shift, '⇧'), (self.command, '⌘')]
        {
            if on {
                out.push(symbol);
            }
        }
        let key = match self.key.as_str() {
            "Left" => "←".to_owned(),
            "Right" => "→".to_owned(),
            "Up" => "↑".to_owned(),
            "Down" => "↓".to_owned(),
            "Tab" => "⇥".to_owned(),
            "Enter" => "↩".to_owned(),
            "Escape" => "⎋".to_owned(),
            "Space" => "␣".to_owned(),
            "Backspace" => "⌫".to_owned(),
            "Delete" => "⌦".to_owned(),
            "Home" => "↖".to_owned(),
            "End" => "↘".to_owned(),
            "PageUp" => "⇞".to_owned(),
            "PageDown" => "⇟".to_owned(),
            other => other.to_uppercase(),
        };
        out.push_str(&key);
        out
    }
}

/// Safari's own chords where the mechanical reading of a Linux default differs, written in the
/// keymap's form (`Ctrl` = Command, `Alt` = Option, `Super` = Control). `""`: no shortcut on the
/// Mac (the Menu key does not exist there).
const MAC_DEFAULTS: &[(Action, &str)] = &[
    (Action::Back, "Ctrl+["),                   // ⌘[
    (Action::Forward, "Ctrl+]"),                // ⌘]
    (Action::NextTab, "Super+Tab"),             // ⌃Tab
    (Action::PreviousTab, "Super+Shift+Tab"),   // ⌃⇧Tab
    (Action::ShowBookmarks, "Ctrl+Super+1"),    // ⌃⌘1, Bookmarks sidebar
    (Action::OpenPlaylist, "Ctrl+Super+2"),     // ⌃⌘2, Reading List sidebar
    (Action::ShowDownloads, "Ctrl+Alt+L"),      // ⌥⌘L
    (Action::ToggleFullscreen, "Ctrl+Super+F"), // ⌃⌘F
    (Action::CycleFocus, ""),                   // macOS moves focus with Tab itself
    (Action::ContextMenu, ""),                  // no Menu key
    (Action::FocusToolbar, ""),                 // F10 is a media key on Macs
    (Action::OpenHelp, ""),                     // not on the Mac yet
    (Action::RenameGroup, ""),                  // not on the Mac yet
];

/// The default shortcuts on macOS: the Linux defaults read mechanically, with Safari's own
/// chords where they differ ([`MAC_DEFAULTS`]).
pub(crate) fn mac_default_bindings() -> BTreeMap<Action, Vec<Chord>> {
    let mut bindings = crate::keymap::default_bindings();
    for (action, text) in MAC_DEFAULTS {
        let chords = if text.is_empty() { Vec::new() } else { text.parse::<Chord>().into_iter().collect() };
        bindings.insert(*action, chords);
    }
    bindings
}

/// The effective shortcuts of the Mac app: the user's `[keymap]` over the Mac defaults.
pub fn mac_keymap(overrides: &BTreeMap<String, String>) -> Keymap {
    Keymap::merged(mac_default_bindings(), overrides)
}

/// The Mac default of `action`, if it has one.
pub fn mac_default_chord(action: Action) -> Option<Chord> {
    mac_default_bindings().remove(&action).and_then(|c| c.into_iter().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_is_listed_once() {
        let listed = Action::listed();
        let mut seen = std::collections::HashSet::new();
        assert!(listed.iter().all(|a| seen.insert(*a)), "an action is listed twice");
        assert_eq!(listed.len(), Action::every().count(), "an action is missing from the list");
    }

    #[test]
    fn mac_defaults_are_safaris() {
        let keymap = mac_keymap(&BTreeMap::new());
        let mac = |action| keymap.chord_for(action).map(|c| MacChord::from_chord(c).symbols());
        assert_eq!(mac(Action::NewTab).as_deref(), Some("⌘T"));
        assert_eq!(mac(Action::Back).as_deref(), Some("⌘["));
        assert_eq!(mac(Action::ReopenClosedTab).as_deref(), Some("⇧⌘T"));
        assert_eq!(mac(Action::FocusAddressBar).as_deref(), Some("⌘L"));
        assert_eq!(mac(Action::ToggleFullscreen).as_deref(), Some("⌃⌘F"));
        assert_eq!(mac(Action::ContextMenu), None);
        assert!(keymap.conflicts().is_empty(), "{:?}", keymap.conflicts());
        // A user's chord is read mechanically and wins over a default with the same chord.
        let user: BTreeMap<String, String> = [("reload".to_owned(), "Ctrl+[".to_owned())].into();
        let keymap = mac_keymap(&user);
        assert_eq!(
            keymap.chord_for(Action::Reload).map(|c| MacChord::from_chord(c).symbols()).as_deref(),
            Some("⌘[")
        );
        assert_eq!(keymap.chord_for(Action::Back), None);
    }

    #[test]
    fn names_and_groups_are_catalog_keys() {
        assert_eq!(Action::FocusAddressBar.name_source(), "Focus address bar");
        assert_eq!(Action::FocusAddressBar.group_source(), "Navigation");
        assert_eq!(Action::SelectTab(3).name_source(), "Select tab");
    }
}
