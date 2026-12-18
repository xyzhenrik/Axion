import AxionFFI
import Foundation

/// What an import of a bookmarks file did.
public struct BookmarkImportResult: Equatable, Sendable {
    public let added: Int
    /// Bookmarks that were bookmarked already (left as they are).
    public let existing: Int
    /// Pages added to the Reading List (only Axion's own file has some).
    public let readingAdded: Int

    public init(added: Int, existing: Int, readingAdded: Int = 0) {
        self.added = added
        self.existing = existing
        self.readingAdded = readingAdded
    }
}

/// Bookmark folders, moving and editing bookmarks, import and export, and the History panel's
/// day list and deletions. The rules (a folder cannot go into its own subtree, what an import
/// merges) are the core's; these only pass plain Swift types through.
extension AxionProfile {
    // MARK: Bookmark folders

    /// Every bookmark folder as a path ("Dev / Rust"), parents included, sorted. The top level
    /// ("Favourites") is not in the list.
    public func bookmarkFolders() throws -> [String] {
        try core { try profile.bookmarkFolders() }
    }

    /// Makes the folder `name` inside `parent` (empty: the top level) and returns its path.
    @discardableResult
    public func createBookmarkFolder(parent: String = "", name: String) throws -> String {
        try core { try profile.createBookmarkFolder(parent: parent, name: name) }
    }

    /// Renames a folder (everything in it comes along) and returns its new path.
    @discardableResult
    public func renameBookmarkFolder(_ path: String, to name: String) throws -> String {
        try core { try profile.renameBookmarkFolder(path: path, newName: name) }
    }

    /// Moves a folder into another (empty: the top level) and returns its new path. The core
    /// refuses a move into the folder itself or its own subfolders (throws).
    @discardableResult
    public func moveBookmarkFolder(_ path: String, into parent: String) throws -> String {
        try core { try profile.moveBookmarkFolder(path: path, parent: parent) }
    }

    /// Deletes a folder with its subfolders and all their bookmarks; returns how many bookmarks.
    @discardableResult
    public func deleteBookmarkFolder(_ path: String) throws -> Int {
        try Int(core { try profile.deleteBookmarkFolder(path: path) })
    }

    // MARK: Bookmarks

    /// Bookmarks a page in `folder` (empty: Favourites) and returns its id. A page that is
    /// bookmarked already keeps its entry, which gets this title and folder.
    @discardableResult
    public func addBookmark(url: String, title: String, folder: String) throws -> Int64 {
        try core { try profile.addBookmarkInFolder(url: url, title: title, folder: folder) }
    }

    /// Changes a bookmark's title, address and folder; throws when another bookmark has the
    /// address.
    public func updateBookmark(id: Int64, title: String, url: String, folder: String) throws {
        try core { try profile.updateBookmark(id: id, title: title, url: url, folder: folder) }
    }

    /// Puts a bookmark into `folder` (empty: Favourites), before the bookmark `before` when that
    /// one is in the folder, else at the end.
    public func moveBookmark(id: Int64, toFolder folder: String, before: Int64? = nil) throws {
        try core { try profile.moveBookmark(id: id, folder: folder, before: before) }
    }

    // MARK: Import and export

    /// Every bookmark as a Netscape bookmarks file (HTML), which every browser imports.
    public func exportBookmarksHTML() throws -> String {
        try core { try profile.exportBookmarksHtml() }
    }

    /// Imports the text of a bookmarks file (Netscape HTML, Chromium or Firefox JSON, Axion's
    /// own JSON). Bookmarks already there are left alone; text that is no bookmarks file throws.
    public func importBookmarks(text: String) throws -> BookmarkImportResult {
        let counts = try core { try profile.importBookmarksText(text: text) }
        return BookmarkImportResult(
            added: Int(counts.added), existing: Int(counts.existing), readingAdded: Int(counts.readingAdded))
    }

    // MARK: History

    /// The History list: one entry per page and day (a page visited on several days is under
    /// each), newest first, matching every word of `query` (all when empty). Days are the
    /// user's, in `timeZone`.
    public func historyByDay(
        query: String = "", limit: Int = 1000, timeZone: TimeZone = .current
    ) throws -> [HistoryItem] {
        let offset = Int32(clamping: timeZone.secondsFromGMT(for: Date()))
        return try core {
            try profile.historyByDay(query: query, limit: UInt32(clamping: limit), utcOffsetSeconds: offset)
        }.map {
            HistoryItem(
                url: $0.url, title: $0.title, visitCount: Int($0.visitCount),
                lastVisit: Date(timeIntervalSince1970: TimeInterval($0.lastVisit)))
        }
    }

    /// Removes one page from the history (all its visits).
    public func deleteHistory(url: String) throws {
        try core { try profile.deleteHistoryUrl(url: url) }
    }

    /// Removes every page of a site from the history (`HistoryItem.siteHost`); returns how many.
    @discardableResult
    public func deleteHistory(site: String) throws -> Int {
        try Int(core { try profile.deleteHistorySite(host: site) })
    }

    /// Clears the history visited at or after `since` (nil: all of it).
    public func clearHistory(since: Date?) throws {
        let seconds = since.map { Int64($0.timeIntervalSince1970.rounded(.down)) } ?? 0
        try core { try profile.clearHistorySince(since: seconds) }
    }
}
