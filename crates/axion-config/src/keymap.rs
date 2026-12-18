//! Keyboard shortcuts.
//!
//! Every action has one chord of its own (a few defaults have extra ones, the function keys of other
//! browsers: [`EXTRA_DEFAULTS`]). The defaults are Safari's shortcuts (Apple's Safari User
//! Guide, "Keyboard and other shortcuts", plus the shortcuts of Safari's menus) moved to Linux:
//! Command becomes Ctrl, Option becomes Alt, Shift stays; Safari's Control+Command chords become
//! Ctrl+Alt. A few chords keep their Linux browser form where Safari's has none that works here
//! (see `docs/keyboard-shortcuts.md` for the whole table and each deviation).
//!
//! The user's own chords live in `config.toml`, one string per action:
//!
//! ```toml
//! [keymap]
//! new_tab = "Ctrl+T"
//! tab_overview = ""          # no shortcut
//! ```
//!
//! An action listed there replaces its default; actions not listed keep theirs, except that a
//! chord the user bound explicitly is taken away from the default of any other action (so old
//! files never collide with newer defaults). Names of actions that no longer exist
//! ([`REMOVED_ACTIONS`]) and unknown names are skipped with a warning; an older `keymap.toml`
//! (lists of chords per action) is moved into `config.toml` once (`store::migrate_keymap_file`).

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::str::FromStr;

use axion_i18n::tr;

use crate::ConfigError;

/// Something a shortcut can trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Action {
    FocusAddressBar,
    /// Moves the keyboard between the page and the browser's controls (toolbar, tabs, sidebar):
    /// in the controls, Tab and Shift+Tab go from one to the next.
    CycleFocus,
    /// Puts the keyboard on the toolbar (Chrome's F10); Tab and Shift+Tab then move along it.
    FocusToolbar,
    NewTab,
    /// A new tab in the window's private tab set (selected; the set is created if needed).
    NewPrivateTab,
    /// Open another Axion window.
    NewWindow,
    /// Open a private window (private browsing lives in windows of its own).
    NewPrivateWindow,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PreviousTab,
    /// Select the n-th tab (1-based, 1–8).
    SelectTab(u8),
    SelectLastTab,
    Reload,
    HardReload,
    /// Stop loading the page.
    Stop,
    Back,
    Forward,
    /// Open the homepage in the current tab.
    GoHome,
    ToggleSidebar,
    TabOverview,
    /// Search open tabs (the overview's search field).
    SearchTabs,
    /// Pin or unpin the current tab.
    PinTab,
    /// Bookmark the current page (or remove its bookmark).
    BookmarkPage,
    ShowBookmarks,
    ShowHistory,
    /// The downloads popover (or the Downloads list).
    ShowDownloads,
    /// Open the Axion Playlist page.
    OpenPlaylist,
    /// Add the page's video to the Playlist.
    PlaylistAdd,
    /// Save the current page to the Reading List (no default chord: Safari's ⇧⌘D is
    /// `playlist_add` here).
    AddToReadingList,
    /// Show the page's article in Reader view, or the page again.
    ToggleReader,
    /// Translate the page, or show the original again.
    TranslatePage,
    OpenPasswords,
    /// Locks private tabs and password filling (the account menu's Lock).
    Lock,
    /// Turns the network connection (proxy, VPN, Tor) on or off for the current site.
    ToggleNetwork,
    Find,
    FindNext,
    FindPrevious,
    /// Paste into the page (only where Axion hands the clipboard to pages itself, i.e. on
    /// Wayland; elsewhere the page handles its own Ctrl+V).
    Paste,
    /// Paste only the text, without formatting or images.
    PastePlainText,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    OpenSettings,
    /// Opens the context menu of what the pointer is over (the Menu key).
    ContextMenu,
    /// The command palette: fuzzy search over every other action.
    CommandPalette,
    /// Search Everything: the panel that finds tabs, bookmarks, history, downloads, Settings and
    /// commands (Safari's unified search).
    SearchEverything,
    /// Voice search: listens through the microphone (offline) and searches what was said.
    VoiceSearch,
    ToggleFullscreen,
    /// The help: Axion's About page (Chrome's F1).
    OpenHelp,
    /// The name sheet of the tab group that is open (F2 renames in many apps).
    RenameGroup,
    /// Chromium's developer tools for the page (toggles).
    DevTools,
    /// The developer tools, on the Console panel.
    DevToolsConsole,
    /// The page's source in a new tab (`view-source:`).
    ViewSource,
    /// Responsive Design Mode: the page at the size of a phone, tablet or desktop screen, with
    /// its toolbar above it (toggles, per tab).
    ToggleResponsiveMode,
    /// Print / save the page as PDF.
    Print,
    /// The screenshot tool.
    Screenshot,
    /// The task manager page: memory and CPU per tab and process, End process.
    TaskManager,
    Quit,
    /// Closes the window (what its close button does).
    CloseWindow,
    /// Minimizes the window.
    MinimizeWindow,
    /// Maximizes the window, or restores it.
    ToggleMaximize,
    /// Opens the tab's media popover (volume, quality, captions, audio, speed) as an overlay:
    /// the way to the page player's functions while the address bar is hidden (page fullscreen).
    MediaMenu,
    // Media keys: only while a video plays fullscreen with Axion's controls, so plain keys
    // like Space keep reaching the page otherwise.
    MediaPlayPause,
    MediaSeekBack,
    MediaSeekForward,
    MediaVolumeUp,
    MediaVolumeDown,
    MediaMute,
    MediaFullscreen,
    /// Leaves the video's fullscreen (Safari: Esc exits full-screen view).
    MediaExitFullscreen,
    MediaCaptions,
    /// The fullscreen video in Axion's Picture in Picture window.
    MediaPictureInPicture,
    MediaSlower,
    MediaFaster,
}

impl Action {
    /// Every action that has one fixed meaning (all but `SelectTab(n)`), in declaration order:
    /// the registry the command palette lists, so a new action appears there by itself.
    pub fn all() -> impl Iterator<Item = Action> {
        SIMPLE_ACTIONS.iter().map(|(a, _)| *a)
    }

    /// Every action including the eight `SelectTab(n)`, in the order the Keyboard settings
    /// list them within their group (the tab numbers after "Select last tab"'s neighbours).
    pub fn every() -> impl Iterator<Item = Action> {
        Action::all().chain((1..=8).map(Action::SelectTab))
    }

