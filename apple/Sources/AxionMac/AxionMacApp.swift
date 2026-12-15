import AppKit
import AxionKit
import AxionUI
import SwiftUI

/// Axion for macOS: SwiftUI over the Rust core. One browser window for now (several windows
/// per process follow the desktop's multi-window plan), and the standard macOS Settings window
/// rendered from the core's schema and saved to the account's `config.toml` (whether Settings
/// should rather be a panel inside the browser window, as the macOS design decisions have it for
/// the desktop, is for the user to confirm; see apple/README.md).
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
        let settingsModel = SettingsModel(configDirectory: options.configDirectory)
        if let pane = options.settingsPane { settingsModel.selectedSectionID = pane }
        settingsModel.showAllKeys = options.showAllKeys
        let template = settingsModel.value("general.search_url")?.stringValue
        let model = BrowserModel(profile: profile, searchTemplate: template ?? AddressInput.defaultSearchTemplate)
        model.errorMessage = openError
        // Session restore, before the window shows: the saved tabs (`tabs.restore_session` and
        // the desktop's startup plan) replace the start page. The Mac app has one browser
        // window, so every saved window's tabs come back in it.
        let logsSession = options.captureDirectory != nil
        let keeper = SessionKeeper.standard(profile: profile) { message in
            if logsSession { captureLog(message) }
        }
        keeper.load(restore: (profile?.restoresSessionAtLaunch ?? false) && !options.freshSession)
        keeper.restore(into: model, mergingRest: true)
        keeper.register(model)
        AppContext.session = keeper
        // `home.fetch_missing_site_icons`: may icons of sites not visited yet be fetched.
        FaviconStore.shared.fetchesUnvisitedSites =
            settingsModel.value("home.fetch_missing_site_icons")?.boolValue ?? true
        // `tabs.show_audio_indicator`: the speaker on tabs that play audio or are muted.
        model.showsAudioIndicator = settingsModel.value("tabs.show_audio_indicator")?.boolValue ?? true
        // `sidebar.reading_list_mark_read_on_open`: opening a Reading List page marks it read.
        model.marksReadingItemsReadOnOpen =
            settingsModel.value("sidebar.reading_list_mark_read_on_open")?.boolValue ?? true
        // A saved change reaches the rest of the app at once.
        settingsModel.onChange = { [weak model, weak settingsModel] in
            guard let model, let settingsModel else { return }
            FaviconStore.shared.fetchesUnvisitedSites =
                settingsModel.value("home.fetch_missing_site_icons")?.boolValue ?? true
            model.showsAudioIndicator = settingsModel.value("tabs.show_audio_indicator")?.boolValue ?? true
            model.marksReadingItemsReadOnOpen =
                settingsModel.value("sidebar.reading_list_mark_read_on_open")?.boolValue ?? true
            if let template = settingsModel.value("general.search_url")?.stringValue, !template.isEmpty {
                model.searchTemplate = template
            }
            do {
                try model.profile?.reloadConfig()
            } catch {
                model.errorMessage = error.localizedDescription
            }
        }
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
            BrowserWindow(
                model: browser, openSettingsAtLaunch: options.openSettings, showsSidebar: !options.hideSidebar
            )
            .environment(\.localizer, localizer)
        }
        .defaultSize(width: 1280, height: 820)
        // Safari's window: one unified toolbar row, no title text (the Smart Search field
        // takes its place).
        .windowToolbarStyle(.unified(showsTitle: false))
        .commands {
            AxionCommands(browser: browser, settings: settings, t: localizer)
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
        if let browser = AppContext.browser {
            // The first address goes into the tab the window opened with, the rest into new tabs
            // (after a restored session, every address gets a new tab).
            for (index, url) in options.launchURLs.enumerated() {
                if index == 0 && !browser.restoredSession { browser.open(url) } else { browser.newTab(url: url) }
            }
            if let number = options.selectTab { browser.selectTab(number: number) }
            if options.demoAudio { browser.applyDemoAudio() }
            browser.requestedPanel = options.quickAccess
        }
        CaptureRunner.start(options)
    }

    /// Back from another app (the desktop browser or an editor may have changed `config.toml`).
    func applicationDidBecomeActive(_ notification: Notification) {
        AppContext.settings?.reloadFromDisk()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    /// Quitting (`NSApplication.willTerminateNotification`): the tabs as they are now are saved,
    /// without waiting for the delayed save.
    func applicationWillTerminate(_ notification: Notification) {
        AppContext.session?.saveNow()
    }

    /// Another app comes to the front: save now, so a crash or a forced quit loses nothing.
    func applicationDidResignActive(_ notification: Notification) {
        AppContext.session?.saveNow()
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
