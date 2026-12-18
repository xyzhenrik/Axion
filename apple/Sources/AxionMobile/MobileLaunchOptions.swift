#if os(iOS)
    import AxionUI
    import Foundation

    /// Launch arguments and environment of the iOS/iPadOS app, mostly for CI screenshots
    /// (`xcrun simctl launch DEVICE org.axionbrowser.Axion --lang de ...`; environment variables
    /// reach the app as `SIMCTL_CHILD_NAME=value` in the environment of `simctl launch`).
    ///
    ///   --lang CODE            interface language (default: the system's preferred language)
    ///   --appearance light|dark
    ///   --seed-demo            add demo bookmarks and history to an empty profile
    ///   --fresh-session        do not restore the last session's tabs (the first save replaces
    ///                          it; ios-capture.sh passes it except for its restore test)
    ///   --url URL              open URL; repeat it for more tabs (the last one is selected)
    ///   --demo-tabs            open four demo sites as tabs (after any --url)
    ///   --select-tab N         select the n-th tab after launch (1-based)
    ///   --demo-audio           mark tab 2 as playing audio (its speaker shows, nothing plays) and
    ///                          pin tab 3, after --select-tab; logs `capture-ready: demo-audio`
    ///                          --sheet-after SEC after the window appeared (unless another
    ///                          launch state is asked for)
    ///   --show-tabs            open the tab overview (iPhone) after launch
    ///   --load-all-tabs        before the overview opens, draw every tab's page in the background
    ///                          and picture it (waits at most --load-all-tabs-timeout SEC, default 12)
    ///   --quick-access NAME    open a Quick Access sheet: bookmarks, reading-list, history,
    ///                          playlist, downloads, passwords
    ///   --open-settings        open Axion's own Settings screen after launch
    ///   --settings-pane ID     with --open-settings: push that pane (general, search, ...)
    ///   --scroll-demo          scroll the shown page down after launch (the iPhone's bar minimizes)
    ///   --open-second-window   open a second window after launch (iPad; logs the scene count)
    ///   --hide-sidebar         start without the sidebar (iPad)
    ///   --sheet-after SEC      when the launch sheet, overview or scroll happens (default 0.8)
    ///   --vault-test-mode      debug builds only: the Passwords vault lives in memory with an
    ///                          in-memory secret (no Keychain, no Face ID: the simulator in CI has
    ///                          no passcode) and four demo logins
    ///   --vault-unlocked       with --vault-test-mode: the vault starts unlocked
    ///   AXION_PROFILE_DIR, AXION_CONFIG_DIR   profile and settings directories
    struct MobileLaunchOptions: Sendable {
        var language: String?
        var appearance: String?
        var seedDemo = false
        var freshSession = false
        var urls: [URL] = []
        var demoTabs = false
        var selectTab: Int?
        var demoAudio = false
        var showTabs = false
        var loadAllTabs = false
        var loadAllTabsTimeout: Double = 12
        var quickAccess: QuickAccessPanel?
        var openSettings = false
        var settingsPane: String?
        var scrollDemo = false
        var hideSidebar = false
        var openSecondWindow = false
        var sheetAfter: Double = 0.8
        /// `--vault-test-mode` (debug builds only; a release build never reads the flag).
        var vaultTestMode = false
        var vaultUnlocked = false
        var profileDirectory: URL
        var configDirectory: URL

        init(arguments: [String], environment: [String: String]) {
            let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)
                .first ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Application Support")
            let base = support.appendingPathComponent("Axion", isDirectory: true)
            configDirectory = environment["AXION_CONFIG_DIR"].map { URL(fileURLWithPath: $0, isDirectory: true) }
                ?? base
            profileDirectory = environment["AXION_PROFILE_DIR"].map { URL(fileURLWithPath: $0, isDirectory: true) }
                ?? base.appendingPathComponent("Profile", isDirectory: true)

            var index = 1
            func next() -> String? {
                index += 1
                return index < arguments.count ? arguments[index] : nil
            }
            while index < arguments.count {
                switch arguments[index] {
                case "--lang": language = next()
                case "--appearance": appearance = next()
                case "--seed-demo": seedDemo = true
                case "--fresh-session": freshSession = true
                case "--url":
                    if let url = next().flatMap(URL.init(string:)) { urls.append(url) }
                case "--demo-tabs": demoTabs = true
                case "--select-tab": selectTab = next().flatMap { Int($0) }
                case "--demo-audio": demoAudio = true
                case "--show-tabs": showTabs = true
                case "--load-all-tabs": loadAllTabs = true
                case "--load-all-tabs-timeout":
                    loadAllTabsTimeout = next().flatMap(Double.init) ?? loadAllTabsTimeout
                case "--quick-access": quickAccess = next().flatMap(Self.panel)
                case "--open-settings": openSettings = true
                case "--settings-pane": settingsPane = next()
                case "--scroll-demo": scrollDemo = true
                case "--open-second-window": openSecondWindow = true
                case "--hide-sidebar": hideSidebar = true
                case "--sheet-after": sheetAfter = next().flatMap(Double.init) ?? sheetAfter
                #if DEBUG
                    case "--vault-test-mode": vaultTestMode = true
                    case "--vault-unlocked": vaultUnlocked = true
                #endif
                default: break  // UIKit's and the system's own arguments
                }
                index += 1
            }
            if demoTabs {
                urls += DemoData.tabs.compactMap(URL.init(string:))
            }
        }

        /// `reading-list` and `readingList` both name the Reading List.
        static func panel(_ name: String) -> QuickAccessPanel? {
            let key = name.replacingOccurrences(of: "-", with: "").lowercased()
            return QuickAccessPanel.allCases.first { $0.rawValue.lowercased() == key }
        }

        /// The sheet the first window opens after launch.
        var launchSheet: MobileSheet? {
            if openSettings { return .settings }
            if let quickAccess { return .quickAccess(quickAccess) }
            return nil
        }
    }

    /// One line on stderr (`simctl launch --stderr=FILE` collects it in CI).
    func mobileLog(_ message: String) {
        FileHandle.standardError.write(Data("[axion-ios] \(message)\n".utf8))
    }
#endif
