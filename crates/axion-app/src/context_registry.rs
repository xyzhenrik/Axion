//! The one registry of context menus for the chrome.
//!
//! A right click (or the Menu key, Shift+F10) is turned into a [`Target`] by the browser
//! (`browser/registry.rs`: what is under the pointer); [`items`] is the item provider for each
//! kind of target and returns the menu's rows; a chosen row arrives as a [`Verb`] that the
//! browser runs on the target it remembered. So a new place for a menu is a new `Target`, a
//! provider arm and a verb arm here and there, never ad-hoc menu code in a widget.
//!
//! Tabs, tab groups, bookmarks of the bar, the address field's tab menu and the page's own menu
//! predate this and keep `context_menu.rs` / `page_menu.rs` (the overview's cards reuse the tab
//! menu's rows). Rows that don't apply are left out or dimmed; shortcuts come from the keymap;
//! destructive rows are red (`MenuItem::destructive`).

use axion_compositor::Icon;
use axion_config::{Action, Keymap};
use axion_i18n::{tr, tr_fmt};

use crate::menu::{MenuAction, MenuItem};
use crate::player::Control;

/// The lists whose rows have a menu (in the sidebar or in a sheet).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bookmarks,
    History,
    ReadingList,
}

/// The sidebar's entries of the "Saved" section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarEntry {
    Bookmarks,
    ReadingList,
    History,
    Playlist,
    Downloads,
    Passwords,
}

/// A toolbar item (`[toolbar]`): every one has a menu ("Hide Button", "Customize Toolbar…",
/// "Settings…"), some with rows of their own first.
pub use axion_config::ToolbarItem as ToolbarButton;

/// What a context menu is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Sidebar(SidebarEntry),
    /// A row of a list: in the sidebar panel, or in its sheet.
    Row {
        list: ListKind,
        index: usize,
        url: String,
    },
    Toolbar(ToolbarButton),
    /// The bare toolbar.
    ToolbarBar,
    /// The free space of the tab bar.
    TabBar,
    /// The sidebar's Private row.
    PrivateSet,
    /// A setting's row in Settings.
    Setting(crate::settings::SettingRef),
    /// Row `i` of the extensions list.
    Extension(usize),
    /// The network chip of the address field.
    Network,
    /// A tile of the start page.
    Tile {
        url: String,
        pinned: bool,
    },
    /// A bookmark tile of the start page.
    BookmarkTile {
        url: String,
    },
    /// The fullscreen (or inline) media player's controls.
    Player,
    /// A text field of the chrome (address bar, find bar, settings, …): its edit menu.
    Field(axion_ui::taffy::NodeId),
}

/// What a chosen row does. The target it acts on is the one the menu was opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    /// Open the row's address / the entry's panel.
    Open,
    OpenInNewTab,
    OpenInPrivateTab,
    NewTab,
    /// New Private Tab (`Action::NewPrivateTab`).
    NewPrivateTab,
    CopyLink,
    /// Deletes a history entry, removes a bookmark or a reading list page.
    Delete,
    /// Marks a reading list page read, or unread again.
    ToggleRead,
    /// Saves the shown page to the Reading List.
    AddToReadingList,
    /// Selects (or unselects) the row in its sheet.
    Select,
    /// Deletes the rows selected in the sheet.
    DeleteSelected,
    /// Clears the list of the target (History: asks first in its sheet; Downloads: the finished;
    /// Reading List: the pages already read).
    ClearList,
    OpenDownloadsFolder,
    AddToPlaylist,
    LockPasswords,
    HideButton,
    /// The toolbar back to its default (`[toolbar]`).
    ResetToolbar,
    CustomiseToolbar,
    /// Opens Settings.
    OpenSettings,
    ResetSetting,
    ExtensionDetails,
    ExtensionToggle,
    ExtensionRemove,
    NetworkSettings,
    NetworkToggle,
    HideNetworkChip,
    PinTile,
    UnpinTile,
    RemoveTile,
    EditBookmarkTile,
    RemoveBookmarkTile,
    Player(Control),
    CopyPlayerAddress,
    /// A text field's edit menu.
    FieldCut,
    FieldCopy,
    FieldPaste,
    /// Address bar: replaces its text with the clipboard and goes there.
    FieldPasteAndGo,
    FieldSelectAll,
    /// Address bar: the current page's address.
    FieldCopyPageUrl,
}

