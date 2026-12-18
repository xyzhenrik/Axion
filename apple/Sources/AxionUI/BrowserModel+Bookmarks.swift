import AxionKit
import Foundation

/// What the Add Bookmark sheet edits: a new bookmark of the selected page, or an existing one.
public struct AddBookmarkDraft: Identifiable, Equatable, Sendable {
    public let id = UUID()
    /// The bookmark being edited; nil for a new one.
    public var existingID: Int64?
    public var title: String
    public var url: String
    /// The folder path; empty is Favourites.
    public var folder: String

    public init(existingID: Int64? = nil, title: String, url: String, folder: String = "") {
        self.existingID = existingID
        self.title = title
        self.url = url
        self.folder = folder
    }

    /// The address is usable: not empty, no spaces.
    public var isValid: Bool {
        let trimmed = url.trimmingCharacters(in: .whitespaces)
        return !trimmed.isEmpty && !trimmed.contains(where: \.isWhitespace)
    }
}

/// What a drag of a bookmark or a folder carries (`Transferable` in the views).
public struct BookmarkDrag: Codable, Hashable, Sendable {
    public enum Kind: String, Codable, Sendable { case bookmark, folder }

    public var kind: Kind
    public var bookmarkID: Int64
    public var folderPath: String

    public static func bookmark(_ id: Int64) -> BookmarkDrag {
        BookmarkDrag(kind: .bookmark, bookmarkID: id, folderPath: "")
    }

    public static func folder(_ path: String) -> BookmarkDrag {
        BookmarkDrag(kind: .folder, bookmarkID: 0, folderPath: path)
    }
}

/// Bookmark folders, moving and editing bookmarks, import and export, and the History panel's
/// list and deletions. Every call goes to the core; the lists are read again afterwards, and a
/// refusal (a folder into its own subtree, an address that is taken) shows as `errorMessage`.
extension BrowserModel {
    // MARK: Reading

    /// The bookmarks in their folders.
    public var bookmarkTree: BookmarkTree {
        BookmarkTree(folderPaths: bookmarkFolders, bookmarks: bookmarks)
    }

    /// The Favourites (the bookmarks outside every folder): what the start page shows.
    public var favourites: [Bookmark] {
        bookmarks.filter { $0.folderPath.isEmpty }
    }

    /// The selected tab shows a page that can be bookmarked.
    public var canAddBookmark: Bool {
        profile != nil && selectedTab?.page.url != nil
    }

    func refreshBookmarks(_ profile: AxionProfile) throws {
        bookmarks = try profile.bookmarks()
        bookmarkFolders = try profile.bookmarkFolders()
    }

    /// Runs a change of the bookmarks and reads them again; nil (with `errorMessage`) when the
    /// core refused.
    private func changeBookmarks<T>(_ change: (AxionProfile) throws -> T) -> T? {
        guard let profile else { return nil }
        do {
            let result = try change(profile)
            try refreshBookmarks(profile)
            return result
        } catch {
            errorMessage = error.localizedDescription
            try? refreshBookmarks(profile)
            return nil
        }
    }

    // MARK: Adding and editing

    /// What the Add Bookmark sheet starts with for the selected page: its edit form when the page
    /// is bookmarked already, else a new bookmark in Favourites. nil when no page is shown.
    public func draftForSelectedPage() -> AddBookmarkDraft? {
        guard profile != nil, let page = selectedTab?.page, let url = page.url?.absoluteString else { return nil }
        if let existing = bookmarks.first(where: { $0.url == url }) {
            return AddBookmarkDraft(
                existingID: existing.id, title: existing.title, url: existing.url, folder: existing.folderPath)
        }
        let title = page.title.isEmpty ? (page.url?.host ?? url) : page.title
        return AddBookmarkDraft(title: title, url: url, folder: "")
    }

    /// Opens the Add Bookmark sheet for the selected page (`addBookmarkSheet(_:)` shows it).
    public func beginAddBookmark() {
        addBookmarkDraft = draftForSelectedPage()
    }

    /// Saves what the sheet edited: a new bookmark, or the changes of an existing one.
    @discardableResult
    public func saveBookmark(_ draft: AddBookmarkDraft) -> Bool {
        guard draft.isValid else { return false }
        let url = draft.url.trimmingCharacters(in: .whitespaces)
        return changeBookmarks { profile in
            if let id = draft.existingID {
                try profile.updateBookmark(id: id, title: draft.title, url: url, folder: draft.folder)
            } else {
                try profile.addBookmark(url: url, title: draft.title, folder: draft.folder)
            }
            return true
        } ?? false
    }

    // MARK: Folders

