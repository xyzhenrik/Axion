//! Menus as data: the rows of a context menu or a button's menu ([`MenuItem`]), what choosing
//! one does ([`MenuAction`]) and where the menu opens ([`MenuAnchor`]). The kit draws them
//! (`browser/screens/menus.rs`, design spec §3.6): 24 pt rows, the accent highlight, section
//! headers, separators, submenus and the keymap's shortcuts at the right. Golden Gate menus have
//! no icons, so the rows' symbols are kept as data only.

use axion_compositor::{Icon, Rect as Frame};
use axion_config::Chord;
use glam::Vec2;

/// What a menu entry does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    AddBookmark,
    RemoveBookmark,
    /// Saves the page to the Reading List.
    AddToReadingList,
    CopyLink,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    HardReload,
    /// Chromium's developer tools for the page.
    DevTools,
    /// Responsive Design Mode on or off for the tab.
    ResponsiveMode,
    FindOnPage,
    /// Reader view on or off for the page.
    Reader,
    /// The Aa options (text size, font, theme) while in Reader view.
    ReaderOptions,
    /// Print / Save as PDF.
    Print,
    /// The screenshot tool.
    Screenshot,
    /// Another Axion window.
    NewWindow,
    Settings,
    /// Opens Settings > About & Updates and looks for a new version.
    CheckForUpdates,
    /// Switch to the account at this index of the list.
    SwitchAccount(usize),
    AddAccount,
    AccountSettings,
    /// Lock private tabs and Passwords now.
    LockAccount,
    /// A tab's context menu (see `context_menu`).
    Tab(crate::context_menu::TabCommand),
    /// A tab group header's context menu.
    Group(crate::context_menu::GroupCommand),
    /// The Playlist page's menus and the page menu's Playlist rows.
    Playlist(crate::playlist::Command),
    /// The page's context menu (right click inside the page; see `page_menu`).
    Page(crate::page_menu::PageCommand),
    /// A row of a menu of the context registry (see `context_registry`).
    Context(crate::context_registry::Verb),
    /// The start page's engine menu: the engine's index in `settings::SEARCH_ENGINES`.
    StartEngine(usize),
}

/// Where a menu opens (logical px).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuAnchor {
    /// Its top left at a point (a right click); it moves to stay inside the window.
    Point(Vec2),
    /// Below a control, left edges aligned; above it when there is no room below.
    Below(Frame),
}

/// One row of a menu.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    /// The row's symbol (data only: Golden Gate menus draw none).
    pub icon: Option<Icon>,
    pub label: String,
    /// The keymap's shortcut for what the row does, at the row's right.
    pub shortcut: Option<Chord>,
    /// Secondary text at the right instead of a shortcut (a value: the current zoom).
    pub detail: Option<String>,
    /// A checkmark before the title (the current account, the current engine).
    pub checked: bool,
    /// A separator above the row.
    pub separated: bool,
    /// The row does nothing now (dimmed, not choosable).
    pub disabled: bool,
    /// A section header above the row.
    pub caption: Option<String>,
    /// The rows of a submenu (the row gets a chevron and opens it).
    pub submenu: Vec<MenuItem>,
    /// The row closes or deletes something (macOS draws it like any other row; kept so the
    /// rules stay tested).
    pub destructive: bool,
    pub action: MenuAction,
}

impl MenuItem {
    pub fn new(icon: Icon, label: &str, action: MenuAction) -> Self {
        Self {
            icon: Some(icon),
            label: label.to_owned(),
            shortcut: None,
            detail: None,
            checked: false,
            separated: false,
            disabled: false,
            caption: None,
            submenu: Vec::new(),
            destructive: false,
            action,
        }
    }

    /// The shortcut shown at the right.
    pub fn with_shortcut(mut self, chord: Option<Chord>) -> Self {
        self.shortcut = chord;
        self
    }

    pub fn with_submenu(mut self, items: Vec<MenuItem>) -> Self {
        self.submenu = items;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn separated(mut self) -> Self {
        self.separated = true;
        self
    }

    /// Marks the row as destructive (closing, deleting).
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Dims the row and makes it inert unless `enabled`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.disabled = !enabled;
        self
    }
}

/// The one open menu of the window (context menus, the account menu, the start page's and the
/// Playlist's menus): what it shows and where. The kit view is `browser/screens/menus.rs`.
#[derive(Default)]
pub struct ContextMenus {
    open: Option<OpenMenu>,
    serial: u64,
}

/// What kind of thing a menu belongs to (some close when their owner goes away).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuOwner {
    #[default]
    Chrome,
    /// The page's own context menu.
    Page,
    /// The account menu.
    Account,
    /// The start page's engine menu.
    StartPage,
    /// The Playlist page's menus.
    Playlist,
}

/// An open menu.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenMenu {
    /// Counts menus: a new menu is a new kit widget (its highlight starts fresh).
    pub serial: u64,
    pub items: std::rc::Rc<Vec<MenuItem>>,
    pub anchor: MenuAnchor,
    pub owner: MenuOwner,
}

impl ContextMenus {
    /// Opens a menu of `items` at `anchor` in place of any other.
    pub fn open(&mut self, anchor: MenuAnchor, items: Vec<MenuItem>, owner: MenuOwner) {
        if items.is_empty() {
            self.open = None;
            return;
        }
        self.serial += 1;
        self.open = Some(OpenMenu { serial: self.serial, items: std::rc::Rc::new(items), anchor, owner });
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether the open menu belongs to `owner`.
    pub fn is_open_for(&self, owner: MenuOwner) -> bool {
        self.open.as_ref().is_some_and(|m| m.owner == owner)
    }

    /// Whether the page's own menu is the one open.
    pub fn page_open(&self) -> bool {
        self.is_open_for(MenuOwner::Page)
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// Closes the menu of `owner` if it is the open one.
    pub fn close_for(&mut self, owner: MenuOwner) {
        if self.is_open_for(owner) {
            self.open = None;
        }
    }

    /// The kit closed menu `serial` (a choice, Esc, a click outside).
    pub fn closed(&mut self, serial: u64) {
        if self.open.as_ref().is_some_and(|m| m.serial == serial) {
            self.open = None;
        }
    }

    pub fn shown(&self) -> Option<&OpenMenu> {
        self.open.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_menu_at_a_time_and_stale_closes_are_ignored() {
        let mut menus = ContextMenus::default();
        let item = || vec![MenuItem::new(Icon::Reload, "Reload", MenuAction::HardReload)];
        menus.open(MenuAnchor::Point(Vec2::ZERO), item(), MenuOwner::Page);
        let first = menus.shown().map(|m| m.serial).unwrap_or_default();
        menus.open(MenuAnchor::Point(Vec2::ONE), item(), MenuOwner::Account);
        assert!(menus.is_open_for(MenuOwner::Account) && !menus.page_open());
        // The first menu's fade-out reports its close late: the new one stays.
        menus.closed(first);
        assert!(menus.is_open());
        menus.close_for(MenuOwner::Page);
        assert!(menus.is_open());
        menus.close_for(MenuOwner::Account);
        assert!(!menus.is_open());
        // Nothing to show: nothing opens.
        menus.open(MenuAnchor::Point(Vec2::ZERO), Vec::new(), MenuOwner::Chrome);
        assert!(!menus.is_open());
    }
}
