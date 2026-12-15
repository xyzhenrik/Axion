//! The page menu (the button at the left of the address field), a menu as in Safari but with
//! the popover arrow on its button (menu rows, keys, hover and submenus as any menu): Reader,
//! Translate, Zoom and Find first, then what to do with the page (bookmark, Reading List, Playlist, copy the
//! link, Website Info), then Print, Screenshot and the tools, then the window and app items
//! Axion has no menu bar for.

use axion_config::{Action as KeyAction, Chord};
use axion_i18n::tr;
use axion_kit::Builder;
use axion_kit::controls::menu::{MenuItem, MenuPlacement};
use axion_kit::{KeyId, Ui};

use super::{Kind, Msg, ScreenMsg};
use crate::browser::Browser;
use crate::menu::MenuAction;

/// What the menu offers for the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub bookmarked: bool,
    /// The page can go on the Reading List (`Some(saved)`: it is on it, unread).
    pub reading_list: Option<bool>,
    /// "125%".
    pub zoom: String,
    /// Reader view: `None` when the page has no article, else whether it is up.
    pub reader: Option<bool>,
    /// Translate is offered (`Some(translated)`).
    pub translate: Option<bool>,
    /// Force dark mode is on and the page has a site: `Some(darkened)` says what the site
    /// gets now (the item offers the other).
    pub darken: Option<bool>,
    pub playlist: bool,
    pub devtools: bool,
    /// Responsive Design Mode is on for the tab.
    pub responsive: bool,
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
    /// Adds the site to the pages that are never darkened, or takes it off.
    ToggleDarkening,
    WebsiteInfo,
}

/// `Some(darkened)` when force dark mode is on and the page belongs to a site.
fn darken_state(b: &Browser, url: &str) -> Option<bool> {
    let access = &b.config.preferences.accessibility;
    let host = axion_shields::site::host(url)?;
    access.force_dark.then(|| !access.force_dark_off_for(&host))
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
        KeyAction::ToggleResponsiveMode,
        KeyAction::NewWindow,
        KeyAction::ZoomIn,
        KeyAction::ZoomOut,
        KeyAction::ZoomReset,
        KeyAction::AddToReadingList,
    ];
    let chords =
        actions.into_iter().filter_map(|a| b.keymap.chords_for(a).first().map(|c| (a, c.clone()))).collect();
    let reading_list = (b.store.is_some() && crate::browser::reading_list_can_save(&tab.url)).then(|| {
        b.store
            .as_ref()
            .and_then(|s| s.reading_item_for(&tab.url).ok().flatten())
            .is_some_and(|i| !i.is_read())
    });
    State {
        bookmarked,
        reading_list,
        zoom: crate::zoom::label(tab.zoom),
        reader: b.reader_state(),
        translate: b.toolbar_ui.translate,
        darken: darken_state(b, &tab.url),
        playlist: !b.playlist_ui.candidates.is_empty(),
        devtools: b.config.devtools.enabled,
        responsive: b.responsive_of(tab.view).is_some(),
        page_info: !crate::home::is_home_url(&tab.url) && tab.url != "about:blank",
        chords,
    }
}

