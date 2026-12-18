#if os(iOS)
    import AxionKit
    import AxionUI
    import Foundation
    import Observation
    import SwiftUI
    import UIKit

    /// The app process's shared state: the opened profile, the settings and the interface
    /// language. Every window (iPad: several scenes) gets its own `BrowserModel` (its own tabs)
    /// over the same profile and settings.
    ///
    /// Session restore (`SessionKeeper`): the saved session is read at launch; each new window
    /// takes the next saved window (iPad: the system brings back its windows, and the first
    /// window opens the ones it did not; iPhone: every saved window's tabs come back in the one
    /// window). The tabs are saved a second after each change and when a window goes to the
    /// background.
    ///
    /// Browser settings live in the system Settings app (the generated `Settings.bundle`): at
    /// launch and each time a window comes back to the foreground, `SystemSettingsSync` copies
    /// what the user changed there into `config.toml` (system → user defaults → core, one way).
    @MainActor
    @Observable
    public final class MobileSession {
        public let localizer: Localizer
        public let settings: SettingsModel
        let profile: AxionProfile?
        let openError: String?
        let options: MobileLaunchOptions
        /// Saves and restores the windows' tabs.
        let sessionKeeper: SessionKeeper
        @ObservationIgnored private var terminateObserver: NSObjectProtocol?
        /// The password vault, shared by every window (Face ID, Touch ID or the passcode).
        let vault: VaultStore
        @ObservationIgnored private var backgroundObserver: NSObjectProtocol?
        /// The keys the Settings app shows (the rest is listed in the app's own Settings screen).
        let systemSettingKeys: Set<String>
        /// Values from the Settings app the core refused at the last sync, by key.
        private(set) var systemSettingsRefused: [String: String] = [:]
        private let systemSettings: SystemSettingsSync?
        /// The launch URLs and the launch actions go to the first window only.
        @ObservationIgnored private var launchURLsConsumed = false
        @ObservationIgnored private var launchActionsConsumed = false
        @ObservationIgnored private var browsers: [WeakBrowser] = []

        /// Reads the launch arguments, takes over the Settings app's changes and opens the profile.
        public static func launch() -> MobileSession {
            MobileSession(
                options: MobileLaunchOptions(
                    arguments: CommandLine.arguments, environment: ProcessInfo.processInfo.environment))
        }

        init(options: MobileLaunchOptions) {
            self.options = options
            localizer = options.language.map(Localizer.init(language:)) ?? Localizer.preferred()

            // The Settings app's values reach config.toml before anything reads it.
            var sync: SystemSettingsSync?
            var refused: [String: String] = [:]
            if let schema = try? SettingsSchema.load() {
                let made = SystemSettingsSync(schema: schema)
                made.registerDefaults()
                sync = made
                do {
                    let outcome = made.apply(to: try AxionSettings(configDirectory: options.configDirectory))
                    refused = outcome.refused
                    mobileLog("system settings: \(outcome.applied.count) applied, \(outcome.refused.count) refused")
                } catch {
                    mobileLog("system settings: config.toml unreadable: \(error)")
                }
            }
            systemSettings = sync
            systemSettingKeys = Set(sync?.keys.map(\.key) ?? [])

            var opened: AxionProfile?
            var failure: String?
            do {
                let profile = try AxionProfile(
                    profileDirectory: options.profileDirectory, configDirectory: options.configDirectory)
                if options.seedDemo { try DemoData.seed(profile) }
                opened = profile
            } catch {
                failure = error.localizedDescription
            }
            profile = opened
            openError = failure
            mobileLog("profile " + (opened == nil ? "failed: " + (failure ?? "unknown error") : "open"))

            // The saved session is read before the first window asks for its tabs.
            let keeper = SessionKeeper.standard(profile: opened, log: { mobileLog($0) })
            keeper.load(restore: (opened?.restoresSessionAtLaunch ?? false) && !options.freshSession)
            sessionKeeper = keeper

            let settingsModel = SettingsModel(configDirectory: options.configDirectory)
            settings = settingsModel

            // The CI's test mode (debug builds only) keeps the vault in memory: the simulator
            // has no passcode, so the Keychain item could not be protected.
            let store: VaultStore
            if options.vaultTestMode {
                store = VaultStore(inMemoryWith: MemorySecretStore())
            } else {
                store = VaultStore.keychain(
                    profileDirectory: options.profileDirectory,
                    lockAfterMinutes: settingsModel.value("passwords.lock_after_minutes")?.doubleValue ?? 5)
            }
            store.apply(settingsModel)
            store.log = { mobileLog($0) }
            vault = store
            // Every stored property is set: an observed property may be assigned now.
            systemSettingsRefused = refused
            // A saved change reaches every window at once.
            settingsModel.onChange = { [weak self] in
                self?.settingsChanged()
            }
            applyIconSetting()
            // iOS rarely tells an app it ends (the scenes' background phase saves first), but
            // when it does, the tabs as they are now are saved.
            terminateObserver = NotificationCenter.default.addObserver(
                forName: UIApplication.willTerminateNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.sessionKeeper.saveNow()
                    self?.vault.lock()
                }
            }
            // The app leaves the foreground (every window): the passwords lock, as other apps'
            // do. Not on `.inactive`: the Face ID prompt itself makes the app inactive.
            backgroundObserver = NotificationCenter.default.addObserver(
                forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.vault.lock() }
            }
            if options.vaultTestMode {
                let unlocked = options.vaultUnlocked
                Task { @MainActor in
                    await DemoData.seedPasswords(store, staysUnlocked: unlocked)
                    mobileLog("vault test mode: \(store.state), \(store.entries.count) entries shown")
                }
            }
        }

        /// `home.fetch_missing_site_icons` (the desktop's key): may icons of sites not visited
        /// yet be fetched.
        private func applyIconSetting() {
            FaviconStore.shared.fetchesUnvisitedSites =
                settings.value("home.fetch_missing_site_icons")?.boolValue ?? true
        }

        /// The forced colour scheme (`--appearance`), nil to follow the system.
        var colorScheme: ColorScheme? {
            switch options.appearance?.lowercased() {
            case "dark": return .dark
            case "light": return .light
            default: return nil
            }
        }

        /// `tabs.show_audio_indicator` (the desktop's key): the speaker on tabs that play audio
        /// or are muted.
        private var showsAudioIndicator: Bool {
            settings.value("tabs.show_audio_indicator")?.boolValue ?? true
        }

        /// `sidebar.reading_list_mark_read_on_open` (the desktop's key).
        private var marksReadingItemsReadOnOpen: Bool {
            settings.value("sidebar.reading_list_mark_read_on_open")?.boolValue ?? true
        }

        private var searchTemplate: String {
            let template = settings.value("general.search_url")?.stringValue ?? ""
            return template.isEmpty ? AddressInput.defaultSearchTemplate : template
        }

        /// A new window's browser state. The first one opens the launch URLs.
        func makeBrowser() -> BrowserModel {
            let model = BrowserModel(profile: profile, searchTemplate: searchTemplate)
            model.errorMessage = openError
            model.vault = vault
            model.showsAudioIndicator = showsAudioIndicator
            model.marksReadingItemsReadOnOpen = marksReadingItemsReadOnOpen
            model.applyAddressBarSettings { settings.value($0) }
            model.loadRecentSearches()
            browsers.removeAll { $0.model == nil }
            browsers.append(WeakBrowser(model: model))
            // The next saved window; without windows of their own (iPhone) all of them.
            if sessionKeeper.hasPendingWindows {
                sessionKeeper.restore(into: model, mergingRest: !Self.hasWindows)
            }
            sessionKeeper.register(model)
            if !launchURLsConsumed {
                launchURLsConsumed = true
                // After a restored session every launch address gets a new tab.
                for (index, url) in options.urls.enumerated() {
                    if index == 0 && !model.restoredSession { model.open(url) } else { model.newTab(url: url) }
                }
                if let number = options.selectTab { model.selectTab(number: number) }
                if options.demoAudio {
                    model.applyDemoAudio()
                    mobileLog("demo audio: tab 2 marked as playing audio, tab 3 pinned")
                }
                let idiom = UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone"
                mobileLog(
                    "multiple windows supported: \(UIApplication.shared.supportsMultipleScenes) "
                        + "(\(idiom), \(UIApplication.shared.connectedScenes.count) scenes connected)")
                mobileLog(
                    "window ready: \(model.tabs.count) tabs, \(model.bookmarks.count) bookmarks, "
                        + "\(model.history.count) history entries")
            }
            return model
        }

        /// Whether the app can show several windows (iPad; the iPhone has one scene whatever the
        /// scene manifest says).
        static var hasWindows: Bool {
            UIDevice.current.userInterfaceIdiom == .pad && UIApplication.shared.supportsMultipleScenes
        }

        /// What the first window does after launch (nil afterwards).
        func takeLaunchActions() -> MobileLaunchActions? {
            defer { launchActionsConsumed = true }
            guard !launchActionsConsumed else { return nil }
            return MobileLaunchActions(
                sheet: options.launchSheet, showTabs: options.showTabs, scrollDemo: options.scrollDemo,
                restoresWindows: sessionKeeper.restoresWindows,
                openSecondWindow: options.openSecondWindow, demoAudio: options.demoAudio,
                loadAllTabs: options.loadAllTabs,
                loadAllTabsTimeout: options.loadAllTabsTimeout, delay: options.sheetAfter)
        }

        /// Back in the foreground: the user may have changed settings in the Settings app.
        func syncSystemSettings() {
            guard let systemSettings else { return }
            do {
                let outcome = systemSettings.apply(to: try AxionSettings(configDirectory: options.configDirectory))
                systemSettingsRefused = outcome.refused
                if !outcome.applied.isEmpty {
                    mobileLog("system settings applied: \(outcome.applied.joined(separator: ", "))")
                    // Shows the new values and tells every window (onChange).
                    settings.reloadFromDisk()
                }
            } catch {
                mobileLog("system settings: config.toml unreadable: \(error)")
            }
        }

        private func settingsChanged() {
            do {
                try profile?.reloadConfig()
            } catch {
                for browser in browsers { browser.model?.errorMessage = error.localizedDescription }
            }
            let template = searchTemplate
            let indicator = showsAudioIndicator
            let marksRead = marksReadingItemsReadOnOpen
            for browser in browsers {
                browser.model?.searchTemplate = template
                browser.model?.showsAudioIndicator = indicator
                browser.model?.marksReadingItemsReadOnOpen = marksRead
                browser.model?.applyAddressBarSettings { settings.value($0) }
                browser.model?.loadRecentSearches()
            }
            applyIconSetting()
            vault.apply(settings)
        }
    }

    @MainActor
    private struct WeakBrowser {
        weak var model: BrowserModel?
    }

    /// What the first window does after launch (CI screenshots).
    struct MobileLaunchActions {
        var sheet: MobileSheet?
        var showTabs: Bool
        var scrollDemo: Bool
        /// Saved windows the system did not bring back are opened as windows of their own.
        var restoresWindows: Bool
        var openSecondWindow: Bool
        /// `--demo-audio` (applied when the window's browser was made): only says capture-ready.
        var demoAudio: Bool
        /// Wait until every tab's page is pictured (at most `loadAllTabsTimeout` seconds)
        /// before the tab overview opens.
        var loadAllTabs: Bool
        var loadAllTabsTimeout: Double
        /// Seconds after the window appeared.
        var delay: Double
    }

    /// The sheets of a browser window.
    enum MobileSheet: Identifiable, Hashable {
        /// A Quick Access panel (the desktop sidebar's Quick Access rows).
        case quickAccess(QuickAccessPanel)
        /// Axion's own Settings screen (the rest is in the system Settings app).
        case settings
        /// The iPhone's More sheet (Settings first, page actions, Quick Access).
        case more

        var id: String {
            switch self {
            case .more: "more"
            case .quickAccess(let panel): "quick-access-" + panel.rawValue
            case .settings: "settings"
            }
        }
    }
#endif
