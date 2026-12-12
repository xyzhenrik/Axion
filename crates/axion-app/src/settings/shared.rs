//! Pieces of the old (`axion-ui`) Settings sheet that other screens still use: the avatar, the
//! segmented control, and the names and groups of the keyboard shortcuts (Settings › Keyboard,
//! the command palette and the shortcuts page list them).

use axion_config::{Action as KeyAction, Color};
use axion_i18n::{tr, tr_mark};
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Background, CAPSULE, Paint, TextStyle, Ui, Widget};

use crate::home::Image;

fn row(gap: f32) -> Style {
    Style {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        gap: Size { width: length(gap), height: length(0.0) },
        ..Default::default()
    }
}

fn padding(h: f32, v: f32) -> Rect<LengthPercentage> {
    Rect { left: length(h), right: length(h), top: length(v), bottom: length(v) }
}

/// A round avatar: the account's picture (clipped to a circle) or, without one, its initials
/// on its colour.
pub fn avatar(
    ui: &mut Ui,
    parent: NodeId,
    initials: &str,
    color: Color,
    side: f32,
    picture: Option<&Image>,
) -> NodeId {
    let circle = ui.add(
        parent,
        Widget::container().with_background(Background::Fill(Paint::Fixed(color), 1.0)).with_radius(CAPSULE),
        Style {
            size: Size { width: length(side), height: length(side) },
            flex_shrink: 0.0,
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            ..Default::default()
        },
    );
    if let Some(picture) = picture {
        picture_fill(ui, circle, picture, side);
        return circle;
    }
    let style = if side >= 40.0 { TextStyle::Title2 } else { TextStyle::Callout };
    let label = ui.add_label(circle, initials, style, Style::default());
    if let Some(w) = ui.widget_mut(label) {
        w.set_paint(Paint::Fixed(Color::rgb(0xFFFFFF)));
    }
    circle
}

/// A round picture covering `circle` (an avatar of `side` px).
fn picture_fill(ui: &mut Ui, circle: NodeId, picture: &Image, side: f32) -> NodeId {
    let node = ui.add(
        circle,
        Widget::image().with_radius(side / 2.0),
        Style {
            position: Position::Absolute,
            inset: Rect { left: length(0.0), right: auto(), top: length(0.0), bottom: auto() },
            size: Size { width: length(side), height: length(side) },
            ..Default::default()
        },
    );
    ui.set_image(node, Some(picture.clone()));
    node
}

/// A segmented control: options as capsules, the current one filled.
pub fn segmented(ui: &mut Ui, parent: NodeId, options: &[(&str, ActionId)], current: Option<usize>) {
    let style = Style {
        size: Size { width: auto(), height: length(SEGMENTED_HEIGHT) },
        // Squeezed, the segments' labels end in an ellipsis instead of running out of the pill.
        min_size: Size { width: length(0.0), height: auto() },
        // Gives way after the row's label, which wraps instead.
        flex_shrink: 0.25,
        padding: padding(SEGMENTED_INSET, SEGMENTED_INSET),
        ..row(2.0)
    };
    let background = Background::Fill(Paint::Label, 0.07);
    // With a selection, the segmented control of the tab overview carries the pill (a tap
    // reports the segment's action); without one the segments are plain.
    let widget = match current {
        Some(i) => Widget::segmented(i),
        None => Widget::container(),
    };
    let group = ui.add(parent, widget.with_background(background).with_radius(CAPSULE), style);
    for (i, (label, action)) in options.iter().enumerate() {
        let segment = ui.add(
            group,
            Widget::container().with_action(*action).with_radius(CAPSULE),
            Style {
                size: Size { width: auto(), height: length(SEGMENTED_HEIGHT - 2.0 * SEGMENTED_INSET) },
                min_size: Size { width: length(0.0), height: auto() },
                padding: padding(14.0, 0.0),
                ..row(0.0)
            },
        );
        let style = if Some(i) == current { TextStyle::BodyEmphasis } else { TextStyle::Body };
        ui.add_label(
            segment,
            label,
            style,
            Style { min_size: Size { width: length(0.0), height: auto() }, ..Default::default() },
        );
    }
}

/// Height of a settings segmented control and the gap between its edge and the pill.
const SEGMENTED_HEIGHT: f32 = 36.0;
const SEGMENTED_INSET: f32 = 3.0;

/// Every action in the order Settings › Keyboard and the shortcuts page list them; consecutive
/// actions with the same [`shortcut_group`] share one section.
pub(crate) fn shortcut_actions() -> Vec<KeyAction> {
    use KeyAction::*;
    let mut actions = vec![NewTab, CloseTab, ReopenClosedTab, NextTab, PreviousTab];
    actions.extend((1..=8).map(SelectTab));
    actions.extend([
        SelectLastTab,
        TabOverview,
        SearchTabs,
        PinTab,
        FocusAddressBar,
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
        NewTab | CloseTab | ReopenClosedTab | SearchTabs | NextTab | PreviousTab | PinTab | TabOverview
        | SelectTab(_) | SelectLastTab => tr_mark("Tabs"),
        FocusAddressBar | Back | Forward | Reload | HardReload | Stop | GoHome => tr_mark("Navigation"),
        Find | FindNext | FindPrevious | ZoomIn | ZoomOut | ZoomReset | ToggleReader | TranslatePage | Paste
        | PastePlainText | Print | Screenshot | MediaMenu => tr_mark("Page"),
        BookmarkPage | ShowBookmarks | ShowHistory | ShowDownloads | OpenPlaylist | PlaylistAdd => {
            tr_mark("Bookmarks & History")
        }
        NewWindow | NewPrivateWindow | CloseWindow | MinimizeWindow | ToggleMaximize | ToggleFullscreen
        | ToggleSidebar | OpenSettings | CommandPalette | ContextMenu | Quit => tr_mark("Windows"),
        OpenPasswords | Lock | ToggleNetwork => tr_mark("Privacy"),
        DevTools | DevToolsConsole | ViewSource | TaskManager => tr_mark("Developer"),
        MediaPlayPause | MediaSeekBack | MediaSeekForward | MediaVolumeUp | MediaVolumeDown | MediaMute
        | MediaFullscreen | MediaExitFullscreen | MediaCaptions | MediaSlower | MediaFaster => {
            tr_mark("Media (fullscreen video)")
        }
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
        MediaSlower => tr_mark("Media slower"),
        MediaFaster => tr_mark("Media faster"),
    }
}
