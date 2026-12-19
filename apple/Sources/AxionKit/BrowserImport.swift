import AxionFFI
import Foundation

// Importing from the browsers installed on the Mac (the core's `axion-import`): plain Swift types
// for the profiles it finds and what an import did, the pure rules for what to run, and the
// wrapper over the FFI. The sheet is in AxionUI (`BrowserImporter`, `BrowserImportViews`).

/// Which kind of browser a source is.
public enum ImportBrowserFamily: Sendable, Equatable {
    case chromium
    case firefox
    case safari
}

/// One profile of one installed browser.
public struct ImportSource: Identifiable, Equatable, Sendable {
    /// Stable between runs; the core finds the profile again by it.
    public let id: String
    public let browser: String
    /// "Default", "Person 1" ... (empty for Safari).
    public let profile: String
    /// "Google Chrome · Default".
    public let label: String
    public let family: ImportBrowserFamily
    public let hasBookmarks: Bool
    public let hasHistory: Bool
    /// nil: could not be counted (Safari without Full Disk Access, a locked database).
    public let bookmarkCount: Int?
    public let historyCount: Int?
    /// The most recently used browser: preselected.
    public let isPrimary: Bool
    /// macOS blocks Safari's files until the app has Full Disk Access.
    public let needsFullDiskAccess: Bool

    public init(
        id: String, browser: String, profile: String = "", label: String? = nil,
        family: ImportBrowserFamily = .chromium, hasBookmarks: Bool = true, hasHistory: Bool = true,
        bookmarkCount: Int? = nil, historyCount: Int? = nil, isPrimary: Bool = false,
        needsFullDiskAccess: Bool = false
    ) {
        self.id = id
        self.browser = browser
        self.profile = profile
        self.label = label ?? (profile.isEmpty ? browser : browser + " · " + profile)
        self.family = family
        self.hasBookmarks = hasBookmarks
        self.hasHistory = hasHistory
        self.bookmarkCount = bookmarkCount
        self.historyCount = historyCount
        self.isPrimary = isPrimary
        self.needsFullDiskAccess = needsFullDiskAccess
    }
}

/// What to bring over.
public struct ImportItems: OptionSet, Sendable, Hashable {
    public let rawValue: Int

    public init(rawValue: Int) {
        self.rawValue = rawValue
    }

    public static let bookmarks = ImportItems(rawValue: 1 << 0)
    public static let history = ImportItems(rawValue: 1 << 1)

    public static let all: ImportItems = [.bookmarks, .history]
}

/// What importing did, added up over the sources.
public struct ImportCounts: Equatable, Sendable {
    public var bookmarksAdded = 0
    public var bookmarksExisting = 0
    public var historyAdded = 0
    public var historyExisting = 0
    public var readingAdded = 0
    public var readingExisting = 0
    /// Parts that could not be read while others could.
    public var warnings: [String] = []
    /// A source was skipped because macOS refused access to Safari's files.
    public var needsFullDiskAccess = false

    public init(
        bookmarksAdded: Int = 0, bookmarksExisting: Int = 0, historyAdded: Int = 0, historyExisting: Int = 0,
        readingAdded: Int = 0, readingExisting: Int = 0, warnings: [String] = [], needsFullDiskAccess: Bool = false
    ) {
        self.bookmarksAdded = bookmarksAdded
        self.bookmarksExisting = bookmarksExisting
        self.historyAdded = historyAdded
        self.historyExisting = historyExisting
        self.readingAdded = readingAdded
        self.readingExisting = readingExisting
        self.warnings = warnings
        self.needsFullDiskAccess = needsFullDiskAccess
    }

    /// Adds another source's numbers.
    public mutating func merge(_ other: ImportCounts) {
        bookmarksAdded += other.bookmarksAdded
        bookmarksExisting += other.bookmarksExisting
        historyAdded += other.historyAdded
        historyExisting += other.historyExisting
        readingAdded += other.readingAdded
        readingExisting += other.readingExisting
        warnings += other.warnings
        needsFullDiskAccess = needsFullDiskAccess || other.needsFullDiskAccess
    }

    /// Everything that is new.
    public var addedTotal: Int { bookmarksAdded + historyAdded + readingAdded }
    /// Everything that was there already.
    public var existingTotal: Int { bookmarksExisting + historyExisting + readingExisting }
}