fn row(icon: Icon, label: &str, verb: Verb) -> MenuItem {
    MenuItem::new(icon, label, MenuAction::Context(verb))
}

fn keyed(keymap: &Keymap, icon: Icon, label: &str, verb: Verb, action: Action) -> MenuItem {
    row(icon, label, verb).with_shortcut(keymap.chords_for(action).first().cloned())
}

/// What the providers need to know beyond the target.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// Private tabs may be opened (the account is not locked).
    pub private_ok: bool,
    /// The bookmarks and history database is open.
    pub has_store: bool,
    /// The row is in a sheet (the sheets select rows; the sidebar lists do not).
    pub in_sheet: bool,
    /// The row is selected, and how many rows are selected in its sheet.
    pub row_selected: bool,
    pub selected_count: usize,
    /// The Downloads list has finished entries.
    pub downloads_finished: bool,
    /// The account has a password (so there is something to lock).
    pub has_password: bool,
    /// The page can be added to the Playlist.
    pub playlist_ok: bool,
    /// The shown page can be saved to the Reading List.
    pub reading_list_ok: bool,
    /// The Reading List has pages that were read.
    pub reading_has_read: bool,
    /// The row's reading list page is read.
    pub row_read: bool,
    /// The toolbar differs from the default (`[toolbar]`).
    pub toolbar_customised: bool,
    /// The setting under the pointer already has its default value.
    pub setting_is_default: bool,
    /// The extension of a row is switched on, and has options.
    pub extension_enabled: bool,
    /// The player's state, while one is the target.
    pub player: Option<PlayerFacts>,
    /// The text field's state, while one is the target.
    pub field: Option<FieldFacts>,
    /// The fullscreen player (else an inline one).
    pub playback_speeds: Vec<f32>,
}

/// A text field, for its edit menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldFacts {
    pub has_selection: bool,
    pub empty: bool,
    /// A password field: Cut and Copy are off.
    pub secure: bool,
    /// The clipboard holds text.
    pub clipboard_text: bool,
    /// The address field (adds Paste and Go).
    pub address: bool,
    /// The address field shows a page whose address can be copied.
    pub page_url: bool,
}

/// The playing video, for the player's menu.
#[derive(Clone, Debug, Default)]
pub struct PlayerFacts {
    pub paused: bool,
    pub muted: bool,
    pub fullscreen: bool,
    pub rate: f64,
    pub has_captions: bool,
}

