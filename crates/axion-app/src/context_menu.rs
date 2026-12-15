//! Context menus: right-clicking a tab (separate tab bar, compact capsule, sidebar row)
//! opens a kit menu beside it (`crate::menu::ContextMenus`, drawn by
//! `browser/screens/menus.rs`); only one is open at a time. Rows that don't apply are left out,
//! and shortcuts are shown from the keymap.

use axion_compositor::Icon;
use axion_config::{Action, Keymap};
use axion_i18n::tr;

use crate::menu::{MenuAction, MenuItem};
use crate::tabs::GroupColor;

/// What a tab's context menu does with its tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabCommand {
    NewTabToTheRight,
    Reload,
    Duplicate,
    /// Moves the tab into a window of its own (with its state, as dragging it out does).
    OpenInNewWindow,
    Pin,
    Unpin,
    Mute,
    Unmute,
    Close,
    CloseOthers,
    ReopenClosed,
    BookmarkAll,
    /// Bookmarks this one tab.
    Bookmark,
    /// Saves the tab's page to the Reading List.
    AddToReadingList,
    MoveToPrivate,
    MoveToNormal,
    /// Puts the tab into a new tab group (named afterwards).
    NewGroup,
    MoveToGroup(u32),
    RemoveFromGroup,
    /// Mutes (or unmutes) every tab of the tab's site, and remembers it.
    MuteSite,
    UnmuteSite,
}

/// What a tab group header's menu does with its group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupCommand {
    NewTab,
    Rename,
    /// Opens the group sheet to pick another icon.
    ChangeIcon,
    SetColor(GroupColor),
    Ungroup,
    Close,
}

/// A group the tab menu can move its tab into.
#[derive(Clone, Debug)]
pub struct GroupChoice {
    pub id: u32,
    pub name: String,
    /// The group's icon.
    pub icon: Icon,
    /// The tab is in it already.
    pub current: bool,
}

/// What decides which rows a tab's menu has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabMenuInfo {
    pub pinned: bool,
    pub muted: bool,
    pub private: bool,
    /// Other unpinned tabs in its group (for "Close Other Tabs").
    pub others: bool,
    /// Unpinned tabs to its right.
    pub right: bool,
    /// Its group remembers closed tabs.
    pub can_reopen: bool,
    /// Bookmarks can be saved (the profile's database is open).
    pub can_bookmark: bool,
    /// The tab can go into a tab group (not private, not pinned).
    pub can_group: bool,
    /// It is in a tab group.
    pub in_group: bool,
    /// Its site is muted (by "Mute Site").
    pub site_muted: bool,
    /// It has a site to mute (a web page).
    pub has_site: bool,
}

/// One row of a tab's (or tab group's) menu, with the shortcut of `action` from the keymap at
/// its end. The one place these rows are built, so the tab menus and the address field's
/// menu never differ.
fn command_row(
    keymap: &Keymap,
    icon: Icon,
    label: &str,
    command: TabCommand,
    action: Option<Action>,
) -> MenuItem {
    MenuItem::new(icon, label, MenuAction::Tab(command))
        .with_shortcut(action.and_then(|a| keymap.chords_for(a).first().cloned()))
}

/// "Close Tab": destructive, so red.
fn close_tab_row(keymap: &Keymap) -> MenuItem {
    command_row(keymap, Icon::Close, tr("Close Tab"), TabCommand::Close, Some(Action::CloseTab))
        .separated()
        .destructive()
}

/// "Close Other Tabs": destructive, so red.
fn close_others_row(keymap: &Keymap, separated: bool) -> MenuItem {
    let row = command_row(keymap, Icon::Close, tr("Close Other Tabs"), TabCommand::CloseOthers, None);
    if separated { row.separated().destructive() } else { row.destructive() }
}

/// The rows that only concern the one tab (all but its closing), shared by the tab menus.
fn tab_rows(info: TabMenuInfo, groups: &[GroupChoice], keymap: &Keymap) -> Vec<MenuItem> {
    let item = |icon: Icon, label: &str, command: TabCommand, action: Option<Action>| {
        command_row(keymap, icon, label, command, action)
    };
    let mut items = vec![
        item(Icon::Reload, tr("Reload"), TabCommand::Reload, Some(Action::Reload)),
        item(Icon::Copy, tr("Duplicate"), TabCommand::Duplicate, None),
        item(Icon::NewWindow, tr("Open Tab in New Window"), TabCommand::OpenInNewWindow, None),
        if info.muted {
            item(Icon::Volume, tr("Unmute Tab"), TabCommand::Unmute, None)
        } else {
            item(Icon::Muted, tr("Mute Tab"), TabCommand::Mute, None)
        },
    ];
    if info.has_site {
        items.push(if info.site_muted {
            item(Icon::Volume, tr("Unmute Site"), TabCommand::UnmuteSite, None)
        } else {
            item(Icon::Muted, tr("Mute Site"), TabCommand::MuteSite, None)
        });
    }
    if info.can_bookmark {
        items.push(item(Icon::Bookmark, tr("Bookmark"), TabCommand::Bookmark, None));
        // A web page (the reading list keeps nothing else).
        if info.has_site {
            items.push(item(
                Icon::Glasses,
                tr("Add to Reading List"),
                TabCommand::AddToReadingList,
                Some(Action::AddToReadingList),
            ));
        }
    }
    if info.can_group {
        items.push(item(Icon::NewTabGroup, tr("Add to New Group"), TabCommand::NewGroup, None).separated());
        if !groups.is_empty() {
            let rows = groups
                .iter()
                .map(|g| {
                    let name = if g.name.trim().is_empty() { tr("Untitled Group") } else { g.name.as_str() };
                    MenuItem::new(g.icon, name, MenuAction::Tab(TabCommand::MoveToGroup(g.id)))
                        .checked(g.current)
                })
                .collect();
            items.push(
                MenuItem::new(Icon::TabGroup, tr("Move to Group"), MenuAction::Tab(TabCommand::NewGroup))
                    .with_submenu(rows),
            );
        }
        if info.in_group {
            items.push(item(Icon::Close, tr("Remove from Group"), TabCommand::RemoveFromGroup, None));
        }
    }
    items
}

