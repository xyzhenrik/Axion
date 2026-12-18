import AxionKit
import Foundation

/// The Settings panes by their stable ids (`axion-config`'s `CATEGORIES`, the same as the
/// desktop's pane keys).
public enum SettingsPaneID: String, CaseIterable, Sendable {
    case general
    case appearance
    case tabs
    case startPage = "start-page"
    case privacy
    case passwords
    case websites
    case media
    case search
    case keyboard
    case account
    case about
    case advanced
}

/// Where an in-app link to Settings leads: a pane and, optionally, one key of it that is
/// scrolled to and highlighted.
public struct SettingsDestination: Equatable, Sendable {
    public var pane: SettingsPaneID
    public var key: String?

    public init(pane: SettingsPaneID, key: String? = nil) {
        self.pane = pane
        self.key = key
    }
}

/// How a link's pane and key become the pane that opens: the key's own pane wins when the given
/// pane does not hold it (a key moved), an unknown pane falls back to the key's pane and then to
/// the first one.
public enum SettingsLinkResolver {
    public struct Result: Equatable, Sendable {
        public var paneID: String
        /// The key to scroll to (nil when no pane has it).
        public var key: String?
        /// The key is one of the pane's keys that only "Show All Keys" lists.
        public var needsAllKeys: Bool
    }

    public static func resolve(_ destination: SettingsDestination, in sections: [SettingSection]) -> Result? {
        guard let first = sections.first else { return nil }
        let wanted = sections.first { $0.id == destination.pane.rawValue }
        guard let key = destination.key else {
            return Result(paneID: (wanted ?? first).id, key: nil, needsAllKeys: false)
        }
        func holds(_ section: SettingSection, raw: Bool) -> Bool {
            (raw ? section.rawGroups : section.groups).contains { $0.entries.contains { $0.key == key } }
        }
        if let wanted, holds(wanted, raw: false) {
            return Result(paneID: wanted.id, key: key, needsAllKeys: false)
        }
        if let owner = sections.first(where: { holds($0, raw: false) }) {
            return Result(paneID: owner.id, key: key, needsAllKeys: false)
        }
        if let owner = sections.first(where: { holds($0, raw: true) }) {
            return Result(paneID: owner.id, key: key, needsAllKeys: true)
        }
        // No pane lists the key: open the pane that was asked for, without a highlight.
        return Result(paneID: (wanted ?? first).id, key: nil, needsAllKeys: false)
    }
}

extension SettingsModel {
    /// Selects the destination's pane (the Mac's sidebar, the iPhone's and iPad's pushed pane)
    /// and asks the pane to scroll to the key and highlight it for a moment.
    @discardableResult
    public func open(_ destination: SettingsDestination) -> SettingsLinkResolver.Result? {
        guard let result = SettingsLinkResolver.resolve(destination, in: sections) else { return nil }
        searchText = ""
        if result.needsAllKeys { showAllKeys = true }
        selectedSectionID = result.paneID
        requestedPaneID = result.paneID
        focusKey = result.key
        return result
    }
}

extension BrowserModel {
    /// Asks the window to open Settings at a pane (and key): used by every in-app settings link
    /// (the Shields panel, a denied permission, the download folder, ...). The window shows
    /// Settings and `SettingsModel.open` selects the pane.
    public func openSettings(pane: SettingsPaneID, key: String? = nil) {
        requestedSettings = SettingsDestination(pane: pane, key: key)
    }
}