/// The rows of the menu of `target`.
pub fn items(target: &Target, facts: &Facts, keymap: &Keymap) -> Vec<MenuItem> {
    match target {
        Target::Sidebar(entry) => sidebar_items(*entry, facts, keymap),
        Target::Row { list, .. } => {
            let mut items = row_items(*list, facts);
            items.extend(selection_items(*list, facts));
            items
        }
        Target::Toolbar(button) => toolbar_items(*button, facts, keymap),
        Target::ToolbarBar => toolbar_bar_items(facts),
        Target::TabBar => vec![
            keyed(keymap, Icon::Plus, tr("New Tab"), Verb::NewTab, Action::NewTab),
            keyed(keymap, Icon::Hand, tr("New Private Tab"), Verb::NewPrivateTab, Action::NewPrivateTab)
                .enabled(facts.private_ok),
        ],
        Target::PrivateSet => vec![
            keyed(keymap, Icon::Hand, tr("New Private Tab"), Verb::NewPrivateTab, Action::NewPrivateTab)
                .enabled(facts.private_ok),
        ],
        Target::Setting(_) => vec![
            row(Icon::Reload, tr("Reset to Default"), Verb::ResetSetting).enabled(!facts.setting_is_default),
        ],
        Target::Extension(_) => extension_items(facts),
        Target::Network => vec![
            keyed(
                keymap,
                Icon::Globe,
                tr("Turn On or Off for This Site"),
                Verb::NetworkToggle,
                Action::ToggleNetwork,
            ),
            row(Icon::Settings, tr("Network Settings…"), Verb::NetworkSettings).separated(),
            row(Icon::Close, tr("Hide Network Chip"), Verb::HideNetworkChip),
        ],
        Target::Tile { pinned, .. } => tile_items(*pinned, facts),
        Target::BookmarkTile { .. } => bookmark_tile_items(facts),
        Target::Player => player_items(facts, keymap),
        Target::Field(_) => field_items(facts.field.unwrap_or_default(), keymap),
    }
}

/// Cut, Copy, Paste (and Paste and Go in the address bar), Select All. What does not apply is
/// dimmed.
fn field_items(field: FieldFacts, keymap: &Keymap) -> Vec<MenuItem> {
    let can_copy = field.has_selection && !field.secure;
    let paste =
        keyed(keymap, Icon::Note, tr("Paste"), Verb::FieldPaste, Action::Paste).enabled(field.clipboard_text);
    let mut items = vec![
        row(Icon::Close, tr("Cut"), Verb::FieldCut).enabled(can_copy),
        row(Icon::Copy, tr("Copy"), Verb::FieldCopy).enabled(can_copy),
        paste,
    ];
    if field.address {
        items.push(
            row(Icon::Forward, tr("Paste and Go"), Verb::FieldPasteAndGo).enabled(field.clipboard_text),
        );
    }
    items.push(row(Icon::Overview, tr("Select All"), Verb::FieldSelectAll).enabled(!field.empty).separated());
    if field.address && field.page_url {
        items.push(row(Icon::Globe, tr("Copy URL"), Verb::FieldCopyPageUrl));
    }
    items
}

fn sidebar_items(entry: SidebarEntry, facts: &Facts, keymap: &Keymap) -> Vec<MenuItem> {
    match entry {
        SidebarEntry::Bookmarks => {
            vec![keyed(keymap, Icon::Book, tr("Open Bookmarks"), Verb::Open, Action::ShowBookmarks)]
        }
        SidebarEntry::ReadingList => {
            let mut items = vec![row(Icon::Glasses, tr("Open Reading List"), Verb::Open)];
            if facts.reading_list_ok {
                items.push(keyed(
                    keymap,
                    Icon::Plus,
                    tr("Add to Reading List"),
                    Verb::AddToReadingList,
                    Action::AddToReadingList,
                ));
            }
            if facts.reading_has_read {
                items.push(
                    row(Icon::Trash, tr("Clear Read Items"), Verb::ClearList).separated().destructive(),
                );
            }
            items
        }
        SidebarEntry::History => {
            let mut items =
                vec![keyed(keymap, Icon::History, tr("Open History"), Verb::Open, Action::ShowHistory)];
            if facts.has_store {
                items.push(row(Icon::Trash, tr("Clear History…"), Verb::ClearList).separated().destructive());
            }
            items
        }
        SidebarEntry::Playlist => {
            let mut items =
                vec![keyed(keymap, Icon::Playlist, tr("Open Playlist"), Verb::Open, Action::OpenPlaylist)];
            if facts.playlist_ok {
                items.push(keyed(
                    keymap,
                    Icon::PlaylistAdd,
                    tr("Add Page to Playlist"),
                    Verb::AddToPlaylist,
                    Action::PlaylistAdd,
                ));
            }
            items
        }
        SidebarEntry::Downloads => {
            let mut items = vec![
                row(Icon::Download, tr("Open Downloads"), Verb::Open),
                row(Icon::Folder, tr("Open Downloads Folder"), Verb::OpenDownloadsFolder),
            ];
            if facts.downloads_finished {
                items.push(row(Icon::Trash, tr("Clear List"), Verb::ClearList).separated().destructive());
            }
            items
        }
        SidebarEntry::Passwords => {
            let mut items =
                vec![keyed(keymap, Icon::Key, tr("Open Passwords"), Verb::Open, Action::OpenPasswords)];
            if facts.has_password {
                items.push(keyed(
                    keymap,
                    Icon::Lock,
                    tr("Lock Passwords"),
                    Verb::LockPasswords,
                    Action::Lock,
                ));
            }
            items
        }
    }
}

