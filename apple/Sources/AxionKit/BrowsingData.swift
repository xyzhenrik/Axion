import Foundation

// Pure logic behind website data, "Clear Browsing Data" and the page's JavaScript dialogs. No
// WebKit in here, so it is unit tested without an engine (the WebKit side is in AxionUI).

/// How far back "Clear Browsing Data" goes (`data.clear_range` of the core's config).
public enum ClearRange: String, CaseIterable, Sendable, Hashable {
    case lastHour = "last_hour"
    case lastDay = "last_day"
    case today
    case lastWeek = "last_week"
    case allTime = "all_time"

    /// The oldest moment that is cleared, nil for "all time" (everything goes).
    public func start(now: Date, calendar: Calendar = .current) -> Date? {
        switch self {
        case .lastHour: return now.addingTimeInterval(-3600)
        case .lastDay: return now.addingTimeInterval(-86400)
        case .today: return calendar.startOfDay(for: now)
        case .lastWeek: return now.addingTimeInterval(-7 * 86400)
        case .allTime: return nil
        }
    }

    /// The same moment as unix seconds for the core (0: everything).
    public func startSeconds(now: Date, calendar: Calendar = .current) -> Int64 {
        guard let start = start(now: now, calendar: calendar) else { return 0 }
        return Int64(start.timeIntervalSince1970)
    }
}

/// What "Clear Browsing Data" removes (like Safari's list of checkboxes).
public struct BrowsingDataKinds: OptionSet, Sendable, Hashable {
    public let rawValue: Int

    public init(rawValue: Int) {
        self.rawValue = rawValue
    }

    /// Visited pages (the core's history).
    public static let history = BrowsingDataKinds(rawValue: 1 << 0)
    /// Cookies and site data: cookies, local storage, IndexedDB, service workers.
    public static let cookiesAndSiteData = BrowsingDataKinds(rawValue: 1 << 1)
    /// Cached images and files.
    public static let cache = BrowsingDataKinds(rawValue: 1 << 2)
    /// The download list (the files stay).
    public static let downloads = BrowsingDataKinds(rawValue: 1 << 3)

    public static let all: BrowsingDataKinds = [.history, .cookiesAndSiteData, .cache, .downloads]
}

/// Which WebKit data type names belong to which choice. The names are the string values of
/// `WKWebsiteDataType...` (stable constants), kept here as plain strings so this stays testable.
public enum WebsiteDataTypeNames {
    public static let cookies = "WKWebsiteDataTypeCookies"
    public static let localStorage = "WKWebsiteDataTypeLocalStorage"
    public static let sessionStorage = "WKWebsiteDataTypeSessionStorage"
    public static let indexedDB = "WKWebsiteDataTypeIndexedDBDatabases"
    public static let webSQL = "WKWebsiteDataTypeWebSQLDatabases"
    public static let offlineApplicationCache = "WKWebsiteDataTypeOfflineWebApplicationCache"
    public static let serviceWorkers = "WKWebsiteDataTypeServiceWorkerRegistrations"
    public static let fileSystem = "WKWebsiteDataTypeFileSystem"
    public static let searchFieldRecentSearches = "WKWebsiteDataTypeSearchFieldRecentSearches"
    public static let diskCache = "WKWebsiteDataTypeDiskCache"
    public static let memoryCache = "WKWebsiteDataTypeMemoryCache"
    public static let fetchCache = "WKWebsiteDataTypeFetchCache"

    /// Cookies and everything a site stores for itself.
    public static let siteData: Set<String> = [
        cookies, localStorage, sessionStorage, indexedDB, webSQL, offlineApplicationCache,
        serviceWorkers, fileSystem, searchFieldRecentSearches,
    ]
    /// Cached copies of pages and files.
    public static let cache: Set<String> = [diskCache, memoryCache, fetchCache]

    /// The WebKit types a set of choices removes (history and downloads are the core's).
    public static func types(for kinds: BrowsingDataKinds) -> Set<String> {
        var types: Set<String> = []
        if kinds.contains(.cookiesAndSiteData) { types.formUnion(siteData) }
        if kinds.contains(.cache) { types.formUnion(cache) }
        return types
    }
}

/// Where an account's `WKWebsiteDataStore` identifier is kept: one UUID per profile, so every
/// account has its own cookies and site data (like the desktop's per-account profile folders)
/// and a launch finds the same store again.
public enum WebsiteDataStoreIdentifier {
    public static let fileName = "website-data-store-id"

