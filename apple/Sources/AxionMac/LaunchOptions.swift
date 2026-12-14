import Foundation

/// Command-line and environment options, mostly for CI screenshots.
///
///   --lang CODE            interface language (default: the system's preferred language)
///   --appearance light|dark
///   --open-settings        open the Settings window after launch
///   --seed-demo            add demo bookmarks and history to an empty profile
///   --url URL              open URL in the first tab
///   --capture-dir DIR      write window snapshots and `windows.txt` into DIR
///   --capture-after SEC    when to capture (default 5)
///   --capture-prefix NAME  file name prefix of the snapshots (default "shot")
///   --quit-after-capture
///   AXION_PROFILE_DIR, AXION_CONFIG_DIR   profile and settings directories (as on Linux)
struct LaunchOptions: Sendable {
    var language: String?
    var appearance: String?
    var openSettings = false
    var seedDemo = false
    var url: URL?
    var captureDirectory: URL?
    var captureAfter: Double = 5
    var capturePrefix = "shot"
    var quitAfterCapture = false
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
            case "--seed-demo": seedDemo = true
            case "--url": url = next().flatMap(URL.init(string:))
            case "--capture-dir": captureDirectory = next().map { URL(fileURLWithPath: $0, isDirectory: true) }
            case "--capture-after": captureAfter = next().flatMap(Double.init) ?? captureAfter
            case "--capture-prefix": capturePrefix = next() ?? capturePrefix
            case "--quit-after-capture": quitAfterCapture = true
            default: break  // AppKit's own arguments (-NSDocumentRevisionsDebugMode ...)
            }
            index += 1
        }
    }
}