    /// Media keys apply only while a video is fullscreen (see the enum).
    pub fn is_media(self) -> bool {
        matches!(
            self,
            Action::MediaPlayPause
                | Action::MediaSeekBack
                | Action::MediaSeekForward
                | Action::MediaVolumeUp
                | Action::MediaVolumeDown
                | Action::MediaMute
                | Action::MediaFullscreen
                | Action::MediaExitFullscreen
                | Action::MediaCaptions
                | Action::MediaPictureInPicture
                | Action::MediaSlower
                | Action::MediaFaster
        )
    }
}

impl crate::GestureAction {
    /// The keymap action a gesture runs (the same one its shortcut would). `Zoom` is the pinch's
    /// own continuous action and `None` does nothing: neither is a command.
    pub fn action(self) -> Option<Action> {
        match self {
            Self::Back => Some(Action::Back),
            Self::Forward => Some(Action::Forward),
            Self::TabOverview => Some(Action::TabOverview),
            Self::PreviousTab => Some(Action::PreviousTab),
            Self::NextTab => Some(Action::NextTab),
            Self::None | Self::Zoom => None,
        }
    }
}

const SIMPLE_ACTIONS: &[(Action, &str)] = &[
    (Action::FocusAddressBar, "focus_address_bar"),
    (Action::CycleFocus, "cycle_focus"),
    (Action::FocusToolbar, "focus_toolbar"),
    (Action::NewTab, "new_tab"),
    (Action::NewPrivateTab, "new_private_tab"),
    (Action::NewWindow, "new_window"),
    (Action::NewPrivateWindow, "new_private_window"),
    (Action::CloseTab, "close_tab"),
    (Action::ReopenClosedTab, "reopen_closed_tab"),
    (Action::NextTab, "next_tab"),
    (Action::PreviousTab, "previous_tab"),
    (Action::SelectLastTab, "select_last_tab"),
    (Action::Reload, "reload"),
    (Action::HardReload, "hard_reload"),
    (Action::Stop, "stop"),
    (Action::Back, "back"),
    (Action::Forward, "forward"),
    (Action::GoHome, "go_home"),
    (Action::ToggleSidebar, "toggle_sidebar"),
    (Action::TabOverview, "tab_overview"),
    (Action::SearchTabs, "search_tabs"),
    (Action::PinTab, "pin_tab"),
    (Action::BookmarkPage, "bookmark_page"),
    (Action::ShowBookmarks, "show_bookmarks"),
    (Action::ShowHistory, "show_history"),
    (Action::ShowDownloads, "show_downloads"),
    (Action::OpenPlaylist, "open_playlist"),
    (Action::PlaylistAdd, "playlist_add"),
    (Action::AddToReadingList, "add_to_reading_list"),
    (Action::ToggleReader, "toggle_reader"),
    (Action::TranslatePage, "translate_page"),
    (Action::OpenPasswords, "open_passwords"),
    (Action::Lock, "lock"),
    (Action::ToggleNetwork, "toggle_network"),
    (Action::Find, "find"),
    (Action::FindNext, "find_next"),
    (Action::FindPrevious, "find_previous"),
    (Action::Paste, "paste"),
    (Action::PastePlainText, "paste_plain_text"),
    (Action::ZoomIn, "zoom_in"),
    (Action::ZoomOut, "zoom_out"),
    (Action::ZoomReset, "zoom_reset"),
    (Action::OpenSettings, "open_settings"),
    (Action::ContextMenu, "context_menu"),
    (Action::CommandPalette, "command_palette"),
    (Action::SearchEverything, "search_everything"),
    (Action::VoiceSearch, "voice_search"),
    (Action::ToggleFullscreen, "toggle_fullscreen"),
    (Action::OpenHelp, "open_help"),
    (Action::RenameGroup, "rename_group"),
    (Action::DevTools, "devtools"),
    (Action::DevToolsConsole, "devtools_console"),
    (Action::ViewSource, "view_source"),
    (Action::ToggleResponsiveMode, "toggle_responsive_mode"),
    (Action::Print, "print"),
    (Action::Screenshot, "screenshot"),
    (Action::TaskManager, "task_manager"),
    (Action::Quit, "quit"),
    (Action::CloseWindow, "close_window"),
    (Action::MinimizeWindow, "minimize_window"),
    (Action::ToggleMaximize, "toggle_maximize"),
    (Action::MediaMenu, "media_menu"),
    (Action::MediaPlayPause, "media_play_pause"),
    (Action::MediaSeekBack, "media_seek_back"),
    (Action::MediaSeekForward, "media_seek_forward"),
    (Action::MediaVolumeUp, "media_volume_up"),
    (Action::MediaVolumeDown, "media_volume_down"),
    (Action::MediaMute, "media_mute"),
    (Action::MediaFullscreen, "media_fullscreen"),
    (Action::MediaExitFullscreen, "media_exit_fullscreen"),
    (Action::MediaCaptions, "media_captions"),
    (Action::MediaPictureInPicture, "media_picture_in_picture"),
    (Action::MediaSlower, "media_slower"),
    (Action::MediaFaster, "media_faster"),
];
const SELECT_TAB_PREFIX: &str = "select_tab_";

/// Action names that existed once: a `[keymap]` entry for one is dropped quietly (with a
/// warning in the log) instead of making the whole keymap invalid. Add a name here when an
/// action is removed.
/// (None so far: the Safari defaults of 2026-12 kept every action and added some.)
pub const REMOVED_ACTIONS: &[&str] = &[];

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Action::SelectTab(n) = self {
            return write!(f, "{SELECT_TAB_PREFIX}{n}");
        }
        let name = SIMPLE_ACTIONS.iter().find(|(a, _)| a == self).map_or("?", |(_, n)| n);
        f.write_str(name)
    }
}

impl FromStr for Action {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Some(n) = s.strip_prefix(SELECT_TAB_PREFIX).and_then(|n| n.parse::<u8>().ok())
            && (1..=8).contains(&n)
        {
            return Ok(Action::SelectTab(n));
        }
        SIMPLE_ACTIONS
            .iter()
            .find(|(_, name)| *name == s)
            .map(|(a, _)| *a)
            .ok_or_else(|| ConfigError::UnknownAction(s.to_owned()))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// The Super / Windows key.
    pub logo: bool,
}

