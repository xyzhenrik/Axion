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
    /// The browser settings are Axion's own Settings screen (`MobileSettingsView`, panes generated
    /// from the core's schema), saved to the account's `config.toml` like on the Mac.
    @MainActor
    @Observable
    public final class MobileSession {
        /// The interface language (`--lang`, else Settings > Language, read again after a change).
        public private(set) var localizer: Localizer
        public let settings: SettingsModel
        let profile: AxionProfile?
        let openError: String?
        let options: MobileLaunchOptions
        /// Saves and restores the windows' tabs.
        let sessionKeeper: SessionKeeper
        @ObservationIgnored private var terminateObserver: NSObjectProtocol?
        /// The password vault, shared by every window (Face ID, Touch ID or the passcode).
        let vault: VaultStore
        /// Saved logins in web pages, shared by every window.
        let autofill: AutofillController
        @ObservationIgnored private var backgroundObserver: NSObjectProtocol?
        /// The launch URLs and the launch actions go to the first window only.
        @ObservationIgnored private var launchURLsConsumed = false
        @ObservationIgnored private var launchActionsConsumed = false
        @ObservationIgnored private var browsers: [WeakBrowser] = []
        /// Download progress on the Lock Screen and in the Dynamic Island.
        @ObservationIgnored private var downloadActivity: DownloadLiveActivity?
        /// `appearance.icon_follows_dark_mode`: the windows report their interface style to it.
        @ObservationIgnored let iconSwitcher = AppIconSwitcher()

        /// Reads the launch arguments and opens the profile.
        public static func launch() -> MobileSession {
            MobileSession(
                options: MobileLaunchOptions(
                    arguments: CommandLine.arguments, environment: ProcessInfo.processInfo.environment))
        }

        init(options: MobileLaunchOptions) {
            self.options = options
            localizer = options.language.map(Localizer.init(language:)) ?? Localizer.preferred()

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
            localizer = Self.resolveLocalizer(options, settingsModel)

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
            autofill = AutofillController(store: store)
            autofill.apply(settingsModel)
            // Settings › Privacy: Clear Browsing Data and the website data list use the account's
            // persistent store (the same one the pages use: it is found by its saved identifier).
            WebKitPageHost.localizer = localizer
            let websiteData = WebsiteDataManager(profileDirectory: opened?.profileDirectory)
            settingsModel.websiteData = websiteData
            settingsModel.browsingData = BrowsingDataCleaner(profile: opened, websiteData: websiteData) {
                [weak self] in
                self?.browsers.forEach { $0.model?.reloadLibrary() }
            }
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
                    // `data.clear_cookies_on_quit`
                    if settingsModel.value("data.clear_cookies_on_quit")?.boolValue == true {
                        websiteData.clearOnQuit()
                    }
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
            // Downloads go to the Files folder the user grants at the first download.
            if let opened {
                let grant = DownloadFolderGrant.standard(profileDirectory: opened.profileDirectory)
                grant.presentPicker = { [weak grant] completion in
                    DownloadFolderPicker.present(startingAt: grant?.folderURL, completion: completion)
                }
                DownloadsController.controller(for: opened).folderGrant = grant
                settingsModel.downloadFolder = grant
            }
            // `downloads.live_activity`: the controller is the one every window's pages share.
            let activity = DownloadLiveActivity(
                controller: DownloadsController.controller(for: opened), localizer: { [weak self] in
                    self?.localizer ?? Localizer.preferred()
                })
            downloadActivity = activity
            activity.start()
        }

        /// `home.fetch_missing_site_icons` (the desktop's key): may icons of sites not visited
        /// yet be fetched.
        private func applyIconSetting() {
            iconSwitcher.update(
                follows: settings.value("appearance.icon_follows_dark_mode")?.boolValue ?? true)
            FaviconStore.shared.fetchesUnvisitedSites =
                settings.value("home.fetch_missing_site_icons")?.boolValue ?? true
        }

        /// `appearance.accent`: the app-wide tint (nil: the system's).
        var accentColor: Color? {
            AccentChoice.color(hex: settings.value("appearance.accent")?.stringValue)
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
            model.autofill = autofill
            model.showsAudioIndicator = showsAudioIndicator
            model.marksReadingItemsReadOnOpen = marksReadingItemsReadOnOpen
            model.applyAddressBarSettings { settings.value($0) }
            model.applyPlaylistSettings { settings.value($0) }
            model.onPlaylistBecameManual = { [weak settings] in settings?.set("playlist.sort", .string("manual")) }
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

        private static func resolveLocalizer(_ options: MobileLaunchOptions, _ settings: SettingsModel) -> Localizer {
            options.language.map(Localizer.init(language:))
                ?? Localizer.chosen(setting: settings.value("general.language")?.stringValue)
        }

        private func settingsChanged() {
            localizer = Self.resolveLocalizer(options, settings)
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
                browser.model?.applyPlaylistSettings { settings.value($0) }
                browser.model?.loadRecentSearches()
            }
            applyIconSetting()
            vault.apply(settings)
            autofill.apply(settings)
            // The Shields keys (level, lists, options) take effect at once.
            browsers.first?.model?.shields.settingsChanged()
            browsers.first?.model?.downloadsController.reloadSettings()
            // The web views follow the settings that are not Shields': text size, JavaScript,
            // images, cookies, pop-ups, permissions, gestures, keyword search...
            browsers.first?.model?.appleSettingsChanged()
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
        /// The open page's site with its own choices (the More sheet's and the iPad toolbar's
        /// Website Settings).
        case websiteSettings

        var id: String {
            switch self {
            case .more: "more"
            case .websiteSettings: "website-settings"
            case .quickAccess(let panel): "quick-access-" + panel.rawValue
            case .settings: "settings"
            }
        }
    }
#endif