    /// The profile's identifier; made and saved on first use. When the file cannot be written
    /// the new identifier is still returned (the data is kept for this run).
    public static func load(in profileDirectory: URL, fileManager: FileManager = .default) -> UUID {
        let file = profileDirectory.appendingPathComponent(fileName)
        if let text = try? String(contentsOf: file, encoding: .utf8),
            let id = UUID(uuidString: text.trimmingCharacters(in: .whitespacesAndNewlines))
        {
            return id
        }
        let id = UUID()
        try? fileManager.createDirectory(at: profileDirectory, withIntermediateDirectories: true)
        try? id.uuidString.write(to: file, atomically: true, encoding: .utf8)
        return id
    }
}

/// One site's stored data, for the "Website Data" list (records of the same site, merged).
public struct WebsiteDataSite: Identifiable, Hashable, Sendable {
    /// The site's name (the record's display name, e.g. `example.com`).
    public let name: String
    /// What it stores, in WebKit data type names.
    public let types: Set<String>

    public var id: String { name }

    public init(name: String, types: Set<String>) {
        self.name = name
        self.types = types
    }

    /// Groups records `(displayName, types)` by name (sorted by name, the types of a name
    /// merged; empty names dropped).
    public static func merge(_ records: [(name: String, types: Set<String>)]) -> [WebsiteDataSite] {
        var byName: [String: Set<String>] = [:]
        for record in records where !record.name.isEmpty {
            byName[record.name, default: []].formUnion(record.types)
        }
        return byName.map { WebsiteDataSite(name: $0.key, types: $0.value) }
            .sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
    }

    /// Sites matching a search text (name contains it, case and diacritics ignored).
    public static func filter(_ sites: [WebsiteDataSite], search: String) -> [WebsiteDataSite] {
        let needle = search.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !needle.isEmpty else { return sites }
        return sites.filter { $0.name.range(of: needle, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
    }
}

// MARK: JavaScript dialogs

/// What a page asked for.
public enum PageDialogKind: Hashable, Sendable {
    /// `alert()`
    case alert
    /// `confirm()`
    case confirm
    /// `prompt()` with the default text
    case prompt(defaultText: String)
    /// A permission question from the engine (device motion): Allow / Don't Allow.
    case permission
}

/// A dialog waiting to be shown for a tab.
public struct PageDialogRequest: Identifiable, Hashable, Sendable {
    public let id: UUID
    public let kind: PageDialogKind
    public let message: String
    /// The page's host (the dialog's title, like Safari).
    public let host: String

    public init(id: UUID = UUID(), kind: PageDialogKind, message: String, host: String) {
        self.id = id
        self.kind = kind
        self.message = message
        self.host = host
    }
}

/// The dialogs of one tab: shown one after the other; a page that keeps opening them is offered
/// "Don't allow more dialogs from this page" from the third dialog on, and after that its
/// dialogs are not shown at all (until the tab navigates).
public struct PageDialogQueue: Equatable, Sendable {
    /// The dialog count after which the option is offered (the third dialog has it).
    public static let offersSuppressionAfter = 2

    /// The shown one first, then the waiting ones.
    public private(set) var pending: [PageDialogRequest] = []
    /// How many dialogs have been shown since the last navigation (the current one included).
    public private(set) var shownCount = 0
    /// The user chose not to allow more dialogs.
    public private(set) var isSuppressed = false

    public init() {}

    public var current: PageDialogRequest? { pending.first }

    /// Whether the dialog on screen has the "Don't allow more" choice.
    public var offersSuppression: Bool {
        guard let current else { return false }
        if case .permission = current.kind { return false }
        return shownCount > Self.offersSuppressionAfter
    }

    /// Queues a dialog; false when the page was blocked from opening more (nothing is queued,
    /// the caller answers it with the default at once).
    @discardableResult
    public mutating func enqueue(_ request: PageDialogRequest) -> Bool {
        if isSuppressed, request.kind != .permission { return false }
        pending.append(request)
        if pending.count == 1 { shownCount += 1 }
        return true
    }

    /// The shown dialog was answered: it leaves and the next one (if any) is shown.
    @discardableResult
    public mutating func finishCurrent() -> PageDialogRequest? {
        guard !pending.isEmpty else { return nil }
        let done = pending.removeFirst()
        if !pending.isEmpty { shownCount += 1 }
        return done
    }

    /// "Don't allow more": every dialog of the page, shown and waiting, is dropped (returned so
    /// the caller answers each with its default) and later ones are refused.
    public mutating func suppress() -> [PageDialogRequest] {
        isSuppressed = true
        let dropped = pending
        pending = []
        return dropped
    }

    /// A navigation or close: dropped dialogs are returned (answered with defaults), the counter
    /// and the block start over.
    public mutating func reset() -> [PageDialogRequest] {
        let dropped = pending
        self = PageDialogQueue()
        return dropped
    }
}
