import AppKit
import AxionKit
import AxionUI
import SwiftUI

/// The menu bar's commands. Every shortcut comes from the core's keymap (`axion-config`, with
/// the user's `[keymap]` from `config.toml`); only the system's own items (Settings, Hide, Quit,
/// Minimize, Full Screen) keep their macOS defaults.
@MainActor
struct AxionCommands: Commands {
    /// The first window's browser: the commands' target while no window has the focus.
    let fallback: BrowserModel
    let settings: SettingsModel
    let t: Localizer
    @FocusedValue(\.browserModel) private var focused
    @Environment(\.openWindow) private var openWindow

    /// The focused window's browser (the commands act on it).
    private var browser: BrowserModel { focused ?? fallback }

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            item(t("New Tab"), "new_tab") { browser.newTab() }
            item(t("New Private Tab"), "new_private_tab") { browser.newPrivateTab() }
            item(t("New Window"), "new_window") { openWindow(id: MacWindowID.extra, value: UUID()) }
            Divider()
            Button(t("Import from Another Browser…")) { browser.showsImportSheet = true }
                .disabled(browser.importer == nil)
        }
        CommandGroup(replacing: .printItem) {
            item(t("Print…"), "print", enabled: browser.tools.hasPage) { browser.tools.printPage() }
        }
        CommandGroup(after: .textEditing) {
            Divider()
            item(t("Find on Page"), "find", enabled: browser.tools.hasPage) { browser.tools.beginFind() }
            item(t("Find Next"), "find_next", enabled: browser.tools.hasPage) { browser.tools.findNext() }
            item(t("Find Previous"), "find_previous", enabled: browser.tools.hasPage) {
                browser.tools.findNext(backwards: true)
            }
        }
        // Replaces the window's Close (Command-W): as in Safari, Command-W closes the tab.
        CommandGroup(replacing: .saveItem) {
            item(t("Close Tab"), "close_tab") { browser.closeSelectedTab() }
            item(t("Close Window"), "close_window") { NSApp.keyWindow?.performClose(nil) }
            item(t("Reopen Closed Tab"), "reopen_closed_tab", enabled: !browser.closedTabs.isEmpty) {
                browser.reopenClosedTab()
            }
        }
        CommandGroup(after: .toolbar) {
            item(t("Reload Page"), "reload", enabled: browser.canReload) { browser.reload() }
            item(t("Stop Loading"), "stop", enabled: browser.isLoading) { browser.stopLoading() }
            // No shortcut: the keymap has no action for it.
            Button(t("Website Settings")) { browser.showsWebsiteSettings = true }
                .disabled(browser.websiteSettingsSite == nil)
            // The desktop's "Customize Toolbar…" (it has no keymap action there either).
            Button(t("Customize Toolbar…")) { browser.toolbar.beginEditing() }
                .disabled(browser.toolbar.isEditing)
            Button(t("Customize Sidebar…")) { browser.sidebar.beginEditing() }
                .disabled(browser.sidebar.isEditing)
            Divider()
            item(t("Zoom In"), "zoom_in", enabled: browser.tools.canZoomIn) { browser.tools.zoomIn() }
            item(t("Zoom Out"), "zoom_out", enabled: browser.tools.canZoomOut) { browser.tools.zoomOut() }
            item(t("Actual Size"), "zoom_reset", enabled: browser.tools.hasPage) { browser.tools.resetZoom() }
            Divider()
            item(
                browser.tools.readerState.active ? t("Hide Reader") : t("Show Reader"), "toggle_reader",
                enabled: browser.tools.canToggleReader
            ) { browser.tools.toggleReader() }
            item(
                browser.translation.isTranslated ? t("Show Original") : t("Translate Page"), "translate_page",
                enabled: browser.translation.canToggle
            ) { browser.translation.toggle() }
            item(t("Screenshot"), "screenshot", enabled: browser.tools.hasPage) { browser.tools.screenshot() }
            item(t("Toggle Web Inspector"), "devtools") { browser.tools.toggleInspector() }
            Divider()
        }
        CommandMenu(t("History")) {
            item(t("Back"), "back", enabled: browser.canGoBack) { browser.goBack() }
            item(t("Forward"), "forward", enabled: browser.canGoForward) { browser.goForward() }
            item(t("Start Page"), "go_home") { browser.showStartPage() }
            Divider()
            item(t("Open Location"), "focus_address_bar") { browser.focusAddressField() }
            Divider()
            item(t("Show All History"), "show_history") { browser.requestedPanel = .history }
        }
        CommandMenu(t("Bookmarks")) {
            item(t("Add Bookmark"), "bookmark_page", enabled: browser.canAddBookmark) { browser.beginAddBookmark() }
            item(t("Show All Bookmarks"), "show_bookmarks") { browser.requestedPanel = .bookmarks }
            item(t("Add to Reading List"), "add_to_reading_list", enabled: browser.canAddSelectedToReadingList) {
                browser.addSelectedToReadingList()
            }
            Button(t("Add to Playlist")) { browser.addSelectedToPlaylist() }
                .disabled(!browser.canAddSelectedToPlaylist)
        }
        CommandMenu(t("Tabs")) {
            item(t("Show Next Tab"), "next_tab", enabled: browser.visibleTabs.count > 1) { browser.selectNextTab() }
            item(t("Show Previous Tab"), "previous_tab", enabled: browser.visibleTabs.count > 1) {
                browser.selectPreviousTab()
            }
            Divider()
            ForEach(1...8, id: \.self) { number in
                item(
                    t("Select tab {n}").replacingOccurrences(of: "{n}", with: String(number)),
                    "select_tab_\(number)", enabled: browser.visibleTabs.count >= number
                ) {
                    browser.selectTab(number: number)
                }
            }
            item(t("Select last tab"), "select_last_tab") { browser.selectLastTab() }
            Divider()
            item(browser.showsTabOverview ? t("Hide Tab Overview") : t("Show Tab Overview"), "tab_overview") {
                browser.toggleTabOverview()
            }
        }
    }

    /// A menu item (`title` translated) whose shortcut is the keymap's chord of `action`.
    private func item(
        _ title: String, _ action: String, enabled: Bool = true, perform: @escaping () -> Void
    ) -> some View {
        Button(title, action: perform)
            .keyboardShortcut(settings.keyboardShortcut(action))
            .disabled(!enabled)
    }
}