/// The menu, hanging from the page menu button (`anchor`) with the popover arrow centred on it;
/// `*open` turns false when it closes.
pub(super) fn view(ui: &mut Ui<ScreenMsg>, key: &'static str, open: &mut bool, anchor: KeyId, s: &State) {
    let chord = |a: KeyAction| s.chords.iter().find(|(x, _)| *x == a).map(|(_, c)| c.clone());
    let menu = |a: MenuAction| ScreenMsg::Popover(Msg::PageMenu(Action::Menu(a)));
    let own = |a: Action| ScreenMsg::Popover(Msg::PageMenu(a));
    ui.menu(key, open, MenuPlacement::Popover(anchor), |m| {
        let reader = if s.reader == Some(true) { tr("Hide Reader") } else { tr("Show Reader") };
        shortcut(
            m.item(reader).enabled(s.reader.is_some()).on_click(menu(MenuAction::Reader)),
            chord(KeyAction::ToggleReader),
        );
        if s.reader == Some(true) {
            m.item(tr("Reader Options…")).on_click(menu(MenuAction::ReaderOptions));
        }
        if let Some(translated) = s.translate {
            let text = if translated { tr("Show Original…") } else { tr("Translate…") };
            m.item(text).on_click(own(Action::Translate));
        }
        if let Some(darkened) = s.darken {
            let text = if darkened { tr("Don't Darken This Site") } else { tr("Darken This Site") };
            m.item(text).on_click(own(Action::ToggleDarkening));
        }
        m.separator();
        m.submenu(tr("Zoom"), |z| {
            shortcut(z.item(tr("Zoom In")).on_click(menu(MenuAction::ZoomIn)), chord(KeyAction::ZoomIn));
            shortcut(
                z.item(tr("Actual Size")).on_click(menu(MenuAction::ZoomReset)),
                chord(KeyAction::ZoomReset),
            );
            shortcut(z.item(tr("Zoom Out")).on_click(menu(MenuAction::ZoomOut)), chord(KeyAction::ZoomOut));
        })
        .shortcut(&s.zoom);
        shortcut(m.item(tr("Find on Page…")).on_click(menu(MenuAction::FindOnPage)), chord(KeyAction::Find));
        m.separator();
        let (text, action) = if s.bookmarked {
            (tr("Remove Bookmark"), MenuAction::RemoveBookmark)
        } else {
            (tr("Add Bookmark"), MenuAction::AddBookmark)
        };
        m.item(text).on_click(menu(action));
        // Saved and unread already: nothing to add (saving it again would only move it up).
        if let Some(saved) = s.reading_list {
            shortcut(
                m.item(tr("Add to Reading List"))
                    .enabled(!saved)
                    .on_click(menu(MenuAction::AddToReadingList)),
                chord(KeyAction::AddToReadingList),
            );
        }
        if s.playlist {
            m.item(tr("Add to Playlist")).on_click(menu(MenuAction::Playlist(crate::playlist::Command::Add)));
        }
        m.item(tr("Copy Link")).on_click(menu(MenuAction::CopyLink));
        if s.page_info {
            m.item(tr("Website Info…")).on_click(own(Action::WebsiteInfo));
        }
        m.separator();
        shortcut(
            m.item(tr("Print or Save as PDF…")).on_click(menu(MenuAction::Print)),
            chord(KeyAction::Print),
        );
        shortcut(
            m.item(tr("Screenshot…")).on_click(menu(MenuAction::Screenshot)),
            chord(KeyAction::Screenshot),
        );
        m.item(tr("Reload Without Cache")).on_click(menu(MenuAction::HardReload));
        if s.devtools {
            shortcut(
                m.item(tr("Developer Tools")).on_click(menu(MenuAction::DevTools)),
                chord(KeyAction::DevTools),
            );
            let text = if s.responsive {
                tr("Exit Responsive Design Mode")
            } else {
                tr("Enter Responsive Design Mode")
            };
            shortcut(
                m.item(text).on_click(menu(MenuAction::ResponsiveMode)),
                chord(KeyAction::ToggleResponsiveMode),
            );
        }
        m.separator();
        m.item(tr("Show Playlist")).on_click(menu(MenuAction::Playlist(crate::playlist::Command::Show)));
        shortcut(m.item(tr("New Window")).on_click(menu(MenuAction::NewWindow)), chord(KeyAction::NewWindow));
        m.item(tr("Settings…")).on_click(menu(MenuAction::Settings));
        m.item(tr("Check for Updates…")).on_click(menu(MenuAction::CheckForUpdates));
    });
}

/// Shows `chord` (if the action has one) at the item's right.
fn shortcut(item: Builder<'_, ScreenMsg, MenuItem<'_, ScreenMsg>>, chord: Option<Chord>) {
    if let Some(c) = chord {
        drop(item.chord(&c));
    }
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
            Action::ToggleDarkening => self.toggle_site_darkening(),
            Action::WebsiteInfo => self.open_page_info_from(Kind::PageMenu),
        }
    }
}