    /// Makes a folder inside `parent` (empty: Favourites) and returns its path.
    @discardableResult
    public func createBookmarkFolder(parent: String, name: String) -> String? {
        changeBookmarks { try $0.createBookmarkFolder(parent: parent, name: name) }
    }

    /// Renames a folder; returns its new path.
    @discardableResult
    public func renameBookmarkFolder(_ path: String, to name: String) -> String? {
        changeBookmarks { try $0.renameBookmarkFolder(path, to: name) }
    }

    /// Deletes a folder with everything in it.
    public func deleteBookmarkFolder(_ path: String) {
        _ = changeBookmarks { try $0.deleteBookmarkFolder(path) }
    }

    /// Moves a folder into another (empty: Favourites); false when that is not allowed.
    @discardableResult
    public func moveBookmarkFolder(_ path: String, into parent: String) -> Bool {
        guard bookmarkTree.canMoveFolder(path, into: parent) else { return false }
        return changeBookmarks { try $0.moveBookmarkFolder(path, into: parent) } != nil
    }

    // MARK: Moving bookmarks

    /// Puts a bookmark into a folder (empty: Favourites), before another one of that folder or
    /// at its end.
    @discardableResult
    public func moveBookmark(_ bookmark: Bookmark, toFolder folder: String, before: Int64? = nil) -> Bool {
        changeBookmarks { try $0.moveBookmark(id: bookmark.id, toFolder: folder, before: before) } != nil
    }

    /// A list's `onMove`: `list` is the folder's bookmarks as shown.
    public func reorderBookmarks(_ list: [Bookmark], source: IndexSet, destination: Int, in folder: String) {
        let target = BookmarkOrdering.target(ids: list.map(\.id), source: source, destination: destination)
        guard !target.moved.isEmpty else { return }
        _ = changeBookmarks { profile in
            for id in target.moved {
                try profile.moveBookmark(id: id, toFolder: folder, before: target.before)
            }
        }
    }

    /// What dropping bookmarks and folders on a folder (or, with `before`, on a bookmark of it)
    /// does. Returns whether anything moved.
    @discardableResult
    public func handleDrop(_ drops: [BookmarkDrag], into folder: String, before: Int64? = nil) -> Bool {
        var moved = false
        for drop in drops {
            switch drop.kind {
            case .bookmark:
                guard drop.bookmarkID != before, let bookmark = bookmarks.first(where: { $0.id == drop.bookmarkID })
                else { continue }
                moved = moveBookmark(bookmark, toFolder: folder, before: before) || moved
            case .folder:
                moved = moveBookmarkFolder(drop.folderPath, into: folder) || moved
            }
        }
        return moved
    }

    // MARK: Opening

    /// Opens addresses in new tabs and shows the first one (Safari's "Open in New Tabs").
    public func openAllInTabs(_ bookmarks: [Bookmark]) {
        let urls = bookmarks.compactMap { URL(string: $0.url) }
        guard !urls.isEmpty else { return }
        var first: UUID?
        for url in urls {
            newTab(url: url)
            if first == nil { first = selectedTabID }
        }
        if let first { select(first) }
    }

    // MARK: Import and export

    /// Every bookmark as a Netscape bookmarks file.
    public func exportBookmarksHTML() -> String? {
        guard let profile else { return nil }
        do {
            return try profile.exportBookmarksHTML()
        } catch {
            errorMessage = error.localizedDescription
            return nil
        }
    }

    /// Imports the text of a bookmarks file; nil (with `errorMessage`) when it is not one.
    public func importBookmarks(text: String) -> BookmarkImportResult? {
        changeBookmarks { try $0.importBookmarks(text: text) }
    }

    // MARK: History

    /// Reads the History list again, filtered by `query`.
    public func loadHistory(query: String) {
        guard let profile else { return }
        historyQuery = query
        do {
            historyEntries = try profile.historyByDay(query: query)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func changeHistory(_ change: (AxionProfile) throws -> Void) {
        guard let profile else { return }
        do {
            try change(profile)
            history = try profile.recentHistory(limit: 50)
            historyEntries = try profile.historyByDay(query: historyQuery)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// Removes a page from the history (all its visits, on every day).
    public func deleteHistory(_ item: HistoryItem) {
        changeHistory { try $0.deleteHistory(url: item.url) }
    }

    /// Removes every page of the item's site from the history.
    public func deleteHistory(site host: String) {
        changeHistory { _ = try $0.deleteHistory(site: host) }
    }

    /// Clears the history of a range ("Clear History" in Safari's choices).
    public func clearHistory(_ range: HistoryRange) {
        changeHistory { try $0.clearHistory(since: range.start()) }
    }
}