fn row_items(list: ListKind, facts: &Facts) -> Vec<MenuItem> {
    match list {
        ListKind::ReadingList => {
            let mut items = vec![
                row(Icon::Globe, tr("Open"), Verb::Open),
                row(Icon::Plus, tr("Open in New Tab"), Verb::OpenInNewTab),
            ];
            if facts.private_ok {
                items.push(row(Icon::Hand, tr("Open in Private Tab"), Verb::OpenInPrivateTab));
            }
            items.push(if facts.row_read {
                row(Icon::EyeOff, tr("Mark as Unread"), Verb::ToggleRead).separated()
            } else {
                row(Icon::Eye, tr("Mark as Read"), Verb::ToggleRead).separated()
            });
            items.push(row(Icon::Copy, tr("Copy Link"), Verb::CopyLink));
            items.push(
                row(Icon::Trash, tr("Remove from Reading List"), Verb::Delete).separated().destructive(),
            );
            items
        }
        ListKind::Bookmarks | ListKind::History => {
            let mut items = vec![
                row(Icon::Globe, tr("Open"), Verb::Open),
                row(Icon::Plus, tr("Open in New Tab"), Verb::OpenInNewTab),
            ];
            if facts.private_ok {
                items.push(row(Icon::Hand, tr("Open in Private Tab"), Verb::OpenInPrivateTab));
            }
            items.push(row(Icon::Copy, tr("Copy Link"), Verb::CopyLink).separated());
            items.push(
                if list == ListKind::History {
                    row(Icon::Trash, tr("Delete from History"), Verb::Delete)
                } else {
                    row(Icon::Trash, tr("Remove Bookmark"), Verb::Delete)
                }
                .separated()
                .destructive(),
            );
            items
        }
    }
}

/// "Select" and "Delete N Selected" of a row in a sheet.
fn selection_items(list: ListKind, facts: &Facts) -> Vec<MenuItem> {
    if !facts.in_sheet || list != ListKind::History {
        return Vec::new();
    }
    let select = if facts.row_selected { tr("Deselect") } else { tr("Select") };
    let mut items = vec![row(Icon::Check, select, Verb::Select).separated()];
    if facts.selected_count > 0 {
        let n = facts.selected_count;
        let label = if n == 1 {
            tr("Delete 1 Selected").to_owned()
        } else {
            tr_fmt!("Delete {count} Selected", count = n)
        };
        items.push(row(Icon::Trash, &label, Verb::DeleteSelected).destructive());
    }
    items
}

