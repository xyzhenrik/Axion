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
    @State private var windows: MacWindows
    /// The interface language: `--lang`, else Settings > Language (read again after a change).
    private var localizer: Localizer {
        Self.resolveLocalizer(options, settings)
    }
    private let options = LaunchOptions.current

    init() {
        let options = LaunchOptions.current
        CaptureRunner.prepare(options)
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
        // Settings › Privacy: Clear Browsing Data and the website data list use the same stores
        // as the pages.
        settingsModel.websiteData = model.websiteData
        settingsModel.browsingData = BrowsingDataCleaner(
            profile: profile, websiteData: model.websiteData
        ) { [weak model] in model?.reloadLibrary() }
        // File > Import from Another Browser and Settings > General share one importer; the
        // library lists reload when it added something.
        if let profile {
            let importer = BrowserImporter(backend: ProfileImportBackend(profile: profile)) { [weak model] in
                model?.reloadLibrary()
            }
            model.importer = importer
            settingsModel.importer = importer
        }
        // Settings > Account > Sync: the folder, the passphrase (memory only) and the rounds.
        if let profile {
            let sync = SyncController(
                backend: ProfileSyncBackend(profile: profile),
                config: SyncConfigAccess(
                    enabled: { [weak settingsModel] in settingsModel?.value("sync.enabled")?.boolValue ?? false },
                    folder: { [weak settingsModel] in settingsModel?.value("sync.folder")?.stringValue ?? "" },
                    intervalSeconds: { [weak settingsModel] in
                        settingsModel?.value("sync.interval_seconds")?.doubleValue ?? 30
                    },
                    setFolder: { [weak settingsModel] in settingsModel?.set("sync.folder", .string($0)) },
                    setEnabled: { [weak settingsModel] in settingsModel?.set("sync.enabled", .bool($0)) }),
                now: { Date() },
                onStored: { [weak model] in model?.reloadLibrary() },
                onSettingsChanged: { [weak settingsModel] in settingsModel?.reloadFromDisk() })
            settingsModel.sync = sync
            sync.startScheduling()
        }
        // The password vault (Touch ID, else the account password; the CI's test mode keeps it
        // in memory with demo logins, debug builds only).
        let vault: VaultStore
        if options.vaultTestMode {
            vault = VaultStore(inMemoryWith: MemorySecretStore())
        } else {
            vault = VaultStore.keychain(
                profileDirectory: options.profileDirectory,
                lockAfterMinutes: settingsModel.value("passwords.lock_after_minutes")?.doubleValue ?? 5)
        }
        vault.apply(settingsModel)
        model.vault = vault
        let autofill = AutofillController(store: vault)
        autofill.apply(settingsModel)
        model.autofill = autofill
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
        // `address.*`: recent searches, voice input, the suggestion rows.
        model.applyAddressBarSettings { settingsModel.value($0) }
        model.loadRecentSearches()
        // `sidebar.reading_list_mark_read_on_open`: opening a Reading List page marks it read.
        model.marksReadingItemsReadOnOpen =
            settingsModel.value("sidebar.reading_list_mark_read_on_open")?.boolValue ?? true
        // `playlist.*`: resume, autoadvance and the position rules of the Playlist's player.
        model.applyPlaylistSettings { settingsModel.value($0) }
        // Arranging the Playlist by hand switches `playlist.sort` to Custom Order.
        model.onPlaylistBecameManual = { [weak settingsModel] in settingsModel?.set("playlist.sort", .string("manual")) }
        // A saved change reaches the rest of the app at once.
        settingsModel.onChange = { [weak model, weak settingsModel] in
            guard let model, let settingsModel else { return }
            FaviconStore.shared.fetchesUnvisitedSites =
                settingsModel.value("home.fetch_missing_site_icons")?.boolValue ?? true
            model.showsAudioIndicator = settingsModel.value("tabs.show_audio_indicator")?.boolValue ?? true
            model.marksReadingItemsReadOnOpen =
                settingsModel.value("sidebar.reading_list_mark_read_on_open")?.boolValue ?? true
            model.applyAddressBarSettings { settingsModel.value($0) }
            model.applyPlaylistSettings { settingsModel.value($0) }
            model.vault?.apply(settingsModel)
            model.autofill?.apply(settingsModel)
            if let template = settingsModel.value("general.search_url")?.stringValue, !template.isEmpty {
                model.searchTemplate = template
            }
            do {
                try model.profile?.reloadConfig()
            } catch {
                model.errorMessage = error.localizedDescription
            }
            model.loadRecentSearches()
            // The Shields keys (level, lists, options) take effect at once.
            model.shields.settingsChanged()
            model.downloadsController.reloadSettings()
            // The web views follow the settings that are not Shields': text size, JavaScript,
            // images, cookies, pop-ups, permissions, gestures, keyword search...
            model.appleSettingsChanged()
            AppContext.windows?.settingsChanged()
            AppContext.localizer = Self.resolveLocalizer(options, settingsModel)
        }
        let extraWindows = MacWindows(
            profile: profile, openError: openError, settings: settingsModel, vault: vault, autofill: autofill,
            keeper: keeper)
        AppContext.windows = extraWindows
        _windows = State(initialValue: extraWindows)
        _browser = State(initialValue: model)
        _settings = State(initialValue: settingsModel)
        AppContext.browser = model
        AppContext.settings = settingsModel
        AppContext.localizer = Self.resolveLocalizer(options, settingsModel)
        if options.captureDirectory != nil {
            captureLog("app init done: \(model.bookmarks.count) bookmarks, \(model.history.count) history entries")
        }
    }

    static func resolveLocalizer(_ options: LaunchOptions, _ settings: SettingsModel) -> Localizer {
        options.language.map(Localizer.init(language:))
            ?? Localizer.chosen(setting: settings.value("general.language")?.stringValue)
    }

    var body: some Scene {
        Window("Axion", id: MacWindowID.first) {
            BrowserWindow(
                model: browser, openSettingsAtLaunch: options.openSettings, showsSidebar: !options.hideSidebar
            )
            .environment(\.localizer, localizer)
            // The chrome is not coloured by the accent; toggles, links and selections are.
            .tint(.primary)
            .environment(
                \.accentTint,
                AccentChoice.color(hex: settings.value("appearance.accent")?.stringValue) ?? Color.accentColor)
        }
        .defaultSize(width: 1280, height: 820)
        // Safari's window: one unified toolbar row, no title text (the Smart Search field
        // takes its place).
        .windowToolbarStyle(.unified(showsTitle: false))
        .commands {
            AxionCommands(fallback: browser, settings: settings, t: localizer)
        }

        // File > New Window: more windows, each with its own tabs over the same profile. They
        // are not brought back by the system's window restoration (the first window restores the
        // saved session, which holds every window's tabs).
        WindowGroup("Axion", id: MacWindowID.extra, for: UUID.self) { _ in
            ExtraBrowserWindow(
                windows: windows, localizer: localizer,
                accent: AccentChoice.color(hex: settings.value("appearance.accent")?.stringValue))
        }
        .defaultSize(width: 1280, height: 820)
        .windowToolbarStyle(.unified(showsTitle: false))
        .restorationBehavior(.disabled)

        Settings {
            SettingsRootView(model: settings)
                .environment(\.localizer, localizer)
                .tint(AccentChoice.color(hex: settings.value("appearance.accent")?.stringValue))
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
            if options.vaultTestMode, let vault = browser.vault {
                let unlocked = options.vaultUnlocked
                let logs = options.captureDirectory != nil
                Task { @MainActor in
                    await DemoData.seedPasswords(vault, staysUnlocked: unlocked)
                    if logs { captureLog("vault test mode: \(vault.state), \(vault.entries.count) entries shown") }
                }
            }
            browser.requestedPanel = options.quickAccess
        }
        CaptureRunner.start(options)
    }

    /// Back from another app (the desktop browser or an editor may have changed `config.toml`).
    func applicationDidBecomeActive(_ notification: Notification) {
        AppContext.settings?.reloadFromDisk()
        AppContext.browser?.vault?.lockIfIdle()
    }

    /// Hidden (Command-H): the passwords lock, as an iPhone app's do in the background.
    func applicationDidHide(_ notification: Notification) {
        AppContext.browser?.vault?.lock()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    /// Quitting (`NSApplication.willTerminateNotification`): the tabs as they are now are saved,
    /// without waiting for the delayed save.
    func applicationWillTerminate(_ notification: Notification) {
        AppContext.session?.saveNow()
        AppContext.browser?.vault?.lock()
        // `data.clear_cookies_on_quit`: the normal tabs' store (the one the pages use) is emptied.
        if AppContext.settings?.value("data.clear_cookies_on_quit")?.boolValue == true {
            AppContext.browser?.websiteData.clearOnQuit()
        }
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
