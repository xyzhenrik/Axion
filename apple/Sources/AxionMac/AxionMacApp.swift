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
        CaptureRunner.prepare(options)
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
        if options.captureDirectory != nil {
            let state = profile == nil ? "failed: " + (openError ?? "unknown error") : "open"
            captureLog("app init: profile " + state)
        }
        let template = (try? SettingsSchema.load())?.entry("general.search_url")?.defaultValue.stringValue
        let model = BrowserModel(profile: profile, searchTemplate: template ?? AddressInput.defaultSearchTemplate)
        model.errorMessage = openError
        let settingsModel = SettingsModel()
        _browser = State(initialValue: model)
        _settings = State(initialValue: settingsModel)
        AppContext.browser = model
        AppContext.settings = settingsModel
        AppContext.localizer = localizer
        if options.captureDirectory != nil {
            captureLog("app init done: \(model.bookmarks.count) bookmarks, \(model.history.count) history entries")
        }
    }

    var body: some Scene {
        Window("Axion", id: "browser") {
            BrowserWindow(model: browser, openSettingsAtLaunch: options.openSettings)
                .environment(\.localizer, localizer)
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
        let options = LaunchOptions.current
        // Launched as a bare executable (CI, `swift run`), the process is not a regular app yet.
        NSApp.setActivationPolicy(.regular)
        NSApp.activate()
        AppearanceOverride.apply(options.appearance)
        if let url = options.url { AppContext.browser?.open(url) }
        CaptureRunner.start(options)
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
