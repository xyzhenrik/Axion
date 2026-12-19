import AxionFFI
import Foundation

/// Runs a core call and turns its `FfiError` into a `CoreError`.
func core<T>(_ body: () throws -> T) throws -> T {
    do {
        return try body()
    } catch let error as CoreError {
        throw error
    } catch {
        throw CoreError(message: String(describing: error))
    }
}

/// An opened profile: its bookmarks and history, searchable. Wraps the core's `Profile` so
/// that the views never see generated FFI types.
///
/// The core object is thread-safe (Rust `Mutex` inside), so this wrapper is `Sendable`.
public final class AxionProfile: @unchecked Sendable {
    /// The core object (internal: the session wrappers in SessionModels.swift use it).
    let profile: Profile
    public let profileDirectory: URL
    public let configDirectory: URL

    /// Opens (creating it if needed) `axion.sqlite` in `profileDirectory` and reads
    /// `configDirectory/config.toml` (missing file: the defaults).
    public init(profileDirectory: URL, configDirectory: URL) throws {
        let files = FileManager.default
        try files.createDirectory(at: profileDirectory, withIntermediateDirectories: true)
        try files.createDirectory(at: configDirectory, withIntermediateDirectories: true)
        self.profileDirectory = profileDirectory
        self.configDirectory = configDirectory
        profile = try core {
            try Profile.open(profileDir: profileDirectory.path, configDir: configDirectory.path)
        }
    }

    /// Reads `config.toml` again (after Settings saved a change; the search limits come from it).
    public func reloadConfig() throws {
        try core { try profile.reloadConfig() }
    }

    /// All bookmarks, in their order.
    public func bookmarks() throws -> [Bookmark] {
        try core { try profile.bookmarks() }.map {
            Bookmark(id: $0.id, url: $0.url, title: $0.title, folderPath: $0.folderPath)
        }
    }

    /// Adds a bookmark and returns its id.
    @discardableResult
    public func addBookmark(url: String, title: String) throws -> Int64 {
        try core { try profile.addBookmark(url: url, title: title) }
    }

    /// Removes a bookmark (an unknown id is not an error).
    public func removeBookmark(id: Int64) throws {
        try core { try profile.removeBookmark(id: id) }
    }

    /// Records a visit (internal pages are ignored by the core).
    public func recordVisit(url: String, title: String) throws {
        try core { try profile.recordVisit(url: url, title: title) }
    }

    /// The most recently visited pages, newest first.
    public func recentHistory(limit: Int = 50) throws -> [HistoryItem] {
        try core { try profile.recentHistory(limit: UInt32(clamping: limit)) }.map(Self.historyItem)
    }

    /// History matching `query` (title or address), best first.
    public func searchHistory(_ query: String, limit: Int = 50) throws -> [HistoryItem] {
        try core { try profile.searchHistory(query: query, limit: UInt32(clamping: limit)) }
            .map(Self.historyItem)
    }

    /// Ranked hits over bookmarks and history (the desktop's "search everything" index).
    public func searchEverything(_ query: String) throws -> [SearchResult] {
        try core { try profile.searchEverything(query: query) }.map {
            SearchResult(
                kind: Self.kind($0.source), title: $0.title, url: $0.url, detail: $0.detail,
                score: $0.score)
        }
    }

    // MARK: Downloads

    /// The download list, newest first.
    public func downloads(limit: Int = 200) throws -> [DownloadItem] {
        try core { try profile.downloads(limit: UInt32(clamping: limit)) }.map(Self.downloadItem)
    }

    /// Adds an ended download to the list (finished now) and returns its id.
    @discardableResult
    public func addDownload(
        url: String, path: String, fileName: String, mimeType: String, size: Int64,
        state: DownloadState = .complete
    ) throws -> Int64 {
        try core {
            try profile.addDownload(
                url: url, path: path, fileName: fileName, mimeType: mimeType, size: size,
                state: state.rawValue)
        }
    }