fn toolbar_items(button: ToolbarButton, facts: &Facts, keymap: &Keymap) -> Vec<MenuItem> {
    let mut items = Vec::new();
    match button {
        ToolbarButton::NewTab => items.push(
            keyed(keymap, Icon::Hand, tr("New Private Tab"), Verb::NewPrivateTab, Action::NewPrivateTab)
                .enabled(facts.private_ok),
        ),
        ToolbarButton::Downloads => {
            items.push(row(Icon::Download, tr("Show All Downloads"), Verb::Open));
            items.push(row(Icon::Folder, tr("Open Downloads Folder"), Verb::OpenDownloadsFolder));
        }
        ToolbarButton::Extensions => items.push(row(Icon::Settings, tr("Manage Extensions…"), Verb::Open)),
        ToolbarButton::Share => {
            items.push(row(Icon::Copy, tr("Copy Link"), Verb::CopyLink));
            if facts.reading_list_ok {
                items.push(row(Icon::Glasses, tr("Add to Reading List"), Verb::AddToReadingList));
            }
        }
        _ => {}
    }
    let separated = !items.is_empty();
    let hide = row(Icon::Close, tr("Hide Button"), Verb::HideButton);
    items.push(if separated { hide.separated() } else { hide });
    items.extend(toolbar_bar_items(facts));
    items
}

/// The bare toolbar's menu (also the end of every item's): Customize Toolbar…, Settings…,
/// and Reset Toolbar while it differs from the default.
fn toolbar_bar_items(facts: &Facts) -> Vec<MenuItem> {
    let mut items = vec![
        row(Icon::Toolbar, tr("Customize Toolbar…"), Verb::CustomiseToolbar),
        row(Icon::Settings, tr("Settings…"), Verb::OpenSettings),
    ];
    if facts.toolbar_customised {
        items.push(row(Icon::Reload, tr("Reset Toolbar"), Verb::ResetToolbar));
    }
    items
}

fn extension_items(facts: &Facts) -> Vec<MenuItem> {
    vec![
        row(Icon::Settings, tr("Details…"), Verb::ExtensionDetails),
        if facts.extension_enabled {
            row(Icon::Close, tr("Turn Off"), Verb::ExtensionToggle)
        } else {
            row(Icon::Check, tr("Turn On"), Verb::ExtensionToggle)
        },
        row(Icon::Trash, tr("Remove Extension…"), Verb::ExtensionRemove).separated().destructive(),
    ]
}

fn bookmark_tile_items(facts: &Facts) -> Vec<MenuItem> {
    let mut items = vec![
        row(Icon::Globe, tr("Open"), Verb::Open),
        row(Icon::Plus, tr("Open in New Tab"), Verb::OpenInNewTab),
    ];
    if facts.private_ok {
        items.push(row(Icon::Hand, tr("Open in Private Tab"), Verb::OpenInPrivateTab));
    }
    items.push(row(Icon::Copy, tr("Copy Link"), Verb::CopyLink).separated());
    items.push(row(Icon::Pencil, tr("Edit…"), Verb::EditBookmarkTile).separated());
    items.push(row(Icon::Trash, tr("Remove Bookmark"), Verb::RemoveBookmarkTile).destructive());
    items
}

fn tile_items(pinned: bool, facts: &Facts) -> Vec<MenuItem> {
    let mut items = vec![
        row(Icon::Globe, tr("Open"), Verb::Open),
        row(Icon::Plus, tr("Open in New Tab"), Verb::OpenInNewTab),
    ];
    if facts.private_ok {
        items.push(row(Icon::Hand, tr("Open in Private Tab"), Verb::OpenInPrivateTab));
    }
    items.push(row(Icon::Copy, tr("Copy Link"), Verb::CopyLink).separated());
    items.push(if pinned {
        row(Icon::Pin, tr("Unpin"), Verb::UnpinTile).separated()
    } else {
        row(Icon::Pin, tr("Pin"), Verb::PinTile).separated()
    });
    items.push(row(Icon::Close, tr("Remove from Start Page"), Verb::RemoveTile).destructive());
    items
}