/// The rows of a tab's context menu: short and compact, only what concerns that one tab.
/// The group-wide commands live in the menu of the group's header ([`group_items`]).
pub fn tab_items(info: TabMenuInfo, groups: &[GroupChoice], keymap: &Keymap) -> Vec<MenuItem> {
    let mut items = tab_rows(info, groups, keymap);
    items.push(close_tab_row(keymap));
    items
}

/// The rows of the menu of the address field (right click on the separate tab bar's address):
/// the current tab's own rows, then what the group header's menu adds for it (pin, private) and
/// the closing rows. Same rows as the tab menus (see [`command_row`]).
pub fn address_items(info: TabMenuInfo, groups: &[GroupChoice], keymap: &Keymap) -> Vec<MenuItem> {
    let mut items = tab_rows(info, groups, keymap);
    items.extend(pin_and_private_rows(info, keymap));
    items.push(close_tab_row(keymap));
    if info.others {
        items.push(close_others_row(keymap, false));
    }
    items
}

/// Pin / unpin and the move between normal and private browsing, for the current tab.
fn pin_and_private_rows(info: TabMenuInfo, keymap: &Keymap) -> Vec<MenuItem> {
    let item = |icon: Icon, label: &str, command: TabCommand, action: Option<Action>| {
        command_row(keymap, icon, label, command, action)
    };
    let mut items = Vec::new();
    if !info.private {
        items.push(if info.pinned {
            item(Icon::Pin, tr("Unpin Current Tab"), TabCommand::Unpin, Some(Action::PinTab)).separated()
        } else {
            item(Icon::Pin, tr("Pin Current Tab"), TabCommand::Pin, Some(Action::PinTab)).separated()
        });
    }
    items.push(if info.private {
        item(Icon::TabGroup, tr("Move Current to Normal"), TabCommand::MoveToNormal, None).separated()
    } else {
        item(Icon::Hand, tr("Move Current to Private"), TabCommand::MoveToPrivate, None)
    });
    items
}

/// The rows of a tab group header's menu ("N Tabs" or "Private"); `info` describes the group's
/// active tab, which the per-tab rows (pin, move) act on.
pub fn group_items(info: TabMenuInfo, keymap: &Keymap) -> Vec<MenuItem> {
    let item = |icon: Icon, label: &str, command: TabCommand, action: Option<Action>| {
        command_row(keymap, icon, label, command, action)
    };
    let mut items = vec![item(Icon::Plus, tr("New Tab"), TabCommand::NewTabToTheRight, Some(Action::NewTab))];
    if info.can_reopen {
        items.push(item(
            Icon::History,
            tr("Reopen Closed Tab"),
            TabCommand::ReopenClosed,
            Some(Action::ReopenClosedTab),
        ));
    }
    items.extend(pin_and_private_rows(info, keymap));
    if info.can_bookmark {
        items.push(item(Icon::Bookmark, tr("Bookmark All Tabs"), TabCommand::BookmarkAll, None));
    }
    if info.others {
        items.push(close_others_row(keymap, true));
    }
    items
}

