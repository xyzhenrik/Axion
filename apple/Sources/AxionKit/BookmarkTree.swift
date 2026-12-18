import Foundation

/// Folder paths as the core stores them: "Dev / Rust" (parts joined with " / "); the empty path
/// is the top level, which the Apple apps call "Favourites" (the desktop's bookmarks bar). The
/// start page shows the Favourites.
public enum BookmarkPath {
    public static let separator = " / "

    /// The parts of a path, outermost first ("Dev / Rust" is `["Dev", "Rust"]`).
    public static func parts(_ path: String) -> [String] {
        path.components(separatedBy: separator).filter { !$0.isEmpty }
    }

    /// The folder's own name (the last part; empty for the top level).
    public static func name(_ path: String) -> String {
        parts(path).last ?? ""
    }

    /// The folder it is in ("Dev" for "Dev / Rust"; empty at the top level).
    public static func parent(_ path: String) -> String {
        parts(path).dropLast().joined(separator: separator)
    }

    /// `name` inside `parent` (just the name for the top level).
    public static func child(_ parent: String, _ name: String) -> String {
        parent.isEmpty ? name : parent + separator + name
    }

    /// How deep a folder is (the top level is 0, "Dev" is 1, "Dev / Rust" is 2).
    public static func depth(_ path: String) -> Int {
        parts(path).count
    }

    /// `path` is `ancestor` or lies below it ("Dev / Rust" is inside "Dev"; "Devices" is not).
    /// Everything is inside the top level.
    public static func isInside(_ path: String, _ ancestor: String) -> Bool {
        if ancestor.isEmpty { return true }
        return path == ancestor || path.hasPrefix(ancestor + separator)
    }
}

/// A folder of the bookmarks, for lists and pickers.
public struct BookmarkFolder: Identifiable, Hashable, Sendable {
    /// "Dev / Rust".
    public let path: String
    public var id: String { path }
    public var name: String { BookmarkPath.name(path) }
    /// 1 for a folder at the top level.
    public var depth: Int { BookmarkPath.depth(path) }

    public init(path: String) {
        self.path = path
    }
}

/// The bookmarks arranged in their folders: the folder tree, the bookmarks of each folder in
/// their order, the questions the screens ask (what is in this folder, where may this go). Pure
/// data, no I/O: `AxionProfile` and the core do the changes.
public struct BookmarkTree: Sendable, Equatable {
    /// Every folder, parents included, in display order (depth first, names sorted).
    public let folders: [BookmarkFolder]
    /// Every bookmark, in the core's order.
    public let bookmarks: [Bookmark]

    /// `folderPaths` are the core's folders; the folders and parents the bookmarks name are
    /// added, so the tree is complete even when the list is not.
    public init(folderPaths: [String], bookmarks: [Bookmark]) {
        var all = Set<String>()
        for path in folderPaths + bookmarks.map(\.folderPath) {
            var built = ""
            for part in BookmarkPath.parts(path) {
                built = BookmarkPath.child(built, part)
                all.insert(built)
            }
        }
        self.folders = all.sorted(by: Self.displayOrder).map(BookmarkFolder.init(path:))
        self.bookmarks = bookmarks
    }

    /// Part by part, ignoring case, so a folder comes right before its subfolders.
    private static func displayOrder(_ a: String, _ b: String) -> Bool {
        let left = BookmarkPath.parts(a)
        let right = BookmarkPath.parts(b)
        for (l, r) in zip(left, right) {
            let order = l.localizedCaseInsensitiveCompare(r)
            if order != .orderedSame { return order == .orderedAscending }
            if l != r { return l < r }
        }
        return left.count < right.count
    }

    /// The folders directly inside `parent` (empty: the top level), sorted by name.
    public func subfolders(of parent: String) -> [BookmarkFolder] {
        folders.filter { BookmarkPath.parent($0.path) == parent }
    }

    /// The bookmarks directly in `folder` (empty: Favourites), in their order.
    public func bookmarks(in folder: String) -> [Bookmark] {
        bookmarks.filter { $0.folderPath == folder }
    }

    /// How many bookmarks are in `folder` and all its subfolders.
    public func bookmarkCount(in folder: String) -> Int {
        bookmarks.filter { BookmarkPath.isInside($0.folderPath, folder) }.count
    }

    /// What "Open All in Tabs" opens: the folder's bookmarks in their order, then those of its
    /// subfolders (each the same way). Only addresses that are web pages.
    public func openableBookmarks(in folder: String) -> [Bookmark] {
        var out = bookmarks(in: folder).filter(Self.isWebPage)
        for sub in subfolders(of: folder) {
            out += openableBookmarks(in: sub.path)
        }
        return out
    }

    private static func isWebPage(_ bookmark: Bookmark) -> Bool {
        let lower = bookmark.url.lowercased()
        return lower.hasPrefix("http://") || lower.hasPrefix("https://")
    }

    /// The folders a picker offers, in display order, without `excluded` and everything inside it
    /// (a folder cannot be moved into itself).
    public func options(excluding excluded: String? = nil) -> [BookmarkFolder] {
        guard let excluded, !excluded.isEmpty else { return folders }
        return folders.filter { !BookmarkPath.isInside($0.path, excluded) }
    }

    /// Whether the folder `path` may go into the folder `parent` (empty: the top level): not
    /// into itself or one of its own subfolders, and not where it already is.
    public func canMoveFolder(_ path: String, into parent: String) -> Bool {
        guard !path.isEmpty else { return false }
        if BookmarkPath.isInside(parent, path) { return false }
        return BookmarkPath.parent(path) != parent
    }

    /// The bookmarks whose title, address or folder has every word of `query` (any case), in
    /// their order. An empty query matches nothing.
    public func search(_ query: String) -> [Bookmark] {
        let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return [] }
        return bookmarks.filter { bookmark in
            let haystack = [bookmark.title, bookmark.url, bookmark.folderPath].joined(separator: "\n")
            return words.allSatisfy { haystack.range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
        }
    }
}

/// Where a drag-and-drop or an "edit mode" move puts bookmarks of one list.
public enum BookmarkOrdering {
    /// A SwiftUI `onMove(source, destination)` on the list `ids` (the bookmarks of one folder, in
    /// order) as the core wants it: the moved bookmarks (in list order) and the one they go in
    /// front of, nil for the end of the folder. The destination is an index into the list before
    /// the move; when the bookmark there is moved itself the next one that stays is meant.
    public static func target(ids: [Int64], source: IndexSet, destination: Int) -> (moved: [Int64], before: Int64?) {
        let moved = source.sorted().filter { ids.indices.contains($0) }.map { ids[$0] }
        let movedSet = Set(moved)
        var at = max(destination, 0)
        while at < ids.count, movedSet.contains(ids[at]) { at += 1 }
        return (moved, at < ids.count ? ids[at] : nil)
    }
}
