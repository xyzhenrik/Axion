#if os(iOS)
    import Foundation

    /// Launch arguments and environment of the iOS/iPadOS app, mostly for CI screenshots
    /// (`xcrun simctl launch DEVICE org.axionbrowser.ios --lang de ...`; environment variables
    /// reach the app as `SIMCTL_CHILD_NAME=value` in the environment of `simctl launch`).
    ///
    ///   --lang CODE            interface language (default: the system's preferred language)
    ///   --appearance light|dark
    ///   --seed-demo            add demo bookmarks and history to an empty profile
    ///   --url URL              open URL; repeat it for more tabs (the last one is selected)
    ///   --show-tabs            open the tab switcher (iPhone) after launch
    ///   --show-library         open Bookmarks and History after launch
    ///   --show-history         the same, on History
    ///   --open-settings        open Settings after launch
    ///   --settings-pane ID     the pane Settings opens on (`general`, `tabs`, ...)
    ///   --show-all-keys        Advanced also lists the keys without a written label
    ///   --sheet-after SEC      when the launch sheet opens (default 0.8)
    ///   AXION_PROFILE_DIR, AXION_CONFIG_DIR   profile and settings directories
    struct MobileLaunchOptions: Sendable {
        var language: String?
        var appearance: String?
        var seedDemo = false
        var urls: [URL] = []
        var showTabs = false
        var showLibrary = false
        var showHistory = false
        var openSettings = false
        var settingsPane: String?
        var showAllKeys = false
        var sheetAfter: Double = 0.8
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
                case "--url":
                    if let url = next().flatMap(URL.init(string:)) { urls.append(url) }
                case "--show-tabs": showTabs = true
                case "--show-library": showLibrary = true
                case "--show-history":
                    showLibrary = true
                    showHistory = true
                case "--open-settings": openSettings = true
                case "--settings-pane":
                    settingsPane = next()
                    openSettings = true
                case "--show-all-keys": showAllKeys = true
                case "--sheet-after": sheetAfter = next().flatMap(Double.init) ?? sheetAfter
                default: break  // UIKit's and the system's own arguments
                }
                index += 1
            }
        }

        /// The sheet the first window opens after launch.
        var launchSheet: MobileSheet? {
            if openSettings { return .settings }
            if showTabs { return .tabs }
            if showLibrary { return .library }
            return nil
        }
    }

    /// One line on stderr (`simctl launch --stderr=FILE` collects it in CI).
    func mobileLog(_ message: String) {
        FileHandle.standardError.write(Data("[axion-ios] \(message)\n".utf8))
    }
#endif
