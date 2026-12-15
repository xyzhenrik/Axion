import AxionUI
import Foundation

/// Command-line and environment options, mostly for CI screenshots.
///
///   --lang CODE            interface language (default: the system's preferred language)
///   --appearance light|dark
///   --open-settings        open the Settings window after launch
///   --settings-pane ID     the pane Settings opens on (`general`, `tabs`, `start-page`, ...)
///   --show-all-keys        Advanced also lists the keys without a written label
///   --seed-demo            add demo bookmarks and history to an empty profile
///   --fresh-session        do not restore the last session's tabs (the first save replaces it)
///   --url URL              open URL in the first tab (repeat for more tabs)
///   --demo-tabs            open DemoData.tabs (four sites) after the --url ones
///   --select-tab N         select the N-th tab (1-based) once the tabs are open
///   --demo-audio           mark tab 2 as playing audio (its speaker shows, nothing plays) and
///                          pin tab 3, after --select-tab
///   --hide-sidebar        start with the sidebar hidden
///   --quick-access NAME    open a Quick Access sheet from the sidebar: bookmarks, reading-list,
///                          history, playlist, downloads or passwords
///   --vault-test-mode      debug builds only: the Passwords vault lives in memory with an
///                          in-memory secret (no Keychain, no Touch ID: CI) and four demo logins
///   --vault-unlocked       with --vault-test-mode: the vault starts unlocked
///   --window-size WxH      capture mode: the browser window's content size in points
///   --capture-dir DIR      capture mode: draw the windows into PNGs in DIR, log every step to
///                          stderr and DIR/PREFIX-capture.log, write PREFIX-windows.txt, quit
///   --capture-after SEC    when to capture (default 5)
///   --capture-prefix NAME  file name prefix of the snapshots (default "shot")
///   --capture-linger SEC   stay open this long after capturing, for `screencapture` (default 0)
///   --capture-timeout SEC  exit with status 3 if the capture has not finished (default 90)
///   --quit-after-capture   accepted for older scripts; the capture mode always quits
///   AXION_PROFILE_DIR, AXION_CONFIG_DIR   profile and settings directories (as on Linux)
struct LaunchOptions: Sendable {
    var language: String?
    var appearance: String?
    var openSettings = false
    var settingsPane: String?
    var showAllKeys = false
    var seedDemo = false
    var freshSession = false
    var urls: [URL] = []
    var demoTabs = false
    var selectTab: Int?
    var demoAudio = false
    var hideSidebar = false
    var quickAccess: QuickAccessPanel?
    /// `--vault-test-mode` (debug builds only; a release build never reads the flag).
    var vaultTestMode = false
    var vaultUnlocked = false
    var windowSize: CGSize?
    var captureDirectory: URL?
    var captureAfter: Double = 5
    var capturePrefix = "shot"
    var captureLinger: Double = 0
    var captureTimeout: Double = 90
    var profileDirectory: URL
    var configDirectory: URL

    static let current = LaunchOptions(
        arguments: CommandLine.arguments, environment: ProcessInfo.processInfo.environment)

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
            case "--open-settings": openSettings = true
            case "--settings-pane": settingsPane = next()
            case "--show-all-keys": showAllKeys = true
            case "--seed-demo": seedDemo = true
            case "--fresh-session": freshSession = true
            case "--url":
                if let url = next().flatMap(URL.init(string:)) { urls.append(url) }
            case "--demo-tabs": demoTabs = true
            case "--select-tab": selectTab = next().flatMap { Int($0) }
            case "--demo-audio": demoAudio = true
            case "--hide-sidebar": hideSidebar = true
            case "--quick-access": quickAccess = next().flatMap(Self.panel)
            case "--window-size": windowSize = next().flatMap(Self.size)
            case "--capture-dir": captureDirectory = next().map { URL(fileURLWithPath: $0, isDirectory: true) }
            case "--capture-after": captureAfter = next().flatMap(Double.init) ?? captureAfter
            case "--capture-prefix": capturePrefix = next() ?? capturePrefix
            case "--capture-linger": captureLinger = next().flatMap(Double.init) ?? captureLinger
            case "--capture-timeout": captureTimeout = next().flatMap(Double.init) ?? captureTimeout
            case "--quit-after-capture": break
            #if DEBUG
                case "--vault-test-mode": vaultTestMode = true
                case "--vault-unlocked": vaultUnlocked = true
            #endif
            default: break  // AppKit's own arguments (-NSDocumentRevisionsDebugMode ...)
            }
            index += 1
        }
    }

    /// `reading-list` (or `readingList`) as a panel; nil for an unknown name.
    static func panel(_ name: String) -> QuickAccessPanel? {
        let key = name.lowercased().replacingOccurrences(of: "-", with: "")
        return QuickAccessPanel.allCases.first { $0.rawValue.lowercased() == key }
    }

    /// `1300x760` as a size; nil when it is not two positive numbers.
    static func size(_ text: String) -> CGSize? {
        let parts = text.lowercased().split(separator: "x").compactMap { Double($0) }
        guard parts.count == 2, parts[0] > 0, parts[1] > 0 else { return nil }
        return CGSize(width: parts[0], height: parts[1])
    }

    /// The addresses to open at launch: `--url`s, then the demo tabs.
    var launchURLs: [URL] {
        urls + (demoTabs ? DemoData.tabs.compactMap { URL(string: $0) } : [])
    }
}
