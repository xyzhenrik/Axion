import AppKit
import AxionKit
import AxionUI
import SwiftUI

/// The ids of the Mac app's window scenes.
enum MacWindowID {
    /// The first window (made at launch; it restores the saved session).
    static let first = "browser"
    /// Every other window (File > New Window, the toolbar's New Window item).
    static let extra = "window"
}

/// The focused window's browser, for the menu bar's commands.
struct BrowserModelFocusKey: FocusedValueKey {
    typealias Value = BrowserModel
}

extension FocusedValues {
    var browserModel: BrowserModel? {
        get { self[BrowserModelFocusKey.self] }
        set { self[BrowserModelFocusKey.self] = newValue }
    }
}

/// The windows of the Mac app beyond the first. Every window has its own `BrowserModel` (its own
/// tabs, groups and tools) over the process's shared profile, settings, vault, Shields and
/// downloads, as the desktop browser's windows have: one process per account, many windows.
/// The tabs of every window are saved together in the session (`SessionKeeper`).
@MainActor
final class MacWindows {
    private struct WeakBrowser {
        weak var model: BrowserModel?
    }

    private let profile: AxionProfile?
    private let openError: String?
    private let settings: SettingsModel
    private let vault: VaultStore
    private let autofill: AutofillController
    private let keeper: SessionKeeper
    private var extras: [WeakBrowser] = []

    init(
        profile: AxionProfile?, openError: String?, settings: SettingsModel, vault: VaultStore,
        autofill: AutofillController, keeper: SessionKeeper
    ) {
        self.profile = profile
        self.openError = openError
        self.settings = settings
        self.vault = vault
        self.autofill = autofill
        self.keeper = keeper
    }

    private var searchTemplate: String {
        let template = settings.value("general.search_url")?.stringValue ?? ""
        return template.isEmpty ? AddressInput.defaultSearchTemplate : template
    }

    /// The values of the settings that every window's model holds itself.
    func apply(to model: BrowserModel) {
        model.showsAudioIndicator = settings.value("tabs.show_audio_indicator")?.boolValue ?? true
        model.marksReadingItemsReadOnOpen =
            settings.value("sidebar.reading_list_mark_read_on_open")?.boolValue ?? true
        model.applyAddressBarSettings { settings.value($0) }
        model.applyPlaylistSettings { settings.value($0) }
        model.onPlaylistBecameManual = { [weak settings] in settings?.set("playlist.sort", .string("manual")) }
        model.loadRecentSearches()
        if let template = settings.value("general.search_url")?.stringValue, !template.isEmpty {
            model.searchTemplate = template
        }
    }

    /// A new window's browser state: one new tab, registered with the session.
    func makeBrowser() -> BrowserModel {
        let model = BrowserModel(profile: profile, searchTemplate: searchTemplate)
        model.errorMessage = openError
        model.vault = vault
        model.autofill = autofill
        model.importer = settings.importer
        apply(to: model)
        extras.removeAll { $0.model == nil }
        extras.append(WeakBrowser(model: model))
        keeper.register(model)
        return model
    }

    /// A window closed for good: its tabs leave the session.
    func close(_ model: BrowserModel) {
        extras.removeAll { $0.model == nil || $0.model === model }
        keeper.unregister(model)
    }

    /// A saved change of the settings reaches the other windows (the first one is updated by
    /// the app itself).
    func settingsChanged() {
        for model in extras.compactMap(\.model) {
            apply(to: model)
        }
    }
}

/// A browser window made with "New Window": its model is made when it first appears (SwiftUI may
/// build the view more than once, and every extra model would open a tab of its own).
struct ExtraBrowserWindow: View {
    let windows: MacWindows
    let localizer: Localizer
    let accent: Color?
    @State private var browser: BrowserModel?

    var body: some View {
        Group {
            if let browser {
                BrowserWindow(model: browser, openSettingsAtLaunch: false)
                    .environment(\.localizer, localizer)
                    .tint(accent)
                    .onDisappear { windows.close(browser) }
            } else {
                Color.clear
                    .onAppear {
                        if browser == nil { browser = windows.makeBrowser() }
                    }
            }
        }
    }
}