    /// Lists a download that has just started (state running) and returns its id. `size` is the
    /// size the server announced, 0 when unknown.
    @discardableResult
    public func beginDownload(
        url: String, path: String, fileName: String, mimeType: String, size: Int64
    ) throws -> Int64 {
        try core {
            try profile.beginDownload(
                url: url, path: path, fileName: fileName, mimeType: mimeType, size: size)
        }
    }

    /// Writes a download's progress and state; ending it (complete, cancelled, failed) stamps the
    /// finish time. An unknown id is not an error.
    public func updateDownload(_ item: DownloadItem) throws {
        try core {
            try profile.updateDownload(
                id: item.id, path: item.path, fileName: item.fileName, mimeType: item.mimeType,
                size: item.size, received: item.received, state: item.state.rawValue,
                resumePath: item.resumePath, note: item.note)
        }
    }

    /// Removes a download from the list (not its file; an unknown id is not an error).
    public func removeDownload(id: Int64) throws {
        try core { try profile.removeDownload(id: id) }
    }

    /// Empties the download list of its ended entries (the files stay; downloads that are
    /// running or paused stay listed).
    public func clearDownloads() throws {
        try core { try profile.clearDownloads() }
    }

    /// Removes the download list entries finished at or after `since` (unix seconds; 0 removes
    /// all of them; the files stay).
    public func clearDownloads(since: Int64) throws {
        try core { try profile.clearDownloadsSince(since: since) }
    }

    // MARK: Recent searches

    /// What was searched for ("Recent Searches"), newest first; empty while
    /// `address.recent_searches` is off.
    public func recentSearches(limit: Int = 25) throws -> [String] {
        try core { try profile.recentSearches(limit: UInt32(clamping: limit)) }
    }

    /// Remembers a search (a repeat moves to the top; the core caps the list and does nothing
    /// while `address.recent_searches` is off).
    public func addRecentSearch(_ query: String) throws {
        try core { try profile.addRecentSearch(query: query) }
    }

    /// Forgets one search.
    public func removeRecentSearch(_ query: String) throws {
        try core { try profile.removeRecentSearch(query: query) }
    }

    /// Forgets every search ("Clear All").
    public func clearRecentSearches() throws {
        try core { try profile.clearRecentSearches() }
    }

    // MARK: Playlist

    /// The Playlist's videos, each list in its order (newest first).
    public func playlist(limit: Int = 500) throws -> [PlaylistItem] {
        try core { try profile.playlistItems(limit: UInt32(clamping: limit)) }.map(Self.playlistItem)
    }

    /// Saves a video in the Playlist and returns its id (a video already in the list keeps its
    /// entry).
    @discardableResult
    public func addPlaylistItem(
        title: String, pageURL: String, mediaURL: String? = nil, duration: TimeInterval = 0
    ) throws -> Int64 {
        try core {
            try profile.addPlaylistItem(
                title: title, pageUrl: pageURL, mediaUrl: mediaURL, duration: duration)
        }
    }

    /// Removes a video from the Playlist (an unknown id is not an error).
    public func removePlaylistItem(id: Int64) throws {
        try core { try profile.removePlaylistItem(id: id) }
    }

    /// Records where playback of a video stopped and whether it was watched to the end.
    public func setPlaylistProgress(id: Int64, position: TimeInterval, watched: Bool) throws {
        try core { try profile.setPlaylistProgress(id: id, position: position, watched: watched) }
    }

    /// Keeps `image` (an encoded picture) as an item's thumbnail: the core scales it to
    /// `playlist.thumbnail_max_px` and stores it as the desktop does. Throws for a picture that
    /// cannot be read.
    public func setPlaylistThumbnail(id: Int64, image: Data) throws {
        try core { try profile.setPlaylistThumbnail(id: id, image: image) }
    }

    /// Records that playback of a video started now (it is the one to continue watching).
    public func markPlaylistPlayed(id: Int64) throws {
        try core { try profile.markPlaylistPlayed(id: id) }
    }

    /// Makes `ids` the order of the Playlist's videos (the first comes first).
    public func setPlaylistOrder(_ ids: [Int64]) throws {
        try core { try profile.setPlaylistOrder(ids: ids) }
    }

    // MARK: Reading List

