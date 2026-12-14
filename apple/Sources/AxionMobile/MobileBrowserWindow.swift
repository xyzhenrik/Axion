#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// One browser window (scene) of the iOS/iPadOS app. A regular width (iPad, also in a wide
    /// Split View) gets the Mac-like layout with sidebar and tab bar; a compact width (iPhone,
    /// narrow iPad multitasking) gets Safari's iPhone layout with the address bar at the bottom.
    public struct MobileBrowserWindow: View {
        let session: MobileSession
        /// Made on first appearance, not in `init`: SwiftUI may build this view more than once,
        /// and every extra `BrowserModel` would open a tab of its own.
        @State private var browser: BrowserModel?
        @State private var sheet: MobileSheet?
        @Environment(\.horizontalSizeClass) private var sizeClass

        public init(session: MobileSession) {
            self.session = session
        }

        public var body: some View {
            Group {
                if let browser {
                    content(browser)
                } else {
                    Color.clear
                        .onAppear {
                            if browser == nil { browser = session.makeBrowser() }
                        }
                }
            }
            .environment(\.localizer, session.localizer)
            .preferredColorScheme(session.colorScheme)
        }

        @ViewBuilder
        private func content(_ browser: BrowserModel) -> some View {
            Group {
                if sizeClass == .regular {
                    PadBrowserView(browser: browser, sheet: $sheet)
                } else {
                    PhoneBrowserView(browser: browser, sheet: $sheet)
                }
            }
            .sheet(item: $sheet) { which in
                sheetContent(which, browser: browser)
                    .environment(\.localizer, session.localizer)
                    .preferredColorScheme(session.colorScheme)
            }
            .task {
                guard let launch = session.takeLaunchSheet() else { return }
                try? await Task.sleep(nanoseconds: UInt64(max(0, session.options.sheetAfter) * 1_000_000_000))
                sheet = launch
                mobileLog("launch sheet: \(launch.rawValue)")
            }
        }

        @ViewBuilder
        private func sheetContent(_ which: MobileSheet, browser: BrowserModel) -> some View {
            switch which {
            case .tabs:
                TabSwitcher(browser: browser) { sheet = nil }
            case .library:
                LibrarySheet(
                    browser: browser, initialSection: session.launchLibraryShowsHistory ? .history : .bookmarks
                ) { sheet = nil }
            case .settings:
                MobileSettingsView(model: session.settings, initialPane: session.options.settingsPane) {
                    sheet = nil
                }
            }
        }
    }
#endif