impl Modifiers {
    /// Whether none is held.
    pub fn is_empty(self) -> bool {
        self == Modifiers::default()
    }
}

/// A key independent of modifiers: a character (lower-case) or a named key.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Char(char),
    /// Canonical names: `Left`, `Right`, `Up`, `Down`, `Tab`, `Enter`, `Escape`, `Space`,
    /// `Backspace`, `Delete`, `Home`, `End`, `PageUp`, `PageDown`, `F1`…`F24`.
    Named(String),
}

/// A key plus modifiers, written like `Ctrl+Shift+L`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Chord {
    pub modifiers: Modifiers,
    pub key: Key,
}

const NAMED_KEYS: &[&str] = &[
    "Left",
    "Right",
    "Up",
    "Down",
    "Tab",
    "Enter",
    "Escape",
    "Space",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "ContextMenu",
    "Pause",
    "PrintScreen",
    "ScrollLock",
];

impl Key {
    /// Canonicalizes a key name; accepts common aliases (`Esc`, `Return`, `ArrowLeft`, `Plus`…).
    pub fn parse(name: &str) -> Option<Key> {
        let mut chars = name.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return Some(Key::Char(c.to_ascii_lowercase()));
        }
        let lower = name.to_ascii_lowercase();
        let alias = match lower.as_str() {
            "esc" => "Escape",
            "return" => "Enter",
            "arrowleft" => "Left",
            "arrowright" => "Right",
            "arrowup" => "Up",
            "arrowdown" => "Down",
            "del" => "Delete",
            "menu" => "ContextMenu",
            "plus" => return Some(Key::Char('+')),
            "minus" => return Some(Key::Char('-')),
            "comma" => return Some(Key::Char(',')),
            "period" => return Some(Key::Char('.')),
            "backslash" => return Some(Key::Char('\\')),
            _ => "",
        };
        if !alias.is_empty() {
            return Some(Key::Named(alias.into()));
        }
        if let Some(named) = NAMED_KEYS.iter().find(|k| k.eq_ignore_ascii_case(name)) {
            return Some(Key::Named((*named).into()));
        }
        let n = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())?;
        (1..=24).contains(&n).then(|| Key::Named(format!("F{n}")))
    }

    /// An F key (`F1`…`F24`).
    pub fn is_function_key(&self) -> bool {
        matches!(self, Key::Named(n) if n.len() > 1 && n.starts_with('F') && n[1..].parse::<u8>().is_ok())
    }

    fn is_named(&self, name: &str) -> bool {
        matches!(self, Key::Named(n) if n == name)
    }

    /// A key that types or moves the caret in a text field: a character, Space, Return, Tab,
    /// Backspace, Delete, the arrows, Home/End and Page Up/Down.
    pub fn is_typing(&self) -> bool {
        match self {
            Key::Char(_) => true,
            Key::Named(n) => matches!(
                n.as_str(),
                "Space"
                    | "Enter"
                    | "Tab"
                    | "Backspace"
                    | "Delete"
                    | "Left"
                    | "Right"
                    | "Up"
                    | "Down"
                    | "Home"
                    | "End"
                    | "PageUp"
                    | "PageDown"
            ),
        }
    }

    /// The key's name as the user reads it, in the interface language (`Strg`, `Leertaste`,
    /// `Bild auf`…). No symbols: words and the key's character.
    pub fn label(&self) -> String {
        self.label_with(tr)
    }

    /// [`Key::label`] with the catalog lookup `tr` (tests read another language's catalog).
    pub fn label_with(&self, tr: impl Fn(&'static str) -> &'static str) -> String {
        match self {
            Key::Char('+') => key_word(tr("Plus (key)")),
            Key::Char('-') => key_word(tr("Minus (key)")),
            Key::Char(c) => c.to_uppercase().collect(),
            Key::Named(n) => {
                let word = match n.as_str() {
                    "Left" => tr("Left Arrow (key)"),
                    "Right" => tr("Right Arrow (key)"),
                    "Up" => tr("Up Arrow (key)"),
                    "Down" => tr("Down Arrow (key)"),
                    "Tab" => tr("Tab (key)"),
                    "Enter" => tr("Enter (key)"),
                    "Escape" => tr("Esc (key)"),
                    "Space" => tr("Space (key)"),
                    "Backspace" => tr("Backspace (key)"),
                    "Delete" => tr("Delete (key)"),
                    "Insert" => tr("Insert (key)"),
                    "Home" => tr("Home (key)"),
                    "End" => tr("End (key)"),
                    "PageUp" => tr("Page Up (key)"),
                    "PageDown" => tr("Page Down (key)"),
                    "ContextMenu" => tr("Menu (key)"),
                    "Pause" => tr("Pause (key)"),
                    "PrintScreen" => tr("Print Screen (key)"),
                    "ScrollLock" => tr("Scroll Lock (key)"),
                    // F keys read the same everywhere.
                    other => return other.to_owned(),
                };
                key_word(word)
            }
        }
    }
}

/// A key name from the catalog: its English source carries a " (key)" note (so "Home" the key
/// and "Home" the page are separate entries) that an untranslated name drops.
fn key_word(translated: &str) -> String {
    translated.strip_suffix(" (key)").unwrap_or(translated).to_owned()
}

impl FromStr for Chord {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = |reason: &str| ConfigError::Chord { chord: s.to_owned(), reason: reason.to_owned() };
        // A trailing "+" is the plus key itself ("Ctrl++").
        let (head, key_name) = match s.strip_suffix("++") {
            Some(head) => (head, "+"),
            None => s.rsplit_once('+').unwrap_or(("", s)),
        };
        let mut modifiers = Modifiers::default();
        for part in head.split('+').filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers.ctrl = true,
                "shift" => modifiers.shift = true,
                "alt" => modifiers.alt = true,
                "super" | "meta" | "logo" | "cmd" | "win" => modifiers.logo = true,
                other => return Err(err(&format!("unknown modifier {other:?}"))),
            }
        }
        let key = Key::parse(key_name.trim()).ok_or_else(|| err("unknown key"))?;
        Ok(Chord { modifiers, key })
    }
}

/// The stable form written to `config.toml` (`Ctrl+Alt+Shift+Super+Key`, English names).
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = self.modifiers;
        for (on, name) in [(m.ctrl, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+"), (m.logo, "Super+")] {
            if on {
                f.write_str(name)?;
            }
        }
        match &self.key {
            Key::Char(c) => write!(f, "{}", c.to_ascii_uppercase()),
            Key::Named(n) => f.write_str(n),
        }
    }
}