/// The rules for choosing what runs.
public enum ImportSelection {
    /// The sources to preselect: the primary one, unless macOS blocks it.
    public static func defaults(_ sources: [ImportSource]) -> Set<String> {
        guard let primary = sources.first(where: { $0.isPrimary && !$0.needsFullDiskAccess }) else { return [] }
        return [primary.id]
    }

    /// What `source` can give of `items` (a profile without history has nothing to import there).
    public static func items(of source: ImportSource, wanted: ImportItems) -> ImportItems {
        var out: ImportItems = []
        if wanted.contains(.bookmarks) && source.hasBookmarks { out.insert(.bookmarks) }
        if wanted.contains(.history) && source.hasHistory { out.insert(.history) }
        return out
    }

    /// The runs for the chosen sources, in the order of `sources`; sources with nothing to give
    /// are left out.
    public static func runs(
        sources: [ImportSource], selected: Set<String>, wanted: ImportItems
    ) -> [(source: ImportSource, items: ImportItems)] {
        sources.compactMap { source -> (source: ImportSource, items: ImportItems)? in
            guard selected.contains(source.id) else { return nil }
            let chosen = ImportSelection.items(of: source, wanted: wanted)
            return chosen.isEmpty ? nil : (source, chosen)
        }
    }

    /// How many entries a selection holds, for the sheet's "about N bookmarks": counts of the
    /// chosen kinds; nil when no chosen source could be counted.
    public static func total(
        sources: [ImportSource], selected: Set<String>, wanted: ImportItems, of item: ImportItems
    ) -> Int? {
        guard wanted.contains(item) else { return nil }
        var sum = 0
        var counted = false
        for source in sources where selected.contains(source.id) {
            let count = item == .bookmarks ? source.bookmarkCount : source.historyCount
            if let count {
                sum += count
                counted = true
            }
        }
        return counted ? sum : nil
    }
}

/// Where macOS lets the user grant Full Disk Access.
public enum FullDiskAccess {
    public static let settingsURL = URL(
        string: "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
}

/// The core side: scanning for browsers and importing one of them into a profile.
public enum BrowserImportCore {
    /// The browsers under `home` with what they hold. Reads the databases: not on the main thread.
    public static func scan(home: URL) -> [ImportSource] {
        importScanSources(home: home.path).map { record in
            ImportSource(
                id: record.id, browser: record.browser, profile: record.profile, label: record.label,
                family: family(record.family), hasBookmarks: record.hasBookmarks,
                hasHistory: record.hasHistory, bookmarkCount: record.bookmarkCount.map(Int.init),
                historyCount: record.historyCount.map(Int.init), isPrimary: record.primary,
                needsFullDiskAccess: record.needsFullDiskAccess)
        }
    }

    private static func family(_ family: ImportFamily) -> ImportBrowserFamily {
        switch family {
        case .chromium: return .chromium
        case .firefox: return .firefox
        case .safari: return .safari
        }
    }
}

extension AxionProfile {
    /// Imports `items` of `source` (found under `home`) into this profile; what is there already
    /// (by address) is kept. Reads and writes: not on the main thread.
    public func importBrowser(source: ImportSource, home: URL, items: ImportItems) throws -> ImportCounts {
        let record = try core {
            try profile.importFromSource(
                home: home.path, sourceId: source.id, bookmarks: items.contains(.bookmarks),
                history: items.contains(.history))
        }
        return ImportCounts(
            bookmarksAdded: Int(record.bookmarksAdded), bookmarksExisting: Int(record.bookmarksExisting),
            historyAdded: Int(record.historyAdded), historyExisting: Int(record.historyExisting),
            readingAdded: Int(record.readingAdded), readingExisting: Int(record.readingExisting),
            warnings: record.warnings, needsFullDiskAccess: record.needsFullDiskAccess)
    }
}

/// What the importer needs from the core, so the sheet's logic is tested without it.
public protocol ImportBackend: Sendable {
    func scan() -> [ImportSource]
    func importSource(_ source: ImportSource, items: ImportItems) throws -> ImportCounts
}

/// The real backend: the user's home directory and the open profile.
public struct ProfileImportBackend: ImportBackend {
    private let profile: AxionProfile
    private let home: URL

    public init(profile: AxionProfile, home: URL = FileManager.default.homeDirectoryForCurrentUser) {
        self.profile = profile
        self.home = home
    }

    public func scan() -> [ImportSource] {
        BrowserImportCore.scan(home: home)
    }

    public func importSource(_ source: ImportSource, items: ImportItems) throws -> ImportCounts {
        try profile.importBrowser(source: source, home: home, items: items)
    }
}
