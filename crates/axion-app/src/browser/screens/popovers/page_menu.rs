//! The page menu (the button at the left of the address field), a menu as in Safari: Reader,
//! Translate, Zoom and Find first, then what to do with the page (bookmark, Playlist, copy the
//! link, Website Info), then Print, Screenshot and the tools, then the window and app items
//! Axion has no menu bar for.

use axion_config::{Action as KeyAction, Chord};
use axion_i18n::tr;
use axion_kit::controls::menu::MenuPlacement;
use axion_kit::{KeyId, Ui};

use super::{Kind, Msg, ScreenMsg};
use crate::browser::Browser;
use crate::menu::MenuAction;

/// What the menu offers for the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub bookmarked: bool,
    /// "125%".
    pub zoom: String,
    /// Reader view: `None` when the page has no article, else whether it is up.
    pub reader: Option<bool>,
    /// Translate is offered (`Some(translated)`).
    pub translate: Option<bool>,
    pub playlist: bool,
    pub devtools: bool,
    /// Page info has something to say (a page from the web or a file).
    pub page_info: bool,
    /// The keymap's chords of the items' actions.
    pub chords: Vec<(KeyAction, Chord)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// An item the old page menu had (handled by `Browser::menu_action`).
    Menu(MenuAction),
    Translate,
    WebsiteInfo,
}

pub(super) fn state(b: &Browser) -> State {
    let Some(tab) = b.tabs.active() else { return State::default() };
    let bookmarked = b.store.as_ref().and_then(|s| s.bookmark_for(&tab.url).ok().flatten()).is_some();
    let actions = [
        KeyAction::ToggleReader,
        KeyAction::Find,
        KeyAction::Print,
        KeyAction::Screenshot,
        KeyAction::DevTools,
        KeyAction::NewWindow,
        KeyAction::ZoomIn,
        KeyAction::ZoomOut,
        KeyAction::ZoomReset,
    ];
    let chords = actions
        .into_iter()
        .filter_map(|a| b.keymap.chords_for(a).first().map(|c| (a, c.clone())))
        .collect();
    State {
        bookmarked,
        zoom: crate::zoom::label(tab.zoom),
        reader: b.reader_state(),
        translate: b.toolbar_ui.translate,
        playlist: !b.playlist_ui.candidates.is_empty(),
        devtools: b.config.devtools.enabled,
        page_info: !crate::home::is_home_url(&tab.url) && tab.url != "about:blank",
        chords,
    }
}

/// The menu, under the page menu button (`anchor`); `*open` turns false when it closes.
pub(super) fn view(ui: &mut Ui<ScreenMsg>, key: &'static str, open: &mut bool, anchor: KeyId, s: &State) {
    let chord = |a: KeyAction| s.chords.iter().find(|(x, _)| *x == a).map(|(_, c)| c.clone());
    let menu = |a: MenuAction| ScreenMsg::Popover(Msg::PageMenu(Action::Menu(a)));
    let own = |a: Action| ScreenMsg::Popover(Msg::PageMenu(a));
    ui.menu(key, open, MenuPlacement::Below(anchor), |m| {
        let reader = if s.reader == Some(true) { tr("Hide Reader") } else { tr("Show Reader") };
        let item = m.item(reader).enabled(s.reader.is_some()).on_click(menu(MenuAction::Reader));
        if let Some(c) = chord(KeyAction::ToggleReader) {
            drop(item.chord(&c));
        }
        if s.reader == Some(true) {
            m.item(tr("Reader Options…")).on_click(menu(MenuAction::ReaderOptions));
        }
        if let Some(translated) = s.translate {
            let text = if translated { tr("Show Original…") } else { tr("Translate…") };
            m.item(text).on_click(own(Action::Translate));
        }
        m.separator();
        m.submenu(tr("Zoom"), |z| {
            let item = z.item(tr("Zoom In")).on_click(menu(MenuAction::ZoomIn));
            if let Some(c) = chord(KeyAction::ZoomIn) {
                drop(item.chord(&c));
            }
            let item = z.item(tr("Actual Size")).on_click(menu(MenuAction::ZoomReset));
            if let Some(c) = chord(KeyAction::ZoomReset) {
                drop(item.chord(&c));
            }
            let item = z.item(tr("Zoom Out")).on_click(menu(MenuAction::ZoomOut));
            if let Some(c) = chord(KeyAction::ZoomOut) {
                drop(item.chord(&c));
            }
        })
        .shortcut(&s.zoom);
        let item = m.item(tr("Find on Page…")).on_click(menu(MenuAction::FindOnPage));
        if let Some(c) = chord(KeyAction::Find) {
            drop(item.chord(&c));
        }
        m.separator();
        let (text, action) = if s.bookmarked {
            (tr("Remove Bookmark"), MenuAction::RemoveBookmark)
        } else {
            (tr("Add Bookmark"), MenuAction::AddBookmark)
        };
        m.item(text).on_click(menu(action));
        if s.playlist {
            m.item(tr("Add to Playlist")).on_click(menu(MenuAction::Playlist(crate::playlist::Command::Add)));
        }
        m.item(tr("Copy Link")).on_click(menu(MenuAction::CopyLink));
        if s.page_info {
            m.item(tr("Website Info…")).on_click(own(Action::WebsiteInfo));
        }
        m.separator();
        let item = m.item(tr("Print or Save as PDF…")).on_click(menu(MenuAction::Print));
        if let Some(c) = chord(KeyAction::Print) {
            drop(item.chord(&c));
        }
        let item = m.item(tr("Screenshot…")).on_click(menu(MenuAction::Screenshot));
        if let Some(c) = chord(KeyAction::Screenshot) {
            drop(item.chord(&c));
        }
        m.item(tr("Reload Without Cache")).on_click(menu(MenuAction::HardReload));
        if s.devtools {
            let item = m.item(tr("Developer Tools")).on_click(menu(MenuAction::DevTools));
            if let Some(c) = chord(KeyAction::DevTools) {
                drop(item.chord(&c));
            }
        }
        m.separator();
        m.item(tr("Show Playlist")).on_click(menu(MenuAction::Playlist(crate::playlist::Command::Show)));
        let item = m.item(tr("New Window")).on_click(menu(MenuAction::NewWindow));
        if let Some(c) = chord(KeyAction::NewWindow) {
            drop(item.chord(&c));
        }
        m.item(tr("Settings…")).on_click(menu(MenuAction::Settings));
        m.item(tr("Check for Updates…")).on_click(menu(MenuAction::CheckForUpdates));
    });
}

impl Browser {
    /// The page menu button: opens the menu, or closes it.
    pub(crate) fn open_page_menu(&mut self) {
        if self.tabs.active().is_none() {
            return;
        }
        self.toggle_popover(Kind::PageMenu);
    }

    pub(super) fn page_menu_action(&mut self, action: Action) {
        self.close_popover(Kind::PageMenu);
        match action {
            Action::Menu(a) => self.menu_action(a),
            Action::Translate => self.translate_button_clicked(),
            Action::WebsiteInfo => self.open_page_info_from(Kind::PageMenu),
        }
    }
}
