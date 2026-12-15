//! What each toolbar item ([`ToolbarItem`], `[toolbar]` in `config.toml`) looks like: its glyph,
//! name, a short description and its group in the edit mode's item tray. What a click
//! does is the toolbar's (`browser/screens/toolbar.rs`, `click`); the toolbar's layout model is
//! documented in `axion-config/src/toolbar.rs`.
//!
//! Choices offered in "Add Item" are [`Choice`]s: one item, or a pill of several (Back/Forward,
//! Zoom) added at once.

use axion_config::{ToolbarEntry, ToolbarItem};
use axion_i18n::tr_mark;
use axion_kit::Icon;

/// The groups of the "Add Item" list, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Navigation,
    Tabs,
    Page,
    Library,
    Tools,
    Spaces,
}

impl Group {
    pub const ALL: [Group; 6] =
        [Group::Navigation, Group::Tabs, Group::Page, Group::Library, Group::Tools, Group::Spaces];

    /// Its heading (English; `tr` it).
    pub fn title(self) -> &'static str {
        match self {
            Group::Navigation => tr_mark("Navigation"),
            Group::Tabs => tr_mark("Tabs & Windows"),
            Group::Page => tr_mark("This Page"),
            Group::Library => tr_mark("Library"),
            Group::Tools => tr_mark("Tools"),
            Group::Spaces => tr_mark("Spaces"),
        }
    }
}

/// An item's look (texts in English; `tr` them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub icon: Icon,
    pub label: &'static str,
    pub description: &'static str,
    pub group: Group,
}

/// The look of `item`.
pub fn info(item: ToolbarItem) -> Info {
    use Group as G;
    use ToolbarItem as I;
    let (icon, label, description, group) = match item {
        I::Sidebar => {
            (Icon::Sidebar, tr_mark("Sidebar"), tr_mark("Shows or hides the sidebar."), G::Navigation)
        }
        I::TabGroups => (
            Icon::TabGroup,
            tr_mark("Tab Groups"),
            tr_mark("The shown tab group, or a menu to make one."),
            G::Tabs,
        ),
        I::Back => (Icon::ChevronLeft, tr_mark("Back"), tr_mark("The previous page."), G::Navigation),
        I::Forward => (Icon::ChevronRight, tr_mark("Forward"), tr_mark("The next page."), G::Navigation),
        I::Home => (Icon::Home, tr_mark("Home"), tr_mark("Opens your homepage."), G::Navigation),
        I::Reload => (
            Icon::Reload,
            tr_mark("Reload"),
            tr_mark("Reloads the page; stops it while it loads."),
            G::Navigation,
        ),
        I::Shields => (
            Icon::ShieldHalf,
            tr_mark("Shields"),
            tr_mark("What was blocked on this site, and the site's protection."),
            G::Page,
        ),
        I::Extensions => (Icon::PuzzlePiece, tr_mark("Extensions"), tr_mark("Your extensions."), G::Tools),
        I::Downloads => (
            Icon::DownloadCircle,
            tr_mark("Downloads"),
            tr_mark("Your downloads, while there are any."),
            G::Library,
        ),
        I::Share => (Icon::Share, tr_mark("Share"), tr_mark("Shares the page's address."), G::Page),
        I::NewTab => (Icon::Plus, tr_mark("New Tab"), tr_mark("Opens a new tab."), G::Tabs),
        I::TabOverview => (
            Icon::TabOverview,
            tr_mark("Tab Overview"),
            tr_mark("All tabs of the window at a glance."),
            G::Tabs,
        ),
        I::Reader => (Icon::Book, tr_mark("Reader"), tr_mark("Shows the article without clutter."), G::Page),
        I::Translate => {
            (Icon::Translate, tr_mark("Translate"), tr_mark("Translates the page on this device."), G::Page)
        }
        I::ZoomOut => (Icon::ZoomOut, tr_mark("Zoom Out"), tr_mark("Makes the page smaller."), G::Page),
        I::ZoomIn => (Icon::ZoomIn, tr_mark("Zoom In"), tr_mark("Makes the page larger."), G::Page),
        I::AddBookmark => {
            (Icon::BookmarkAdd, tr_mark("Add Bookmark"), tr_mark("Bookmarks the page."), G::Library)
        }
        I::Bookmarks => (Icon::Bookmark, tr_mark("Bookmarks"), tr_mark("Shows your bookmarks."), G::Library),
        I::History => {
            (Icon::History, tr_mark("History"), tr_mark("Shows the pages you visited."), G::Library)
        }
        I::ReadingList => {
            (Icon::Glasses, tr_mark("Reading List"), tr_mark("Pages saved to read later."), G::Library)
        }
        I::Playlist => (
            Icon::Playlist,
            tr_mark("Playlist"),
            tr_mark("Videos and audio saved to play later."),
            G::Library,
        ),
        I::Print => {
            (Icon::Printer, tr_mark("Print"), tr_mark("Prints the page or saves it as PDF."), G::Page)
        }
        I::Screenshot => {
            (Icon::Screenshot, tr_mark("Screenshot"), tr_mark("Takes a picture of the page."), G::Tools)
        }
        I::Find => (Icon::Search, tr_mark("Find on Page"), tr_mark("Searches the page's text."), G::Page),
        I::CopyLink => (Icon::Link, tr_mark("Copy Link"), tr_mark("Copies the page's address."), G::Page),
        I::NewWindow => (Icon::NewWindow, tr_mark("New Window"), tr_mark("Opens a new window."), G::Tabs),
        I::PrivateWindow => {
            (Icon::Hand, tr_mark("New Private Window"), tr_mark("A window that leaves no history."), G::Tabs)
        }
        I::PageMenu => {
            (Icon::PageMenu, tr_mark("Page Menu"), tr_mark("Reader, zoom, translation and more."), G::Page)
        }
        I::ResponsiveMode => (
            Icon::DevicePhone,
            tr_mark("Responsive Design Mode"),
            tr_mark("Shows the page at the size of a phone, tablet or desktop."),
            G::Tools,
        ),
        I::DevTools => (
            Icon::Code,
            tr_mark("Developer Tools"),
            tr_mark("Inspects the page's code and network."),
            G::Tools,
        ),
        I::Passwords => (Icon::Key, tr_mark("Passwords"), tr_mark("Your saved passwords."), G::Library),
        I::Settings => (Icon::Settings, tr_mark("Settings"), tr_mark("Opens Settings."), G::Tools),
        I::Fullscreen => {
            (Icon::Fullscreen, tr_mark("Full Screen"), tr_mark("Fills the screen with the window."), G::Tools)
        }
        I::Mute => {
            (Icon::Volume, tr_mark("Mute Tab"), tr_mark("Silences or unmutes the shown tab."), G::Page)
        }
        I::FlexibleSpace => (
            Icon::SpaceFlexible,
            tr_mark("Flexible Space"),
            tr_mark("Takes the free room, pushing items apart."),
            G::Spaces,
        ),
        I::FixedSpace => (Icon::SpaceFixed, tr_mark("Space"), tr_mark("A gap one button wide."), G::Spaces),
    };
    Info { icon, label, description, group }
}

