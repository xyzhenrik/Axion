import AppKit
import AxionKit
import AxionUI
import SwiftUI

/// Axion for macOS: SwiftUI over the Rust core. One browser window for now (several windows
/// per process follow the desktop's multi-window plan), and a Settings window from the schema.
@main
@MainActor
struct AxionMacApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @State private var browser: BrowserModel
    @State private var settings: SettingsModel
    private let localizer: Localizer
    private let options = LaunchOptions.current

    init() {
        let options = LaunchOptions.current
        localizer = options.language.map(Localizer.init(language:)) ?? Localizer.preferred()
        var profile: AxionProfile?
        var openError: String?
        do {
            let opened = try AxionProfile(
                profileDirectory: options.profileDirectory, configDirectory: options.configDirectory)
            if options.seedDemo { try DemoData.seed(opened) }
            profile = opened
        } catch {
            openError = error.localizedDescription
        }
        let template = (try? SettingsSchema.load())?.entry("general.search_url")?.defaultValue.stringValue
        let model = BrowserModel(profile: profile, searchTemplate: template ?? AddressInput.defaultSearchTemplate)
        model.errorMessage = openError
        _browser = State(initialValue: model)
        _settings = State(initialValue: SettingsModel())
    }

    var body: some Scene {
        Window("Axion", id: "browser") {
            BrowserWindow(model: browser, openSettingsAtLaunch: options.openSettings)
                .environment(\.localizer, localizer)
                .onAppear {
                    AppearanceOverride.apply(options.appearance)
                    if let url = options.url { browser.open(url) }
                    WindowCapture.schedule(options)
                }
        }
        .defaultSize(width: 1280, height: 820)
        .commands {
            // No shortcuts yet: keybinds come from the core's keymap (axion-config), which is not
            // exported through axion-ffi yet.
            CommandGroup(after: .newItem) {
                Button(localizer("New Tab")) { browser.newTab() }
            }
        }

        Settings {
            SettingsRootView(model: settings)
                .environment(\.localizer, localizer)
        }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        // Launched as a bare executable (CI, `swift run`), the process is not a regular app yet.
        NSApp.setActivationPolicy(.regular)
        NSApp.activate()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

/// `--appearance light|dark` forces the app's appearance (CI shoots both).
@MainActor
enum AppearanceOverride {
    static func apply(_ name: String?) {
        switch name?.lowercased() {
        case "dark": NSApp.appearance = NSAppearance(named: .darkAqua)
        case "light": NSApp.appearance = NSAppearance(named: .aqua)
        default: break
        }
    }
}

/// `--seed-demo`: a few bookmarks and visits so screenshots of an empty profile show content.
enum DemoData {
    static func seed(_ profile: AxionProfile) throws {
        guard try profile.bookmarks().isEmpty else { return }
        let bookmarks = [
            ("https://www.rust-lang.org/", "Rust"),
            ("https://developer.apple.com/documentation/swiftui", "SwiftUI"),
            ("https://github.com/", "GitHub"),
            ("https://en.wikipedia.org/", "Wikipedia"),
            ("https://news.ycombinator.com/", "Hacker News"),
            ("https://www.openstreetmap.org/", "OpenStreetMap"),
        ]
        for (url, title) in bookmarks {
            try profile.addBookmark(url: url, title: title)
        }
        let visits = [
            ("https://docs.rs/", "Docs.rs"),
            ("https://crates.io/", "crates.io: Rust Package Registry"),
            ("https://www.swift.org/", "Swift.org"),
            ("https://duckduckgo.com/", "DuckDuckGo"),
        ]
        for (url, title) in visits {
            try profile.recordVisit(url: url, title: title)
        }
    }
}
