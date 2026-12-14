#if os(iOS)
    import AxionKit
    import AxionUI
    import Foundation
    import SwiftUI

    /// The app process's shared state: the opened profile, the Settings model and the interface
    /// language. Every window (iPad: several scenes) gets its own `BrowserModel` (its own tabs)
    /// over the same profile and settings.
    @MainActor
    public final class MobileSession {
        public let localizer: Localizer
        public let settings: SettingsModel
        let profile: AxionProfile?
        let openError: String?
        let options: MobileLaunchOptions
        /// The launch URLs and the launch sheet go to the first window only.
        private var launchURLsConsumed = false
        private var launchSheetConsumed = false
        private var browsers: [WeakBrowser] = []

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

            let settingsModel = SettingsModel(configDirectory: options.configDirectory)
            if let pane = options.settingsPane { settingsModel.selectedSectionID = pane }
            settingsModel.showAllKeys = options.showAllKeys
            settings = settingsModel
            // A saved change reaches every window at once.
            settingsModel.onChange = { [weak self] in
                self?.settingsChanged()
            }
        }

        /// The forced colour scheme (`--appearance`), nil to follow the system.
        var colorScheme: ColorScheme? {
            switch options.appearance?.lowercased() {
            case "dark": return .dark
            case "light": return .light
            default: return nil
            }
        }

        private var searchTemplate: String {
            let template = settings.value("general.search_url")?.stringValue ?? ""
            return template.isEmpty ? AddressInput.defaultSearchTemplate : template
        }

        /// A new window's browser state. The first one opens the launch URLs.
        func makeBrowser() -> BrowserModel {
            let model = BrowserModel(profile: profile, searchTemplate: searchTemplate)
            model.errorMessage = openError
            browsers.removeAll { $0.model == nil }
            browsers.append(WeakBrowser(model: model))
            if !launchURLsConsumed {
                launchURLsConsumed = true
                for (index, url) in options.urls.enumerated() {
                    if index == 0 { model.open(url) } else { model.newTab(url: url) }
                }
                mobileLog(
                    "window ready: \(model.tabs.count) tabs, \(model.bookmarks.count) bookmarks, "
                        + "\(model.history.count) history entries")
            }
            return model
        }

        /// The sheet the first window opens after launch (nil afterwards).
        func takeLaunchSheet() -> MobileSheet? {
            defer { launchSheetConsumed = true }
            guard !launchSheetConsumed else { return nil }
            return options.launchSheet
        }

        var launchLibraryShowsHistory: Bool { options.showHistory }

        private func settingsChanged() {
            do {
                try profile?.reloadConfig()
            } catch {
                for browser in browsers { browser.model?.errorMessage = error.localizedDescription }
            }
            let template = searchTemplate
            for browser in browsers { browser.model?.searchTemplate = template }
        }
    }

    @MainActor
    private struct WeakBrowser {
        weak var model: BrowserModel?
    }

    /// The sheets of a browser window.
    enum MobileSheet: String, Identifiable {
        case tabs
        case library
        case settings

        var id: String { rawValue }
    }
#endif