/// The rows of a tab group header's menu.
pub fn tab_group_items(group: &crate::tabs::TabGroup) -> Vec<MenuItem> {
    let item = |icon: Icon, label: &str, command: GroupCommand| {
        MenuItem::new(icon, label, MenuAction::Group(command))
    };
    let colors = GroupColor::ALL
        .iter()
        .map(|&c| {
            MenuItem::new(group.icon.icon(), tr(c.label()), MenuAction::Group(GroupCommand::SetColor(c)))
                .checked(c == group.color)
        })
        .collect();
    vec![
        item(Icon::Plus, tr("New Tab in Group"), GroupCommand::NewTab),
        item(Icon::Pencil, tr("Rename Group"), GroupCommand::Rename),
        MenuItem::new(group.icon.icon(), tr("Colour"), MenuAction::Group(GroupCommand::Rename))
            .with_submenu(colors),
        item(group.icon.icon(), tr("Change Icon…"), GroupCommand::ChangeIcon),
        item(Icon::TabGroup, tr("Ungroup Tabs"), GroupCommand::Ungroup).separated(),
        item(Icon::Close, tr("Close Group"), GroupCommand::Close).destructive(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(info: TabMenuInfo) -> Vec<String> {
        tab_items(info, &[], &Keymap::default()).into_iter().map(|i| i.label).collect()
    }

    #[test]
    fn tab_menu_is_short() {
        let all = TabMenuInfo { can_bookmark: true, can_reopen: true, others: true, ..Default::default() };
        assert_eq!(
            labels(all),
            ["Reload", "Duplicate", "Open Tab in New Window", "Mute Tab", "Bookmark", "Close Tab"]
        );
        let muted = TabMenuInfo { muted: true, ..all };
        assert!(labels(muted).contains(&"Unmute Tab".to_owned()));
        // No database: nothing to bookmark into.
        assert_eq!(
            labels(TabMenuInfo::default()),
            ["Reload", "Duplicate", "Open Tab in New Window", "Mute Tab", "Close Tab"]
        );
    }

    #[test]
    fn web_pages_can_go_on_the_reading_list() {
        let web = TabMenuInfo { can_bookmark: true, has_site: true, ..Default::default() };
        let rows = labels(web);
        let at = rows.iter().position(|l| l == "Bookmark").expect("Bookmark");
        assert_eq!(rows[at + 1], "Add to Reading List");
        // No site (the start page) or no database: nothing to save.
        assert!(!labels(TabMenuInfo { has_site: false, ..web }).contains(&"Add to Reading List".to_owned()));
        assert!(
            !labels(TabMenuInfo { can_bookmark: false, ..web }).contains(&"Add to Reading List".to_owned())
        );
    }

    fn group_labels(info: TabMenuInfo) -> Vec<String> {
        group_items(info, &Keymap::default()).into_iter().map(|i| i.label).collect()
    }

    #[test]
    fn group_menu_rows() {
        let normal = group_labels(TabMenuInfo::default());
        assert_eq!(normal, ["New Tab", "Pin Current Tab", "Move Current to Private"]);
        let full = group_labels(TabMenuInfo {
            pinned: true,
            can_reopen: true,
            can_bookmark: true,
            others: true,
            ..Default::default()
        });
        for label in ["Reopen Closed Tab", "Unpin Current Tab", "Bookmark All Tabs", "Close Other Tabs"] {
            assert!(full.iter().any(|l| l == label), "{label} missing in {full:?}");
        }
        let private = group_labels(TabMenuInfo { private: true, ..Default::default() });
        assert_eq!(private, ["New Tab", "Move Current to Normal"]);
    }

    #[test]
    fn closing_rows_are_destructive_and_nothing_else_is() {
        let info = TabMenuInfo { others: true, can_bookmark: true, can_group: true, ..Default::default() };
        let keymap = Keymap::default();
        for (menu, items) in [
            ("tab", tab_items(info, &[], &keymap)),
            ("group", group_items(info, &keymap)),
            ("address", address_items(info, &[], &keymap)),
        ] {
            for item in &items {
                assert_eq!(item.destructive, item.label.starts_with("Close "), "{menu}: {}", item.label);
            }
            assert!(items.iter().any(|i| i.destructive), "{menu} has a closing row");
        }
    }

    #[test]
    fn the_address_menu_has_the_tab_menus_rows() {
        let info = TabMenuInfo { others: true, can_bookmark: true, can_group: true, ..Default::default() };
        let keymap = Keymap::default();
        let tab = labels(info);
        let address: Vec<String> = address_items(info, &[], &keymap).into_iter().map(|i| i.label).collect();
        // Everything of the tab's menu but its closing row comes first, in the same order.
        let own = &tab[..tab.len() - 1];
        assert_eq!(&address[..own.len()], own);
        for label in ["Pin Current Tab", "Move Current to Private", "Close Tab", "Close Other Tabs"] {
            assert!(address.iter().any(|l| l == label), "{label} missing in {address:?}");
        }
        let close =
            |items: Vec<MenuItem>| items.into_iter().find(|i| i.label == "Close Tab").map(|i| i.shortcut);
        assert_eq!(close(address_items(info, &[], &keymap)), close(tab_items(info, &[], &keymap)));
        // Alone, there is nothing to close besides the tab itself.
        let alone: Vec<String> =
            address_items(TabMenuInfo::default(), &[], &keymap).into_iter().map(|i| i.label).collect();
        assert!(!alone.iter().any(|l| l == "Close Other Tabs"));
    }

    #[test]
    fn shortcuts_come_from_the_keymap() {
        let items = tab_items(TabMenuInfo::default(), &[], &Keymap::default());
        let close = items
            .iter()
            .find(|i| i.label == "Close Tab")
            .and_then(|i| i.shortcut.as_ref().map(ToString::to_string));
        assert_eq!(close.as_deref(), Some("Ctrl+W"));
        assert!(items.iter().find(|i| i.label == "Duplicate").is_some_and(|i| i.shortcut.is_none()));
    }
}
