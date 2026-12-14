//! The names and groups of the keyboard shortcuts (Settings › Keyboard, the command palette and
//! the shortcuts page list them).

use axion_config::Action as KeyAction;
use axion_i18n::{tr, tr_mark};

/// Every action in the order Settings › Keyboard and the shortcuts page list them; consecutive
/// actions with the same [`shortcut_group`] share one section.
pub(crate) fn shortcut_actions() -> Vec<KeyAction> {
    use KeyAction::*;
    let mut actions = vec![NewTab, NewPrivateTab, CloseTab, ReopenClosedTab, NextTab, PreviousTab];
    actions.extend((1..=8).map(SelectTab));
    actions.extend([
        SelectLastTab,
        TabOverview,
        SearchTabs,
        PinTab,
        FocusAddressBar,
        CycleFocus,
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
        NewWindow,
        NewPrivateWindow,
        CloseWindow,
        MinimizeWindow,
        ToggleMaximize,
        ToggleFullscreen,
        ToggleSidebar,
        OpenSettings,
        CommandPalette,
        SearchEverything,
        ContextMenu,
        Quit,
        OpenPasswords,
        Lock,
        ToggleNetwork,
        DevTools,
        DevToolsConsole,
        ViewSource,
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

/// The heading a shortcut is listed under (translated).
pub(crate) fn shortcut_group(action: KeyAction) -> &'static str {
    tr(shortcut_source_group(action))
}

/// The heading's English text.
pub(crate) fn shortcut_source_group(action: KeyAction) -> &'static str {
    use KeyAction::*;
    match action {
        NewTab | NewPrivateTab | CloseTab | ReopenClosedTab | SearchTabs | NextTab | PreviousTab | PinTab
        | TabOverview | SelectTab(_) | SelectLastTab => tr_mark("Tabs"),
        FocusAddressBar | CycleFocus | Back | Forward | Reload | HardReload | Stop | GoHome => {
            tr_mark("Navigation")
        }
        Find | FindNext | FindPrevious | ZoomIn | ZoomOut | ZoomReset | ToggleReader | TranslatePage
        | Paste | PastePlainText | Print | Screenshot | MediaMenu => tr_mark("Page"),
        BookmarkPage | ShowBookmarks | ShowHistory | ShowDownloads | OpenPlaylist | PlaylistAdd => {
            tr_mark("Bookmarks & History")
        }
        NewWindow | NewPrivateWindow | CloseWindow | MinimizeWindow | ToggleMaximize | ToggleFullscreen
        | ToggleSidebar | OpenSettings | CommandPalette | SearchEverything | ContextMenu | Quit => {
            tr_mark("Windows")
        }
        OpenPasswords | Lock | ToggleNetwork => tr_mark("Privacy"),
        DevTools | DevToolsConsole | ViewSource | TaskManager => tr_mark("Developer"),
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

/// The name a row of Settings › Keyboard shows: [`shortcut_name`], with the tab's number for
/// "Select tab n".
pub(crate) fn shortcut_title(action: KeyAction) -> String {
    match action {
        KeyAction::SelectTab(n) => axion_i18n::format_named(tr("Select tab {n}"), &[("n", &n)]),
        other => shortcut_name(other).to_owned(),
    }
}

/// The name a shortcut is listed under, translated.
pub(crate) fn shortcut_name(action: KeyAction) -> &'static str {
    tr(shortcut_source_name(action))
}

/// The shortcut's English name.
fn shortcut_source_name(action: KeyAction) -> &'static str {
    use KeyAction::*;
    match action {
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
        ToggleReader => tr_mark("Toggle reader view"),
        TranslatePage => tr_mark("Translate page"),
        OpenPasswords => tr_mark("Open passwords"),
        ToggleSidebar => tr_mark("Toggle sidebar"),
        OpenSettings => tr_mark("Open settings"),
        ContextMenu => tr_mark("Context menu"),
        CommandPalette => tr_mark("Command palette"),
        SearchEverything => tr_mark("Search everything"),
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
