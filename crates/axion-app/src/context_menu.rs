//! Context menus: right-clicking a tab (separate tab bar, compact capsule, sidebar row) or a
//! bookmark of the bookmarks bar opens a glass [`Menu`] that flows out of it. Each menu lives
//! in the plane of what was clicked, so its glass merges with the glass there (see
//! [`crate::popover`]); only one is open at a time. Rows that don't apply are left out, and
//! shortcuts are shown from the keymap.

use axion_compositor::{Icon, Rect as Frame};
use axion_config::{Action, Color, Config, Keymap};
use axion_i18n::tr;
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Background, Paint, Ui, Widget};
use glam::Vec2;

use crate::menu::{MAX_ITEMS, Menu, MenuAction, MenuClick, MenuItem, Placement};
use crate::tabs::GroupColor;

/// The context menus' rows (one block of `MAX_ITEMS` per plane).
pub const CONTEXT_MENU_BASE: u32 = 17_000;

/// What a tab's context menu does with its tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabCommand {
    NewTabToTheRight,
    Reload,
    Duplicate,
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
    SetColor(GroupColor),
    Ungroup,
    Close,
}

/// A group the tab menu can move its tab into.
#[derive(Clone, Debug)]
pub struct GroupChoice {
    pub id: u32,
    pub name: String,
    pub color: GroupColor,
    /// The tab is in it already.
    pub current: bool,
}