fn player_items(facts: &Facts, keymap: &Keymap) -> Vec<MenuItem> {
    let Some(player) = &facts.player else { return Vec::new() };
    let mut items = vec![
        keyed(
            keymap,
            if player.paused { Icon::Play } else { Icon::Pause },
            if player.paused { tr("Play") } else { tr("Pause") },
            Verb::Player(Control::PlayPause),
            Action::MediaPlayPause,
        ),
        keyed(
            keymap,
            if player.muted { Icon::Volume } else { Icon::Muted },
            if player.muted { tr("Unmute") } else { tr("Mute") },
            Verb::Player(Control::Mute),
            Action::MediaMute,
        ),
    ];
    if !facts.playback_speeds.is_empty() {
        let rows = facts
            .playback_speeds
            .iter()
            .enumerate()
            .map(|(i, speed)| {
                let mut item = row(
                    Icon::Gauge,
                    &crate::player::format_rate(f64::from(*speed)),
                    Verb::Player(Control::SpeedChoice(i)),
                );
                item.icon = None;
                item.checked = (f64::from(*speed) - player.rate).abs() < 0.01;
                item
            })
            .collect();
        items.push(row(Icon::Gauge, tr("Playback Speed"), Verb::Player(Control::Speed)).with_submenu(rows));
    }
    if player.has_captions {
        items.push(keyed(
            keymap,
            Icon::Captions,
            tr("Captions"),
            Verb::Player(Control::Captions),
            Action::MediaCaptions,
        ));
    }
    items.push(
        keyed(
            keymap,
            Icon::PictureInPicture,
            tr("Picture in Picture"),
            Verb::Player(Control::PictureInPicture),
            Action::MediaPictureInPicture,
        )
        .separated(),
    );
    if facts.playlist_ok {
        items.push(row(Icon::PlaylistAdd, tr("Add to Playlist"), Verb::Player(Control::Playlist)));
    }
    items.push(row(Icon::Copy, tr("Copy Video Address"), Verb::CopyPlayerAddress));
    if player.fullscreen {
        items.push(
            keyed(
                keymap,
                Icon::Close,
                tr("Exit Fullscreen"),
                Verb::Player(Control::Fullscreen),
                Action::MediaExitFullscreen,
            )
            .separated(),
        );
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(target: &Target, facts: &Facts) -> Vec<String> {
        items(target, facts, &Keymap::default()).into_iter().map(|i| i.label).collect()
    }

    fn field(f: FieldFacts) -> Vec<MenuItem> {
        let facts = Facts { field: Some(f), ..Facts::default() };
        let node = axion_ui::taffy::NodeId::new(1);
        items(&Target::Field(node), &facts, &Keymap::default())
    }

    #[test]
    fn field_menu_rows_follow_the_field() {
        let plain = FieldFacts { clipboard_text: true, ..Default::default() };
        let all = field(FieldFacts { has_selection: true, ..plain });
        let names: Vec<_> = all.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(names, ["Cut", "Copy", "Paste", "Select All"]);
        assert!(all.iter().all(|i| !i.disabled || i.label == "Select All"));
        // Nothing selected: no Cut / Copy. Empty clipboard: no Paste.
        let none = field(FieldFacts { empty: false, clipboard_text: false, ..plain });
        let off: Vec<_> = none.iter().filter(|i| i.disabled).map(|i| i.label.as_str()).collect();
        assert_eq!(off, ["Cut", "Copy", "Paste"]);
        // A password field never gives its text away.
        let secure = field(FieldFacts { has_selection: true, secure: true, ..plain });
        assert!(secure[0].disabled && secure[1].disabled);
        // An empty field has nothing to select.
        assert!(field(FieldFacts { empty: true, ..plain }).last().unwrap().disabled);
    }

    #[test]
    fn address_field_menu_adds_paste_and_go_and_copy_url() {
        let facts = FieldFacts { address: true, page_url: true, clipboard_text: true, ..Default::default() };
        let rows = field(facts);
        let names: Vec<_> = rows.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(names, ["Cut", "Copy", "Paste", "Paste and Go", "Select All", "Copy URL"]);
        let go = &rows[3];
        assert!(!go.disabled);
        assert!(field(FieldFacts { clipboard_text: false, ..facts })[3].disabled);
        let no_page = field(FieldFacts { page_url: false, ..facts });
        assert!(no_page.iter().all(|i| i.label != "Copy URL"));
    }

    /// Rows of a sheet offer to select them; the delete entry names the count and is red.
    #[test]
    fn sheet_rows_offer_selection() {
        let target = Target::Row { list: ListKind::History, index: 3, url: "https://a/".into() };
        let sidebar = Facts::default();
        assert!(
            !labels(&target, &sidebar).contains(&"Select".to_owned()),
            "the sidebar list has no selection"
        );
        let mut facts = Facts { in_sheet: true, ..Facts::default() };
        let all = labels(&target, &facts);
        assert_eq!(all.last().map(String::as_str), Some("Select"));
        facts.selected_count = 3;
        facts.row_selected = true;
        let menu = items(&target, &facts, &Keymap::default());
        let labels: Vec<&str> = menu.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(&labels[labels.len() - 2..], ["Deselect", "Delete 3 Selected"]);
        assert!(menu.last().is_some_and(|i| i.destructive));
        // A bookmark never.
        assert!(selection_items(ListKind::Bookmarks, &facts).is_empty());
    }

    #[test]
    fn history_and_bookmark_rows() {
        let history = Target::Row { list: ListKind::History, index: 0, url: "https://a/".into() };
        let facts = Facts { private_ok: true, ..Facts::default() };
        assert_eq!(
            labels(&history, &facts),
            ["Open", "Open in New Tab", "Open in Private Tab", "Copy Link", "Delete from History"]
        );
        let bookmark = Target::Row { list: ListKind::Bookmarks, index: 0, url: "https://a/".into() };
        assert_eq!(labels(&bookmark, &Facts::default()).last().map(String::as_str), Some("Remove Bookmark"));
    }

    #[test]
    fn reading_list_rows_and_entry() {
        let page = Target::Row { list: ListKind::ReadingList, index: 0, url: "https://a/".into() };
        let facts = Facts { private_ok: true, ..Facts::default() };
        assert_eq!(
            labels(&page, &facts),
            [
                "Open",
                "Open in New Tab",
                "Open in Private Tab",
                "Mark as Read",
                "Copy Link",
                "Remove from Reading List"
            ]
        );
        let read = Facts { row_read: true, in_sheet: true, selected_count: 2, ..Facts::default() };
        let rows = labels(&page, &read);
        assert!(rows.contains(&"Mark as Unread".to_owned()));
        assert!(!rows.contains(&"Select".to_owned()), "the reading list selects no rows");

        let entry = Target::Sidebar(SidebarEntry::ReadingList);
        assert_eq!(labels(&entry, &Facts::default()), ["Open Reading List"]);
        let full = Facts { reading_list_ok: true, reading_has_read: true, ..Facts::default() };
        assert_eq!(labels(&entry, &full), ["Open Reading List", "Add to Reading List", "Clear Read Items"]);
        let share = labels(&Target::Toolbar(ToolbarButton::Share), &full);
        assert_eq!(&share[..2], ["Copy Link", "Add to Reading List"]);
    }

    /// Every destructive verb is red and nothing else is: deleting, removing, cancelling, clearing.
    #[test]
    fn destructive_rows_are_red_and_only_they() {
        let targets = [
            Target::Sidebar(SidebarEntry::History),
            Target::Sidebar(SidebarEntry::Downloads),
            Target::Row { list: ListKind::History, index: 0, url: String::new() },
            Target::Row { list: ListKind::Bookmarks, index: 0, url: String::new() },
            Target::Row { list: ListKind::ReadingList, index: 0, url: String::new() },
            Target::Sidebar(SidebarEntry::ReadingList),
            Target::Extension(0),
            Target::Tile { url: String::new(), pinned: false },
            Target::BookmarkTile { url: String::new() },
        ];
        let destructive = [
            Verb::Delete,
            Verb::ClearList,
            Verb::ExtensionRemove,
            Verb::RemoveTile,
            Verb::RemoveBookmarkTile,
        ];
        let facts = Facts {
            has_store: true,
            downloads_finished: true,
            private_ok: true,
            reading_list_ok: true,
            reading_has_read: true,
            ..Facts::default()
        };
        for target in &targets {
            for item in items(target, &facts, &Keymap::default()) {
                let MenuAction::Context(verb) = item.action else { panic!("{target:?}: not a context row") };
                assert_eq!(item.destructive, destructive.contains(&verb), "{target:?}: {}", item.label);
            }
        }
    }

    #[test]
    fn menus_offer_new_private_tab() {
        let ok = Facts { private_ok: true, ..Facts::default() };
        for target in [Target::Toolbar(ToolbarButton::NewTab), Target::TabBar, Target::PrivateSet] {
            let all = items(&target, &ok, &Keymap::default());
            let row =
                all.iter().find(|i| i.label == "New Private Tab").unwrap_or_else(|| panic!("{target:?}"));
            assert_eq!(row.action, MenuAction::Context(Verb::NewPrivateTab));
            assert!(!row.disabled, "{target:?}");
            let locked = items(&target, &Facts::default(), &Keymap::default());
            assert!(!locked.iter().any(|i| i.label == "New Private Tab" && !i.disabled), "{target:?}");
        }
        assert!(labels(&Target::TabBar, &ok).contains(&"New Tab".into()));
    }

    #[test]
    fn toolbar_menus_offer_settings_and_reset_only_when_customised() {
        let none = Facts::default();
        assert_eq!(labels(&Target::ToolbarBar, &none), ["Customize Toolbar…", "Settings…"]);
        assert_eq!(
            labels(&Target::Toolbar(ToolbarButton::Home), &none),
            ["Hide Button", "Customize Toolbar…", "Settings…"]
        );
        let custom = Facts { toolbar_customised: true, ..Facts::default() };
        assert_eq!(
            labels(&Target::ToolbarBar, &custom),
            ["Customize Toolbar…", "Settings…", "Reset Toolbar"]
        );
        assert!(labels(&Target::Toolbar(ToolbarButton::Share), &custom).contains(&"Copy Link".into()));
    }

    #[test]
    fn shortcuts_come_from_the_keymap() {
        let items = items(&Target::Sidebar(SidebarEntry::History), &Facts::default(), &Keymap::default());
        let keys = |i: &MenuItem| i.shortcut.as_ref().map(ToString::to_string);
        assert_eq!(keys(&items[0]).as_deref(), Some("Ctrl+Y"));
        let facts = Facts {
            player: Some(PlayerFacts { fullscreen: true, ..PlayerFacts::default() }),
            playback_speeds: vec![1.0, 2.0],
            playlist_ok: true,
            ..Facts::default()
        };
        let player = super::items(&Target::Player, &facts, &Keymap::default());
        assert_eq!(player.first().and_then(keys).as_deref(), Some("Space"));
        assert_eq!(player.last().map(|i| i.label.as_str()), Some("Exit Fullscreen"));
        // The speeds are a submenu with the current one checked.
        let speeds = &player.iter().find(|i| i.label == "Playback Speed").map(|i| i.submenu.len());
        assert_eq!(*speeds, Some(2));
    }

    #[test]
    fn a_setting_at_its_default_cannot_be_reset() {
        let at_default = Facts { setting_is_default: true, ..Facts::default() };
        let items =
            items(&Target::Setting(crate::settings::SettingRef::for_test()), &at_default, &Keymap::default());
        assert!(items[0].disabled);
        let changed = super::items(
            &Target::Setting(crate::settings::SettingRef::for_test()),
            &Facts::default(),
            &Keymap::default(),
        );
        assert!(!changed[0].disabled);
    }
}
