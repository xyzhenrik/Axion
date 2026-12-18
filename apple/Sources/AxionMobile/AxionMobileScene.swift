#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// The iOS/iPadOS app's scene: browser windows (iPad: as many as the user opens, each with
    /// its own tabs over the shared profile and settings; resizable in iPadOS windowing) and the
    /// menu bar's commands (iPad with a keyboard or a pointer).
    public struct AxionMobileScene: Scene {
        let session: MobileSession

        public init(session: MobileSession) {
            self.session = session
        }

        public var body: some Scene {
            WindowGroup(id: MobileCommands.windowID) {
                MobileBrowserWindow(session: session)
            }
            .commands {
                MobileCommands(settings: session.settings, t: session.localizer)
            }
        }
    }

    /// The iPadOS menu bar's commands, for the focused window. Every shortcut comes from the
    /// core's keymap (`axion-config`, with the user's `[keymap]`), as on the Mac. The app menu's
    /// Settings item is the system's (it opens Axion's page in the Settings app, as the HIG asks).
    @MainActor
    struct MobileCommands: Commands {
        static let windowID = "browser"

        let settings: SettingsModel
        let t: Localizer
        @FocusedValue(\.browserModel) private var browser
        @Environment(\.openWindow) private var openWindow

        init(settings: SettingsModel, t: Localizer) {
            self.settings = settings
            self.t = t
        }

        var body: some Commands {
            CommandGroup(replacing: .newItem) {
                item(t("New Tab"), "new_tab") { $0.newTab() }
                item(t("New Private Tab"), "new_private_tab") { $0.newPrivateTab() }
                Button(t("New Window")) { openWindow(id: Self.windowID) }
                    .keyboardShortcut(settings.keyboardShortcut("new_window"))
                Divider()
                item(t("Close Tab"), "close_tab") { $0.closeSelectedTab() }
                item(t("Reopen Closed Tab"), "reopen_closed_tab", enabled: browser?.closedTabs.isEmpty == false) {
                    $0.reopenClosedTab()
                }
            }
            CommandMenu(t("History")) {
                item(t("Back"), "back", enabled: browser?.canGoBack == true) { $0.goBack() }
                item(t("Forward"), "forward", enabled: browser?.canGoForward == true) { $0.goForward() }
                item(t("Reload Page"), "reload", enabled: browser?.canReload == true) { $0.reload() }
                item(t("Stop Loading"), "stop", enabled: browser?.isLoading == true) { $0.stopLoading() }
                item(t("Start Page"), "go_home") { $0.showStartPage() }
                Divider()
                item(t("Open Location"), "focus_address_bar") { $0.focusAddressField() }
            }
            CommandMenu(t("Bookmarks")) {
                item(t("Add Bookmark"), "bookmark_page", enabled: browser?.canAddBookmark == true) {
                    $0.beginAddBookmark()
                }
                item(
                    t("Add to Reading List"), "add_to_reading_list",
                    enabled: browser?.canAddSelectedToReadingList == true
                ) {
                    $0.addSelectedToReadingList()
                }
            }
            CommandMenu(t("Tabs")) {
                let count = browser?.visibleTabs.count ?? 0
                item(t("Show Next Tab"), "next_tab", enabled: count > 1) { $0.selectNextTab() }
                item(t("Show Previous Tab"), "previous_tab", enabled: count > 1) { $0.selectPreviousTab() }
                Divider()
                ForEach(1...8, id: \.self) { number in
                    item(
                        t("Select tab {n}").replacingOccurrences(of: "{n}", with: String(number)),
                        "select_tab_\(number)", enabled: count >= number
                    ) {
                        $0.selectTab(number: number)
                    }
                }
                item(t("Select last tab"), "select_last_tab") { $0.selectLastTab() }
            }
        }

        /// A menu item (`title` translated) whose shortcut is the keymap's chord of `action`; it
        /// acts on the focused window's browser and is off without one.
        private func item(
            _ title: String, _ action: String, enabled: Bool = true,
            perform: @escaping (BrowserModel) -> Void
        ) -> some View {
            let target = browser
            return Button(title) {
                if let target { perform(target) }
            }
            .keyboardShortcut(settings.keyboardShortcut(action))
            .disabled(!enabled || target == nil)
        }
    }
#endif