    /// The Reading List, newest first (only the unread with `unreadOnly`).
    public func readingList(limit: Int = 500, unreadOnly: Bool = false) throws -> [ReadingListItem] {
        try core { try profile.readingList(limit: UInt32(clamping: limit), unreadOnly: unreadOnly) }
            .map(Self.readingListItem)
    }

    /// Saves a page to the Reading List and returns its id. A page already on it (same address,
    /// normalised by the core) keeps its entry and comes to the top as unread. Only http(s)
    /// pages can be saved; anything else throws.
    @discardableResult
    public func addReadingListItem(url: String, title: String) throws -> Int64 {
        try core { try profile.addReadingListItem(url: url, title: title) }
    }

    /// Marks a page read or unread again (an unknown id is not an error).
    public func markReadingRead(id: Int64, read: Bool) throws {
        try core { try profile.markReadingRead(id: id, read: read) }
    }

    /// Removes a page from the Reading List (an unknown id is not an error).
    public func removeReadingListItem(id: Int64) throws {
        try core { try profile.removeReadingListItem(id: id) }
    }

    /// Removes every page that was read; returns how many.
    @discardableResult
    public func clearReadReadingList() throws -> Int {
        try Int(core { try profile.clearReadReadingList() })
    }

    private static func readingListItem(_ record: ReadingListRecord) -> ReadingListItem {
        ReadingListItem(
            id: record.id, url: record.url, title: record.title,
            addedAt: Date(timeIntervalSince1970: TimeInterval(record.addedAt)),
            readAt: record.readAt.map { Date(timeIntervalSince1970: TimeInterval($0)) },
            preview: record.preview)
    }

    private static func downloadItem(_ record: DownloadRecord) -> DownloadItem {
        DownloadItem(
            id: record.id, url: record.url, path: record.path, fileName: record.fileName,
            mimeType: record.mimeType, size: record.size,
            state: DownloadState(rawValue: record.state) ?? .failed,
            finished: Date(timeIntervalSince1970: TimeInterval(record.finished)), note: record.note,
            received: record.received, started: Date(timeIntervalSince1970: TimeInterval(record.started)),
            resumePath: record.resumePath)
    }

    private static func playlistItem(_ record: PlaylistRecord) -> PlaylistItem {
        PlaylistItem(
            id: record.id, list: record.list, title: record.title, pageURL: record.pageUrl,
            mediaURL: record.mediaUrl, duration: record.duration,
            addedAt: Date(timeIntervalSince1970: TimeInterval(record.addedAt)), position: record.position,
            watched: record.watched, downloadState: record.downloadState, thumbnailPath: record.thumbnail,
            playedAt: record.playedAt > 0 ? Date(timeIntervalSince1970: TimeInterval(record.playedAt)) : nil,
            downloadPath: record.downloadPath, downloadSize: record.downloadSize, downloadNote: record.downloadNote)
    }

    private static func historyItem(_ record: HistoryRecord) -> HistoryItem {
        HistoryItem(
            url: record.url, title: record.title, visitCount: Int(record.visitCount),
            lastVisit: Date(timeIntervalSince1970: TimeInterval(record.lastVisit)))
    }

    private static func kind(_ source: HitSource) -> HitKind {
        switch source {
        case .tab: return .tab
        case .bookmark: return .bookmark
        case .history: return .history
        case .readingList: return .readingList
        case .download: return .download
        case .playlist: return .playlist
        case .setting: return .setting
        case .command: return .command
        }
    }
}

/// Process-wide core data that needs no profile.
public enum AxionCore {
    /// The settings schema as JSON (every key with kind, default and English label).
    public static func configSchemaJSON() -> String {
        AxionFFI.configSchemaJson()
    }

    /// The languages the interface is translated into.
    public static func languages() -> [InterfaceLanguage] {
        AxionFFI.languages().map { InterfaceLanguage(code: $0.code, nativeName: $0.nativeName) }
    }

    /// The translation of the English `text` into `language` (`text` itself when there is none).
    public static func translate(_ text: String, language: String) -> String {
        AxionFFI.tr(language: language, key: text)
    }
}