impl Chord {
    /// The chord as menus, tooltips and Settings show it, in the interface language:
    /// `Strg+Umschalt+T` in German, `Ctrl+Shift+T` in English (modifiers in a fixed order,
    /// joined with "+").
    pub fn label(&self) -> String {
        self.label_with(tr)
    }

    /// [`Chord::label`] with the catalog lookup `tr`.
    pub fn label_with(&self, tr: impl Fn(&'static str) -> &'static str) -> String {
        let m = self.modifiers;
        let mut parts: Vec<String> = Vec::with_capacity(5);
        for (on, word) in [
            (m.ctrl, tr("Ctrl (key)")),
            (m.alt, tr("Alt (key)")),
            (m.shift, tr("Shift (key)")),
            (m.logo, tr("Super (key)")),
        ] {
            if on {
                parts.push(key_word(word));
            }
        }
        parts.push(self.key.label_with(tr));
        parts.join("+")
    }

    /// A chord that only types (no Ctrl, Alt or Super; Shift alone still types).
    pub fn is_plain(&self) -> bool {
        !self.modifiers.ctrl && !self.modifiers.alt && !self.modifiers.logo
    }
}

// ---------------------------------------------------------------------------------------------
// What the user may bind

/// Why a chord can't be bound to an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The desktop, the session or text editing own it (Alt+F4, Ctrl+Alt+Delete, Ctrl+C…).
    Reserved,
    /// A key that types (a letter, Space, an arrow…) without Ctrl, Alt or Super: pages and
    /// fields need it. Only the fullscreen video's keys may be such keys.
    Typing,
}

impl Refusal {
    /// The message Settings shows, translated.
    pub fn message(self) -> &'static str {
        match self {
            Refusal::Reserved => tr("This key combination is reserved for the system or for editing text."),
            Refusal::Typing => {
                tr("Keys that type need Ctrl, Alt or Super. Only the video player's keys can be single keys.")
            }
        }
    }
}

/// Chords nobody can bind: the session's and desktop's (closing a window, switching windows
/// and virtual terminals, logging out), and the editing keys every text field relies on.
pub const RESERVED_CHORDS: &[&str] = &[
    "Escape",
    "Enter",
    "Tab",
    "Shift+Tab",
    "Alt+Tab",
    "Alt+Shift+Tab",
    "Super+Tab",
    "Alt+F4",
    "Ctrl+Alt+Delete",
    "Ctrl+Alt+Backspace",
    "Ctrl+C",
    "Ctrl+X",
    "Ctrl+A",
    "Ctrl+Z",
    "Ctrl+Shift+Z",
    "Super+L",
];

/// Whether `chord` may be bound to `action` (see [`Refusal`]).
pub fn check_binding(action: Action, chord: &Chord) -> Result<(), Refusal> {
    let reserved = RESERVED_CHORDS.iter().filter_map(|c| c.parse::<Chord>().ok()).any(|c| c == *chord);
    // Ctrl+Alt+F1…F12 switch virtual terminals.
    let terminal = chord.modifiers.ctrl && chord.modifiers.alt && chord.key.is_function_key();
    if reserved || terminal {
        return Err(Refusal::Reserved);
    }
    if chord.is_plain() && chord.key.is_typing() && !action.is_media() {
        return Err(Refusal::Typing);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Capturing a key in Settings

/// One key event while Settings waits for a new chord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureInput {
    /// A key that is not a modifier went down, with the modifiers held.
    Key(Chord),
    /// A modifier went down (nothing to do yet).
    ModifierDown,
    /// A modifier went up; `others_held`: another one is still down.
    ModifierUp { others_held: bool },
}

/// What a key event does to the capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Captured {
    /// Still waiting (only modifiers so far).
    Waiting,
    /// Esc, or modifiers released without a key: the binding stays as it was.
    Cancel,
    /// Backspace or Delete alone: the action gets no shortcut.
    Clear,
    /// This chord is the new binding (it may still be another action's: see
    /// [`Keymap::action_for`]).
    Bind(Chord),
    /// This chord can't be bound; the capture goes on.
    Refused(Refusal),
}

/// The capture logic of the Keyboard settings: Esc cancels, Backspace/Delete alone clear,
/// modifiers alone are no binding (releasing them all cancels), anything else is checked with
/// [`check_binding`].
pub fn capture(action: Action, input: &CaptureInput) -> Captured {
    match input {
        CaptureInput::ModifierDown => Captured::Waiting,
        CaptureInput::ModifierUp { others_held: true } => Captured::Waiting,
        CaptureInput::ModifierUp { others_held: false } => Captured::Cancel,
        CaptureInput::Key(chord) if chord.modifiers.is_empty() && chord.key.is_named("Escape") => {
            Captured::Cancel
        }
        CaptureInput::Key(chord)
            if chord.modifiers.is_empty()
                && (chord.key.is_named("Backspace") || chord.key.is_named("Delete")) =>
        {
            Captured::Clear
        }
        CaptureInput::Key(chord) => match check_binding(action, chord) {
            Ok(()) => Captured::Bind(chord.clone()),
            Err(refusal) => Captured::Refused(refusal),
        },
    }
}

// ---------------------------------------------------------------------------------------------
// The keymap

/// Two actions bound to the same chord; the later one (in action order) is ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeymapConflict {
    pub chord: Chord,
    pub kept: Action,
    pub ignored: Action,
}

/// The effective shortcuts: defaults merged with the user's `[keymap]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Keymap {
    /// Zero or one chord per action, plus the extra defaults.
    bindings: BTreeMap<Action, Vec<Chord>>,
    lookup: HashMap<Chord, Action>,
    conflicts: Vec<KeymapConflict>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::from_bindings(default_bindings())
    }
}

impl Keymap {
    /// Merges user overrides (`action name → chord`, `""` for none) over the defaults. Unknown
    /// and removed action names and chords that don't parse are skipped with a warning.
    pub fn with_overrides(overrides: &BTreeMap<String, String>) -> Self {
        Self::merged(default_bindings(), overrides)
    }

