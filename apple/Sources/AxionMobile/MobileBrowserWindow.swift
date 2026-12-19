#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI
    import UIKit

    /// One browser window (scene) of the iOS/iPadOS app. A regular width (iPad, also a wide
    /// window) gets the Mac layout (sidebar, toolbar, tab bar); a compact width (iPhone, a narrow
    /// iPad window) gets Safari's iPhone layout: the page with a bottom bar, the tab overview and
    /// the sidebar's content in sheets. Both show the same content and the same sheets.
    public struct MobileBrowserWindow: View {
        let session: MobileSession
        /// Made on first appearance, not in `init`: SwiftUI may build this view more than once,
        /// and every extra `BrowserModel` would open a tab of its own.
        @State private var browser: BrowserModel?
        @State private var sheet: MobileSheet?
        @State private var showsOverview = false
        /// True while the tab overview is fully shown (`OverviewPresenter` reports it).
        @State private var overviewOnScreen = false
        /// Where the page is (the page views report it) for the overview's zoom.
        @State private var overviewGeometry = OverviewGeometry()
        @Environment(\.horizontalSizeClass) private var sizeClass
        @Environment(\.scenePhase) private var scenePhase
        @Environment(\.colorScheme) private var colorScheme
        @Environment(\.openWindow) private var openWindow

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
            // The chrome is not coloured by the accent (only toggles, links and selections are).
            .tint(.primary)
            .environment(\.accentTint, session.accentColor ?? Color.accentColor)
        }

        @ViewBuilder
        private func content(_ browser: BrowserModel) -> some View {
            Group {
                if sizeClass == .regular {
                    PadBrowserView(
                        browser: browser, sheet: $sheet, showsOverview: $showsOverview,
                        showsSidebar: !session.options.hideSidebar)
                } else {
                    PhoneBrowserView(browser: browser, sheet: $sheet, showsOverview: $showsOverview)
                }
            }
            .focusedSceneValue(\.browserModel, browser)
            .environment(\.overviewGeometry, overviewGeometry)
            // Add Bookmark / Edit Bookmark (its own presentation, apart from the sheets below).
            .background(Color.clear.addBookmarkSheet(browser))
            // The Playlist's player (the system's) over the window.
            .playlistPlayer(browser)
            .sheet(item: $sheet) { which in
                sheetContent(which, browser: browser)
                    .environment(\.localizer, session.localizer)
                    .preferredColorScheme(session.colorScheme)
                    .tint(sheetTint(which))
                    .environment(\.accentTint, session.accentColor ?? Color.accentColor)
            }
            // The overview zooms out of the page into its card and back (`OverviewPresenter`).
            .overlay {
                OverviewPresenter(
                    browser: browser, isPresented: $showsOverview, geometry: overviewGeometry,
                    accent: session.accentColor ?? .accentColor
                ) { onScreen in
                    overviewOnScreen = onScreen
                    mobileLog(onScreen ? "tab overview on screen" : "tab overview closed")
                }
                .environment(\.localizer, session.localizer)
                .preferredColorScheme(session.colorScheme)
                .tint(session.accentColor)
            }
            // Covers the private tabs (and their overview cards) while locked or in the app switcher.
            .privateTabLock(browser)
            // A tapped download notification asks for the Downloads screen.
            .onChange(of: browser.requestedPanel) {
                if let requested = browser.requestedPanel {
                    browser.requestedPanel = nil
                    sheet = .quickAccess(requested)
                }
            }
            // An in-app Settings link: the Settings sheet opens at its pane (and key).
            .onChange(of: browser.requestedSettings) {
                guard let destination = browser.requestedSettings else { return }
                browser.requestedSettings = nil
                session.settings.open(destination)
                sheet = .settings
            }
            .onChange(of: scenePhase) {
                switch scenePhase {
                case .active:
                    session.vault.lockIfIdle()
                    session.iconSwitcher.update(isDark: colorScheme == .dark)
                    session.iconSwitcher.appBecameActive()
                // Leaving the foreground: the tabs as they are now are saved.
                case .inactive, .background: session.sessionKeeper.saveNow()
                @unknown default: break
                }
            }
            // The icon follows Dark Mode (`appearance.icon_follows_dark_mode`).
            .onChange(of: colorScheme) { session.iconSwitcher.update(isDark: colorScheme == .dark) }
            // Both layouts have a tab overview (the iPad's toolbar button), so both picture their tabs.
            .onAppear {
                browser.capturesThumbnails = true
                session.iconSwitcher.update(isDark: colorScheme == .dark)
            }
            .task {
                guard let launch = session.takeLaunchActions() else { return }
                await openSavedWindows(launch, browser: browser)
                try? await Task.sleep(nanoseconds: UInt64(max(0, launch.delay) * 1_000_000_000))
                if launch.loadAllTabs && sizeClass != .regular {
                    let ready = await browser.waitForThumbnails(timeout: .seconds(launch.loadAllTabsTimeout))
                    mobileLog("launch: \(ready.ready) of \(ready.total) tab pages pictured")
                }
                if launch.showTabs && sizeClass != .regular {
                    browser.prepareOverview()
                    showsOverview = true
                    mobileLog("launch: tab overview")
                    // Wait (at most 5 s) until the cover is really on screen.
                    var waited = 0.0
                    while !overviewOnScreen && waited < 5 {
                        try? await Task.sleep(nanoseconds: 100_000_000)
                        waited += 0.1
                    }
                }
                if let which = launch.sheet {
                    sheet = which
                    mobileLog("launch sheet: \(which.id)")
                }
                if launch.scrollDemo {
                    browser.requestScrollDemo()
                    mobileLog("launch: scrolled the page")
                }
                if launch.openSecondWindow {
                    openWindow(id: MobileCommands.windowID)
                    try? await Task.sleep(nanoseconds: 1_500_000_000)
                    mobileLog("launch: opened a second window, \(UIApplication.shared.connectedScenes.count) scenes connected")
                }
                // The requested state is on screen: after a second for the presentation
                // animation, tell ios-capture.sh (it screenshots 2 s later).
                let overview = launch.showTabs && sizeClass != .regular
                let restored = browser.restoredSession
                if overview || launch.sheet != nil || launch.scrollDemo || launch.demoAudio || restored {
                    try? await Task.sleep(nanoseconds: 1_000_000_000)
                    let state: String
                    if overview {
                        state = "tab-overview"
                    } else if let which = launch.sheet {
                        state = which.id
                    } else if launch.scrollDemo {
                        state = "scrolled-page"
                    } else if launch.demoAudio {
                        state = "demo-audio"
                    } else {
                        state = "restored-session"
                        mobileLog("restored session: \(browser.tabs.count) tabs, \(browser.groups.count) groups")
                    }
                    mobileLog("capture-ready: \(state)")
                }
            }
        }

        /// iPad: saved windows the system did not bring back as windows of their own are opened
        /// now (each new window takes the next one); what is left when no window opens comes
        /// back in this window.
        private func openSavedWindows(_ launch: MobileLaunchActions, browser: BrowserModel) async {
            let keeper = session.sessionKeeper
            guard keeper.hasPendingWindows else { return }
            if launch.restoresWindows && MobileSession.hasWindows {
                // The system brings back its own windows first.
                try? await Task.sleep(nanoseconds: 1_500_000_000)
                var attempts = keeper.restoredWindowCount
                while keeper.hasPendingWindows && attempts > 0 {
                    attempts -= 1
                    openWindow(id: MobileCommands.windowID)
                    try? await Task.sleep(nanoseconds: 700_000_000)
                }
                mobileLog("session: \(UIApplication.shared.connectedScenes.count) scenes connected after restoring windows")
            }
            if keeper.hasPendingWindows {
                keeper.restore(into: browser, mergingRest: true, replacing: false)
            }
        }

        /// Settings (toggles, selections, links) carry the accent; the other sheets stay neutral.
        private func sheetTint(_ which: MobileSheet) -> Color {
            switch which {
            case .settings, .websiteSettings: session.accentColor ?? Color.accentColor
            case .quickAccess, .more: Color.primary
            }
        }

        @ViewBuilder
        private func sheetContent(_ which: MobileSheet, browser: BrowserModel) -> some View {
            switch which {
            case .quickAccess(let panel):
                QuickAccessView(kind: panel, model: browser) { sheet = nil }
            case .settings:
                MobileSettingsView(session: session) { sheet = nil }
            case .websiteSettings:
                WebsiteSettingsView(model: browser) { sheet = nil }
            case .more:
                // All entries fit without scrolling: one tall detent.
                MobileMoreSheet(browser: browser, sheet: $sheet)
                    .presentationDetents([.large])
                    .presentationDragIndicator(.visible)
            }
        }
    }

    /// The focused window's browser, for the menu bar's commands (iPad with a keyboard).
    struct BrowserModelFocusKey: FocusedValueKey {
        typealias Value = BrowserModel
    }

    extension FocusedValues {
        var browserModel: BrowserModel? {
            get { self[BrowserModelFocusKey.self] }
            set { self[BrowserModelFocusKey.self] = newValue }
        }
    }
#endif