/// One choice of "Add Item": an item, or a pill of items added together.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub entry: ToolbarEntry,
    pub icon: Icon,
    pub label: &'static str,
    pub description: &'static str,
    pub group: Group,
}

/// The pills offered as one choice (shown before their single items).
fn pairs() -> [Choice; 2] {
    [
        Choice {
            entry: ToolbarEntry::Pill(vec![ToolbarItem::Back, ToolbarItem::Forward]),
            icon: Icon::ChevronLeft,
            label: tr_mark("Back/Forward"),
            description: tr_mark("Back and Forward in one capsule."),
            group: Group::Navigation,
        },
        Choice {
            entry: ToolbarEntry::Pill(vec![ToolbarItem::ZoomOut, ToolbarItem::ZoomIn]),
            icon: Icon::ZoomIn,
            label: tr_mark("Zoom"),
            description: tr_mark("Zoom out and in, in one capsule."),
            group: Group::Page,
        },
    ]
}

/// What "Add Item" offers for `toolbar`: every item not on it (spaces always), and the pairs
/// whose items are all missing, grouped in [`Group::ALL`] order.
pub fn choices(toolbar: &axion_config::Toolbar) -> Vec<Choice> {
    let free = toolbar.available();
    let mut all: Vec<Choice> =
        pairs().into_iter().filter(|c| c.entry.items().iter().all(|i| free.contains(i))).collect();
    all.extend(free.into_iter().map(|item| {
        let i = info(item);
        Choice {
            entry: ToolbarEntry::Item(item),
            icon: i.icon,
            label: i.label,
            description: i.description,
            group: i.group,
        }
    }));
    all.sort_by_key(|c| Group::ALL.iter().position(|g| *g == c.group));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_has_a_look() {
        let mut labels = Vec::new();
        for item in ToolbarItem::ALL {
            let i = info(item);
            assert!(!i.label.is_empty() && !i.description.is_empty(), "{item:?}");
            assert!(Icon::ALL.contains(&i.icon), "{item:?}");
            labels.push(i.label);
        }
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), ToolbarItem::ALL.len(), "labels are unique");
    }

    #[test]
    fn choices_offer_what_is_missing_grouped() {
        let toolbar = axion_config::Toolbar::default();
        let c = choices(&toolbar);
        let labels: Vec<_> = c.iter().map(|c| c.label).collect();
        assert!(
            labels.contains(&"Copy Link") && labels.contains(&"Zoom") && labels.contains(&"Flexible Space")
        );
        assert!(!labels.contains(&"Back/Forward") && !labels.contains(&"Home"));
        let groups: Vec<usize> =
            c.iter().map(|c| Group::ALL.iter().position(|g| *g == c.group).unwrap_or(0)).collect();
        assert!(groups.windows(2).all(|w| w[0] <= w[1]), "grouped");
    }
}