    /// [`Keymap::with_overrides`] over other defaults (the macOS ones, see `shortcuts.rs`).
    pub(crate) fn merged(
        defaults: BTreeMap<Action, Vec<Chord>>,
        overrides: &BTreeMap<String, String>,
    ) -> Self {
        let mut bindings = defaults;
        let mut explicit: Vec<Action> = Vec::new();
        for (name, chord) in overrides {
            let action: Action = match name.parse() {
                Ok(action) => action,
                Err(_) => {
                    if !REMOVED_ACTIONS.contains(&name.as_str()) {
                        tracing::warn!("ignoring the unknown shortcut action {name:?}");
                    }
                    continue;
                }
            };
            let chord = chord.trim();
            let chords = if chord.is_empty() {
                Vec::new()
            } else {
                match chord.parse::<Chord>() {
                    Ok(c) => vec![c],
                    Err(e) => {
                        tracing::warn!("ignoring the shortcut of {name}: {e}");
                        continue;
                    }
                }
            };
            bindings.insert(action, chords);
            explicit.push(action);
        }
        // Explicit user chords win over the defaults of actions the user didn't touch.
        let taken: Vec<Chord> = explicit.iter().flat_map(|a| bindings[a].clone()).collect();
        for (action, chords) in &mut bindings {
            if !explicit.contains(action) {
                chords.retain(|c| !taken.contains(c));
            }
        }
        Self::from_bindings(bindings)
    }

    fn from_bindings(bindings: BTreeMap<Action, Vec<Chord>>) -> Self {
        let mut lookup = HashMap::new();
        let mut conflicts = Vec::new();
        for (action, chords) in &bindings {
            for chord in chords {
                match lookup.get(chord) {
                    Some(&kept) => {
                        conflicts.push(KeymapConflict { chord: chord.clone(), kept, ignored: *action })
                    }
                    None => {
                        lookup.insert(chord.clone(), *action);
                    }
                }
            }
        }
        Self { bindings, lookup, conflicts }
    }

    /// The action of `chord`. `Ctrl+Shift+=` (the plus key of US layouts, where "+" is Shift+=)
    /// also finds a `Ctrl++` binding.
    pub fn action_for(&self, chord: &Chord) -> Option<Action> {
        if let Some(action) = self.lookup.get(chord) {
            return Some(*action);
        }
        if chord.key == Key::Char('=') && chord.modifiers.shift {
            let plus =
                Chord { modifiers: Modifiers { shift: false, ..chord.modifiers }, key: Key::Char('+') };
            return self.lookup.get(&plus).copied();
        }
        None
    }

    /// The action of `chord`, else (for keyboard layouts where a punctuation key of Safari's
    /// chords needs AltGr) of the same key position on a US layout, `us_char`.
    pub fn action_for_key(&self, chord: &Chord, us_char: Option<char>) -> Option<Action> {
        self.action_for(chord).or_else(|| {
            let c = us_char.filter(|c| c.is_ascii_punctuation() && Key::Char(*c) != chord.key)?;
            self.action_for(&Chord { modifiers: chord.modifiers, key: Key::Char(c) })
        })
    }

    /// The action's chords: its own first, then any extra defaults (F5 for Reload).
    pub fn chords_for(&self, action: Action) -> &[Chord] {
        self.bindings.get(&action).map_or(&[], Vec::as_slice)
    }

    /// The action's chord, if it has one.
    pub fn chord_for(&self, action: Action) -> Option<&Chord> {
        self.chords_for(action).first()
    }

    /// Every action bound to `chord` (more than one is a conflict).
    pub fn actions_with(&self, chord: &Chord) -> Vec<Action> {
        self.bindings.iter().filter(|(_, c)| c.contains(chord)).map(|(a, _)| *a).collect()
    }

    pub fn conflicts(&self) -> &[KeymapConflict] {
        &self.conflicts
    }
}

/// The default chord of `action` (Safari's, moved to Linux), if it has one.
pub fn default_chord(action: Action) -> Option<Chord> {
    default_bindings().remove(&action).and_then(|c| c.into_iter().next())
}