/// What a bookmark's context menu (or the bookmarks bar's overflow menu) does; indices are
/// into the bookmarks bar's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookmarkCommand {
    Open(usize),
    OpenInNewTab(usize),
    Delete(usize),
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
    let item = MenuItem::new(icon, label, MenuAction::Tab(command));
    match action.and_then(|a| keymap.chords_for(a).first().map(ToString::to_string)) {
        Some(keys) => item.with_detail(keys),
        None => item,
    }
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
    }
    if info.can_group {
        items.push(item(Icon::NewTabGroup, tr("Add to New Group"), TabCommand::NewGroup, None).separated());
        if !groups.is_empty() {
            let rows = groups
                .iter()
                .map(|g| {
                    let name = if g.name.trim().is_empty() { tr("Untitled Group") } else { g.name.as_str() };
                    MenuItem::account(
                        String::new(),
                        g.color.color(),
                        None,
                        name,
                        g.current,
                        MenuAction::Tab(TabCommand::MoveToGroup(g.id)),
                    )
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
            MenuItem::account(
                String::new(),
                c.color(),
                None,
                tr(c.label()),
                c == group.color,
                MenuAction::Group(GroupCommand::SetColor(c)),
            )
        })
        .collect();
    vec![
        item(Icon::Plus, tr("New Tab in Group"), GroupCommand::NewTab),
        item(Icon::Pencil, tr("Rename Group"), GroupCommand::Rename),
        MenuItem::new(Icon::TabGroup, tr("Colour"), MenuAction::Group(GroupCommand::Rename))
            .with_submenu(colors),
        item(Icon::TabGroup, tr("Ungroup Tabs"), GroupCommand::Ungroup).separated(),
        item(Icon::Close, tr("Close Group"), GroupCommand::Close).destructive(),
    ]
}

/// The rows of a bookmark's context menu.
pub fn bookmark_items(index: usize) -> Vec<MenuItem> {
    vec![
        MenuItem::new(
            Icon::Plus,
            tr("Open in New Tab"),
            MenuAction::Bookmark(BookmarkCommand::OpenInNewTab(index)),
        ),
        MenuItem::new(Icon::Trash, tr("Delete"), MenuAction::Bookmark(BookmarkCommand::Delete(index)))
            .separated()
            .destructive(),
    ]
}

/// How far into the tab (or bookmark) it flows out of a context menu's bridge reaches, as a
/// share of its height: tabs are thin and an inactive one has hardly any glass of its own, so
/// a deeper bridge would cut across its label.
const BRIDGE_INTO_JOIN: f32 = 0.3;

/// The dim reaches about 98 % in `dim_ms` (an exponential ease-out: time constant `dim_ms / 4`).
const DIM_SETTLE: f32 = 4.0;

/// One glass menu per plane things can be right-clicked in.
pub struct ContextMenus {
    menus: Vec<(NodeId, Menu)>,
    /// The page's own menu.
    page: usize,
    /// The registry's menu (the last of `menus`): in a plane of its own above everything, so it
    /// opens over sheets and players (see `context_registry`).
    overlay: usize,
    /// The row the open menu flows out of, whose content is faded out (see [`Self::cover_row`]).
    covered: Option<NodeId>,
    /// The black dim behind an open context menu (`glass.popup_dim`, no blur): under every plane,
    /// so the page dims and the chrome (with the element the menu belongs to) stays lifted above it.
    dim: NodeId,
    /// How far the dim has faded in (0-1).
    dim_amount: f32,
}

impl ContextMenus {
    /// A menu in each of `planes` (the toolbar, the tab strip, the sidebar, the bookmarks bar),
    /// and the page's menu in `page_plane` (drawn above the page).
    pub fn build(ui: &mut Ui, planes: &[NodeId], page_plane: NodeId) -> Self {
        let root = ui.root();
        let menus: Vec<_> = planes
            .iter()
            .chain([&page_plane, &root])
            .enumerate()
            .map(|(k, &plane)| {
                let base = CONTEXT_MENU_BASE + (k * MAX_ITEMS) as u32;
                let mut menu = Menu::build(ui, plane, base, Placement::BelowStart);
                menu.set_bridge_into_join(BRIDGE_INTO_JOIN);
                (plane, menu)
            })
            .collect();
        let dim = ui.add(
            root,
            Widget::container()
                .with_background(Background::Fill(Paint::Fixed(Color::rgb(0x000000)), 1.0))
                .without_feedback(),
            Style {
                position: Position::Absolute,
                inset: Rect { left: length(0.0), top: length(0.0), right: length(0.0), bottom: length(0.0) },
                ..Default::default()
            },
        );
        ui.set_passthrough(dim, true);
        ui.set_visible(dim, false);
        // First child of the root: painted over the page, under every plane.
        let mut order = ui.children(root);
        order.retain(|&n| n != dim);
        order.insert(0, dim);
        ui.set_children(root, &order);
        Self { page: menus.len() - 2, overlay: menus.len() - 1, menus, covered: None, dim, dim_amount: 0.0 }
    }

    /// Opens the registry's menu, dripping out of `anchor` (a point or a control, logical px) above
    /// everything else.
    #[allow(clippy::too_many_arguments)]
    pub fn open_overlay(
        &mut self,
        ui: &mut Ui,
        config: &Config,
        anchor: Frame,
        window: Vec2,
        width: f32,
        items: Vec<MenuItem>,
        keeps_focus: bool,
    ) {
        for (k, (_, menu)) in self.menus.iter_mut().enumerate() {
            if k != self.overlay {
                menu.close(ui, config);
            }
        }
        self.covered = None;
        let menu = &mut self.menus[self.overlay].1;
        menu.set_placement(Placement::Over);
        menu.set_min_width(width);
        menu.set_keeps_focus(keeps_focus);
        menu.set_covered_nodes(ui, Vec::new());
        menu.open(ui, config, anchor, window, items);
        // Above the planes made after it (the media player's, the sheets').
        menu.raise(ui);
    }

    /// Opens the page's menu, dripping out of `anchor` (a point in the page).
    pub fn open_page(
        &mut self,
        ui: &mut Ui,
        config: &Config,
        anchor: Frame,
        window: Vec2,
        width: f32,
        items: Vec<MenuItem>,
    ) {
        for (k, (_, menu)) in self.menus.iter_mut().enumerate() {
            if k != self.page {
                menu.close(ui, config);
            }
        }
        self.covered = None;
        let menu = &mut self.menus[self.page].1;
        menu.set_placement(Placement::Over);
        menu.set_min_width(width);
        menu.set_covered_nodes(ui, Vec::new());
        menu.open(ui, config, anchor, window, items);
    }

    /// Whether the page's menu is the one open.
    pub fn page_open(&self) -> bool {
        self.menus[self.page].1.is_open()
    }

    /// Opens the menu of `plane` next to `anchor` (logical px), closing any other.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        ui: &mut Ui,
        config: &Config,
        plane: NodeId,
        anchor: Frame,
        window: Vec2,
        placement: Placement,
        items: Vec<MenuItem>,
        hide: Option<NodeId>,
    ) {
        // The first menu of the plane (the page's menu shares the toolbar's plane).
        let target = self.menus.iter().position(|(p, _)| *p == plane);
        for (k, (_, menu)) in self.menus.iter_mut().enumerate() {
            if Some(k) != target {
                menu.close(ui, config);
            }
        }
        if let Some((_, menu)) = target.and_then(|k| self.menus.get_mut(k)) {
            menu.set_placement(placement);
            // The row it flows out of keeps its glass, but its content gives way to the menu.
            menu.set_covered_nodes(ui, hide.map(|row| ui.children(row)).unwrap_or_default());
            self.covered = hide;
            menu.open(ui, config, anchor, window, items);
        } else {
            tracing::warn!("no context menu for this plane");
        }
    }

    /// Fades out the content of `row`, the row the open menu flows out of. The chrome rebuilds
    /// its tab rows whenever a title or icon changes, so the browser calls this every frame
    /// with the row's current node; it does nothing unless that changed.
    pub fn cover_row(&mut self, ui: &mut Ui, row: Option<NodeId>) {
        if self.covered == row {
            return;
        }
        self.covered = row;
        let nodes = row.map(|row| ui.children(row)).unwrap_or_default();
        if let Some((_, menu)) = self.menus.iter_mut().find(|(_, m)| m.is_open()) {
            menu.set_covered_nodes(ui, nodes);
        }
    }

    pub fn is_open(&self) -> bool {
        self.menus.iter().any(|(_, m)| m.is_open())
    }

    pub fn close(&mut self, ui: &mut Ui, config: &Config) {
        for (_, menu) in &mut self.menus {
            if menu.is_open() {
                menu.close(ui, config);
            }
        }
    }

    pub fn owns(&self, id: ActionId) -> bool {
        self.menus.iter().any(|(_, m)| m.owns(id))
    }

    /// A click on one of the open menu's rows (see [`Menu::click`]).
    pub fn click(&mut self, ui: &mut Ui, config: &Config, id: ActionId) -> Option<MenuClick> {
        let (_, menu) = self.menus.iter_mut().find(|(_, m)| m.owns(id))?;
        menu.click(ui, config, id)
    }

    /// Whether `p` (logical px) is inside an open menu.
    pub fn contains(&self, ui: &Ui, p: Vec2) -> bool {
        self.menus.iter().any(|(_, m)| m.is_open() && m.contains(ui, p))
    }

    /// Advances the drips and submenus; call every frame.
    pub fn animate(&mut self, ui: &mut Ui, config: &Config, dt: f32) {
        for (_, menu) in &mut self.menus {
            menu.track_hover(ui, config);
            menu.animate(ui, dt);
        }
        // The dim eases to full while a menu is open and back out after it (ease-out, `dim_ms`).
        let target = if self.is_open() { 1.0 } else { 0.0 };
        let ms = config.motion.feel.dim_ms;
        let k = if config.glass.reduce_motion || ms <= 0.0 {
            1.0
        } else {
            1.0 - (-dt * 1000.0 * DIM_SETTLE / ms).exp()
        };
        self.dim_amount += (target - self.dim_amount) * k;
        if (target - self.dim_amount).abs() < 0.002 {
            self.dim_amount = target;
        }
        let dim = config.glass.popup_dim.clamp(0.0, 1.0) * self.dim_amount;
        ui.set_opacity(self.dim, dim);
        ui.set_visible(self.dim, dim > 0.001);
    }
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
        assert_eq!(labels(all), ["Reload", "Duplicate", "Mute Tab", "Bookmark", "Close Tab"]);
        let muted = TabMenuInfo { muted: true, ..all };
        assert!(labels(muted).contains(&"Unmute Tab".to_owned()));
        // No database: nothing to bookmark into.
        assert_eq!(labels(TabMenuInfo::default()), ["Reload", "Duplicate", "Mute Tab", "Close Tab"]);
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
        assert!(bookmark_items(0).iter().any(|i| i.destructive && i.label == "Delete"));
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
            |items: Vec<MenuItem>| items.into_iter().find(|i| i.label == "Close Tab").map(|i| i.detail);
        assert_eq!(close(address_items(info, &[], &keymap)), close(tab_items(info, &[], &keymap)));
        // Alone, there is nothing to close besides the tab itself.
        let alone: Vec<String> =
            address_items(TabMenuInfo::default(), &[], &keymap).into_iter().map(|i| i.label).collect();
        assert!(!alone.iter().any(|l| l == "Close Other Tabs"));
    }

    #[test]
    fn shortcuts_come_from_the_keymap() {
        let items = tab_items(TabMenuInfo::default(), &[], &Keymap::default());
        let close = items.iter().find(|i| i.label == "Close Tab").and_then(|i| i.detail.clone());
        assert_eq!(close.as_deref(), Some("Alt+Q"));
        assert!(items.iter().find(|i| i.label == "Duplicate").is_some_and(|i| i.detail.is_none()));
    }
}