/// The defaults: Safari's shortcuts on Linux (see the module docs and
/// `docs/keyboard-shortcuts.md`). Actions Safari has no shortcut for start without one; the
/// video player's keys are Axion's own.
pub(crate) fn default_bindings() -> BTreeMap<Action, Vec<Chord>> {
    let mut map = BTreeMap::new();
    for action in Action::every() {
        map.insert(action, Vec::new());
    }
    let mut bind = |action: Action, chord: &str| {
        if let Ok(chord) = chord.parse() {
            map.insert(action, vec![chord]);
        }
    };
    // Tabs
    bind(Action::NewTab, "Ctrl+T"); // ⌘T
    bind(Action::NewPrivateTab, "Ctrl+Alt+Shift+N"); // Safari has none; next to ⇧⌘N, New Private Window
    bind(Action::CloseTab, "Ctrl+W"); // ⌘W
    bind(Action::ReopenClosedTab, "Ctrl+Shift+T"); // ⇧⌘T
    bind(Action::NextTab, "Ctrl+Tab"); // ⌃Tab (also ⇧⌘])
    bind(Action::PreviousTab, "Ctrl+Shift+Tab"); // ⌃⇧Tab (also ⇧⌘[)
    for n in 1..=8u8 {
        bind(Action::SelectTab(n), &format!("Ctrl+{n}")); // ⌘1…⌘8
    }
    bind(Action::SelectLastTab, "Ctrl+9"); // ⌘9
    bind(Action::TabOverview, "Ctrl+Shift+\\"); // ⇧⌘\
    // Navigation
    bind(Action::FocusAddressBar, "Ctrl+L"); // ⌘L
    bind(Action::FocusToolbar, "F10"); // Chrome and Firefox's Alt / F10 (Safari has none)
    bind(Action::CycleFocus, "F6"); // Safari has none (macOS: Ctrl+F6 / Tab); F6 as in Linux browsers
    bind(Action::Back, "Alt+Left"); // ⌘[ (Linux form: works on every layout)
    bind(Action::Forward, "Alt+Right"); // ⌘]
    bind(Action::Reload, "Ctrl+R"); // ⌘R
    bind(Action::HardReload, "Ctrl+Alt+R"); // ⌥⌘R, Reload Page From Origin
    bind(Action::Stop, "Ctrl+."); // ⌘.
    bind(Action::GoHome, "Ctrl+Shift+H"); // ⇧⌘H
    // Page
    bind(Action::Find, "Ctrl+F"); // ⌘F
    bind(Action::FindNext, "Ctrl+G"); // ⌘G
    bind(Action::FindPrevious, "Ctrl+Shift+G"); // ⇧⌘G
    bind(Action::ZoomIn, "Ctrl++"); // ⌘+
    bind(Action::ZoomOut, "Ctrl+-"); // ⌘-
    bind(Action::ZoomReset, "Ctrl+0"); // ⌘0, Actual Size
    bind(Action::Print, "Ctrl+P"); // ⌘P
    bind(Action::Paste, "Ctrl+V"); // ⌘V
    bind(Action::PastePlainText, "Ctrl+Alt+Shift+V"); // ⌥⇧⌘V, Paste and Match Style
    bind(Action::ToggleReader, "Ctrl+Shift+R"); // ⇧⌘R
    // Bookmarks & history
    bind(Action::BookmarkPage, "Ctrl+D"); // ⌘D
    bind(Action::ShowBookmarks, "Ctrl+Alt+1"); // ⌃⌘1, Bookmarks sidebar
    bind(Action::ShowHistory, "Ctrl+Y"); // ⌘Y
    bind(Action::OpenPlaylist, "Ctrl+Alt+2"); // ⌃⌘2, Reading List sidebar
    bind(Action::PlaylistAdd, "Ctrl+Shift+D"); // ⇧⌘D, Add to Reading List
    bind(Action::ShowDownloads, "Ctrl+Super+L"); // ⌥⌘L (Ctrl+Alt+L locks many desktops)
    // Windows
    bind(Action::NewWindow, "Ctrl+N"); // ⌘N
    bind(Action::NewPrivateWindow, "Ctrl+Shift+N"); // ⇧⌘N
    bind(Action::CloseWindow, "Ctrl+Shift+W"); // ⇧⌘W
    bind(Action::MinimizeWindow, "Ctrl+M"); // ⌘M
    bind(Action::ToggleSidebar, "Ctrl+Shift+L"); // ⇧⌘L
    bind(Action::ToggleFullscreen, "F11"); // ⌃⌘F (F11: the Linux key for it)
    bind(Action::OpenSettings, "Ctrl+,"); // ⌘,
    bind(Action::OpenHelp, "F1"); // Safari: Help menu; F1 as in Linux and Windows browsers
    bind(Action::RenameGroup, "F2"); // no Safari equivalent; F2 renames in file managers and editors
    bind(Action::SearchEverything, "Ctrl+K"); // no Safari equivalent (Spotlight is ⌘Space)
    bind(Action::Quit, "Ctrl+Q"); // ⌘Q
    bind(Action::ContextMenu, "ContextMenu"); // the PC Menu key (Safari: Control-click)
    // Developer
    bind(Action::DevTools, "Ctrl+Alt+I"); // ⌥⌘I, Web Inspector
    bind(Action::DevToolsConsole, "Ctrl+Alt+C"); // ⌥⌘C, JavaScript Console
    bind(Action::ViewSource, "Ctrl+Alt+U"); // ⌥⌘U, Page Source
    // Safari's ⌥⌘R is Reload Page From Origin here; Chrome's device toolbar key instead.
    bind(Action::ToggleResponsiveMode, "Ctrl+Shift+M");
    // The fullscreen video player (Axion's own; Safari: Esc exits full-screen view).
    bind(Action::MediaPlayPause, "Space");
    bind(Action::MediaSeekBack, "Left");
    bind(Action::MediaSeekForward, "Right");
    bind(Action::MediaVolumeUp, "Up");
    bind(Action::MediaVolumeDown, "Down");
    bind(Action::MediaMute, "M");
    bind(Action::MediaFullscreen, "F");
    bind(Action::MediaExitFullscreen, "Escape");
    bind(Action::MediaCaptions, "C");
    bind(Action::MediaPictureInPicture, "P");
    bind(Action::MediaSlower, "Shift+,");
    bind(Action::MediaFaster, "Shift+.");
    // The function keys of other browsers, as extra chords of actions that have their own
    // (a user's chord for the action replaces them all). Chrome and Firefox: F5 reloads, Ctrl+F5
    // and Shift+F5 reload without the cache, F3 / Shift+F3 step through the finds, F12 and
    // Ctrl+Shift+I open the developer tools, F6 moves the focus (Shift+F6 as well). Ctrl+Shift+R
    // stays the Reader's (Safari's).
    for (action, extra) in EXTRA_DEFAULTS {
        if let (Some(chords), Ok(chord)) = (map.get_mut(action), extra.parse::<Chord>()) {
            chords.push(chord);
        }
    }
    map
}

/// Further default chords of actions that already have one (see [`default_bindings`]).
pub(crate) const EXTRA_DEFAULTS: &[(Action, &str)] = &[
    (Action::Reload, "F5"),
    (Action::HardReload, "Ctrl+F5"),
    (Action::HardReload, "Shift+F5"),
    (Action::FindNext, "F3"),
    (Action::FindPrevious, "Shift+F3"),
    (Action::CycleFocus, "Shift+F6"),
    (Action::DevTools, "F12"),
    (Action::DevTools, "Ctrl+Shift+I"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(s: &str) -> Chord {
        s.parse().unwrap()
    }

    fn overrides(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(a, c)| ((*a).to_owned(), (*c).to_owned())).collect()
    }

    #[test]
    fn every_default_round_trips_through_its_text() {
        for action in Action::every() {
            if let Some(c) = default_chord(action) {
                let text = c.to_string();
                assert_eq!(text.parse::<Chord>().unwrap(), c, "{action}: {text}");
            }
        }
        assert_eq!(chord("ctrl+shift+t").to_string(), "Ctrl+Shift+T");
        assert_eq!(chord("Shift+Ctrl+Alt+v").to_string(), "Ctrl+Alt+Shift+V");
        assert_eq!(chord("Ctrl++").to_string(), "Ctrl++");
        assert_eq!(chord("Ctrl+Super+l").to_string(), "Ctrl+Super+L");
    }

    #[test]
    fn new_private_tab_has_its_own_default_chord() {
        let keymap = Keymap::default();
        assert_eq!(keymap.chord_for(Action::NewPrivateTab), Some(&chord("Ctrl+Alt+Shift+N")));
        assert_eq!(keymap.action_for(&chord("Ctrl+Alt+Shift+N")), Some(Action::NewPrivateTab));
        assert_eq!("new_private_tab".parse::<Action>().ok(), Some(Action::NewPrivateTab));
    }

    #[test]
    fn defaults_have_no_duplicates() {
        let keymap = Keymap::default();
        assert!(keymap.conflicts().is_empty(), "{:?}", keymap.conflicts());
        for action in Action::every() {
            let extra = EXTRA_DEFAULTS.iter().filter(|(a, _)| *a == action).count();
            assert!(keymap.chords_for(action).len() <= 1 + extra, "{action}");
        }
    }

    #[test]
    fn defaults_are_safaris_on_linux() {
        let keymap = Keymap::default();
        for (keys, action) in [
            ("Ctrl+T", Action::NewTab),
            ("Ctrl+W", Action::CloseTab),
            ("Ctrl+Shift+T", Action::ReopenClosedTab),
            ("Ctrl+Tab", Action::NextTab),
            ("Ctrl+Shift+Tab", Action::PreviousTab),
            ("Ctrl+3", Action::SelectTab(3)),
            ("Ctrl+9", Action::SelectLastTab),
            ("Ctrl+Shift+\\", Action::TabOverview),
            ("Ctrl+L", Action::FocusAddressBar),
            ("Ctrl+R", Action::Reload),
            ("Ctrl+Shift+R", Action::ToggleReader),
            ("Ctrl+,", Action::OpenSettings),
            ("Ctrl+Y", Action::ShowHistory),
            ("Ctrl+Alt+1", Action::ShowBookmarks),
            ("Ctrl+Alt+I", Action::DevTools),
            ("Ctrl+Q", Action::Quit),
            ("Escape", Action::MediaExitFullscreen),
            ("ContextMenu", Action::ContextMenu),
        ] {
            assert_eq!(keymap.action_for(&chord(keys)), Some(action), "{keys}");
        }
        // The old Alt scheme is gone.
        assert_eq!(keymap.action_for(&chord("Alt+T")), None);
        assert!(keymap.chords_for(Action::Lock).is_empty());
    }

    #[test]
    fn the_plus_key_of_us_layouts_zooms_in() {
        let keymap = Keymap::default();
        assert_eq!(keymap.action_for(&chord("Ctrl+Shift+=")), Some(Action::ZoomIn));
        assert_eq!(keymap.action_for(&chord("Ctrl++")), Some(Action::ZoomIn));
    }

    #[test]
    fn a_us_punctuation_position_is_the_fallback() {
        let keymap = Keymap::default();
        // German layout: the key at the US "\" position types "#".
        assert_eq!(keymap.action_for_key(&chord("Ctrl+Shift+#"), Some('\\')), Some(Action::TabOverview));
        // Letters never fall back (Ctrl+Z on a German layout is not Ctrl+Y).
        assert_eq!(keymap.action_for_key(&chord("Ctrl+Z"), Some('y')), None);
    }

    #[test]
    fn every_action_parses_back_from_its_name() {
        for action in Action::every() {
            assert_eq!(action.to_string().parse::<Action>().unwrap(), action);
        }
        assert!("select_tab_9".parse::<Action>().is_err());
    }

    #[test]
    fn labels_use_words_not_symbols() {
        for action in Action::every() {
            if let Some(c) = default_chord(action) {
                let label = c.label();
                assert!(!label.chars().any(|ch| "⌘⌥⇧⌃↩⎋⇥⌫⌦←→↑↓".contains(ch)), "{label}");
                assert!(!label.contains("Cmd") && !label.contains("Command") && !label.contains("Option"));
                assert!(!label.contains("(key)"), "{label}");
            }
        }
        assert_eq!(chord("Ctrl+Shift+T").label(), "Ctrl+Shift+T");
        assert_eq!(chord("Ctrl+Alt+Shift+V").label(), "Ctrl+Alt+Shift+V");
        assert_eq!(chord("Ctrl++").label(), "Ctrl+Plus");
        assert_eq!(chord("Alt+Left").label(), "Alt+Left Arrow");
        assert_eq!(chord("Space").label(), "Space");
        assert_eq!(chord("Escape").label(), "Esc");
        assert_eq!(chord("F11").label(), "F11");
        assert_eq!(chord("Ctrl+Super+L").label(), "Ctrl+Super+L");
    }

    #[test]
    fn labels_in_german() {
        let german = axion_i18n::Language::from_code("de").unwrap();
        let catalog = |english: &str| axion_i18n::translation(german, english).map(key_word);
        assert_eq!(catalog("Ctrl (key)").as_deref(), Some("Strg"));
        assert_eq!(catalog("Shift (key)").as_deref(), Some("Umschalt"));
        assert_eq!(catalog("Enter (key)").as_deref(), Some("Eingabe"));
        assert_eq!(catalog("Delete (key)").as_deref(), Some("Entf"));
        assert_eq!(catalog("Home (key)").as_deref(), Some("Pos1"));
        assert_eq!(catalog("End (key)").as_deref(), Some("Ende"));
        assert_eq!(catalog("Page Up (key)").as_deref(), Some("Bild auf"));
        assert_eq!(catalog("Page Down (key)").as_deref(), Some("Bild ab"));
        assert_eq!(catalog("Space (key)").as_deref(), Some("Leertaste"));
        assert_eq!(catalog("Esc (key)").as_deref(), Some("Esc"));
        assert_eq!(catalog("Tab (key)").as_deref(), Some("Tab"));
        // Whole chords, as the German interface shows them.
        let de = |english: &'static str| axion_i18n::translation(german, english).unwrap_or(english);
        assert_eq!(chord("Ctrl+Shift+T").label_with(de), "Strg+Umschalt+T");
        assert_eq!(chord("Alt+PageDown").label_with(de), "Alt+Bild ab");
        assert_eq!(chord("Ctrl+Alt+Delete").label_with(de), "Strg+Alt+Entf");
    }

    #[test]
    fn capture_turns_key_events_into_bindings() {
        let a = Action::NewTab;
        assert_eq!(capture(a, &CaptureInput::ModifierDown), Captured::Waiting);
        assert_eq!(capture(a, &CaptureInput::ModifierUp { others_held: true }), Captured::Waiting);
        assert_eq!(capture(a, &CaptureInput::ModifierUp { others_held: false }), Captured::Cancel);
        assert_eq!(capture(a, &CaptureInput::Key(chord("Escape"))), Captured::Cancel);
        assert_eq!(capture(a, &CaptureInput::Key(chord("Backspace"))), Captured::Clear);
        assert_eq!(capture(a, &CaptureInput::Key(chord("Delete"))), Captured::Clear);
        assert_eq!(
            capture(a, &CaptureInput::Key(chord("Ctrl+Shift+T"))),
            Captured::Bind(chord("Ctrl+Shift+T"))
        );
        assert_eq!(capture(a, &CaptureInput::Key(chord("F5"))), Captured::Bind(chord("F5")));
        assert_eq!(
            capture(a, &CaptureInput::Key(chord("Ctrl+Backspace"))),
            Captured::Bind(chord("Ctrl+Backspace"))
        );
        assert_eq!(capture(a, &CaptureInput::Key(chord("Super+K"))), Captured::Bind(chord("Super+K")));
        // Typing keys alone: only for the video player.
        assert_eq!(capture(a, &CaptureInput::Key(chord("K"))), Captured::Refused(Refusal::Typing));
        assert_eq!(capture(a, &CaptureInput::Key(chord("Shift+K"))), Captured::Refused(Refusal::Typing));
        assert_eq!(capture(a, &CaptureInput::Key(chord("Space"))), Captured::Refused(Refusal::Typing));
        assert_eq!(
            capture(Action::MediaPlayPause, &CaptureInput::Key(chord("K"))),
            Captured::Bind(chord("K"))
        );
        // Reserved chords.
        for reserved in ["Alt+F4", "Ctrl+C", "Ctrl+Z", "Ctrl+Alt+Delete", "Ctrl+Alt+F2", "Shift+Tab"] {
            assert_eq!(
                capture(a, &CaptureInput::Key(chord(reserved))),
                Captured::Refused(Refusal::Reserved),
                "{reserved}"
            );
        }
    }

    #[test]
    fn conflicts_are_found_and_reported() {
        let keymap = Keymap::with_overrides(&overrides(&[("find", "Ctrl+B"), ("print", "Ctrl+B")]));
        assert_eq!(keymap.actions_with(&chord("Ctrl+B")), vec![Action::Find, Action::Print]);
        assert_eq!(keymap.conflicts().len(), 1);
        assert_eq!(keymap.conflicts()[0].kept, Action::Find);
        assert_eq!(keymap.action_for(&chord("Ctrl+B")), Some(Action::Find));
    }

    #[test]
    fn explicit_user_chords_win_over_new_defaults() {
        let keymap = Keymap::with_overrides(&overrides(&[("find", "Ctrl+T")]));
        assert_eq!(keymap.action_for(&chord("Ctrl+T")), Some(Action::Find));
        assert!(keymap.conflicts().is_empty(), "{:?}", keymap.conflicts());
        assert!(keymap.chords_for(Action::NewTab).is_empty());
    }

    #[test]
    fn overrides_replace_clear_and_skip_bad_entries() {
        let keymap = Keymap::with_overrides(&overrides(&[
            ("toggle_sidebar", "Ctrl+B"),
            ("tab_overview", ""),
            ("no_such_action", "Ctrl+J"),
            ("reload", "Hyper+R"),
        ]));
        assert_eq!(keymap.action_for(&chord("Ctrl+B")), Some(Action::ToggleSidebar));
        assert_eq!(keymap.action_for(&chord("Ctrl+Shift+L")), None);
        assert!(keymap.chords_for(Action::TabOverview).is_empty());
        assert_eq!(keymap.action_for(&chord("Ctrl+J")), None);
        // A chord that doesn't parse keeps the default.
        assert_eq!(keymap.chord_for(Action::Reload), Some(&chord("Ctrl+R")));
    }

    #[test]
    fn function_keys_of_other_browsers_are_bound() {
        let keymap = Keymap::default();
        for (keys, action) in [
            ("F1", Action::OpenHelp),
            ("F2", Action::RenameGroup),
            ("F3", Action::FindNext),
            ("Shift+F3", Action::FindPrevious),
            ("Ctrl+G", Action::FindNext),
            ("Ctrl+Shift+G", Action::FindPrevious),
            ("F5", Action::Reload),
            ("Ctrl+R", Action::Reload),
            ("Ctrl+F5", Action::HardReload),
            ("Shift+F5", Action::HardReload),
            ("F6", Action::CycleFocus),
            ("Shift+F6", Action::CycleFocus),
            ("F10", Action::FocusToolbar),
            ("F11", Action::ToggleFullscreen),
            ("F12", Action::DevTools),
            ("Ctrl+Shift+I", Action::DevTools),
            ("Ctrl+L", Action::FocusAddressBar),
        ] {
            assert_eq!(keymap.action_for(&chord(keys)), Some(action), "{keys}");
        }
        // The action's own chord comes first, and every extra can be captured in Settings.
        assert_eq!(keymap.chord_for(Action::Reload), Some(&chord("Ctrl+R")));
        assert_eq!(keymap.chord_for(Action::DevTools), Some(&chord("Ctrl+Alt+I")));
        for (action, text) in EXTRA_DEFAULTS {
            let c = chord(text);
            assert!(keymap.chords_for(*action).contains(&c), "{action}: {text}");
            assert_eq!(check_binding(*action, &c), Ok(()), "{text}");
        }
        // A user's chord for the action replaces its extras too.
        let own = Keymap::with_overrides(&overrides(&[("reload", "Ctrl+Alt+Shift+R")]));
        assert_eq!(own.action_for(&chord("F5")), None);
        // Another action's explicit chord wins over an extra default.
        let taken = Keymap::with_overrides(&overrides(&[("find", "F5")]));
        assert_eq!(taken.action_for(&chord("F5")), Some(Action::Find));
        assert!(taken.conflicts().is_empty(), "{:?}", taken.conflicts());
    }

    #[test]
    fn parses_chords() {
        let c = chord("Ctrl+Shift+L");
        assert!(c.modifiers.ctrl && c.modifiers.shift && !c.modifiers.alt);
        assert_eq!(c.key, Key::Char('l'));
        assert_eq!(chord("ctrl++").key, Key::Char('+'));
        assert_eq!(chord("Alt+ArrowLeft").key, Key::Named("Left".into()));
        assert_eq!(chord("F11").key, Key::Named("F11".into()));
        assert_eq!(chord("Menu").to_string(), "ContextMenu");
        assert!("Hyper+X".parse::<Chord>().is_err());
        assert!("Ctrl+Bogus".parse::<Chord>().is_err());
    }
}
