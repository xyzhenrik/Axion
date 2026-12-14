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

    /// Removes a download from the list (not its file; an unknown id is not an error).
    public func removeDownload(id: Int64) throws {
        try core { try profile.removeDownload(id: id) }
    }

    /// Empties the download list (the files stay).
    public func clearDownloads() throws {
        try core { try profile.clearDownloads() }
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

    private static func downloadItem(_ record: DownloadRecord) -> DownloadItem {
        DownloadItem(
            id: record.id, url: record.url, path: record.path, fileName: record.fileName,
            mimeType: record.mimeType, size: record.size,
            state: DownloadState(rawValue: record.state) ?? .failed,
            finished: Date(timeIntervalSince1970: TimeInterval(record.finished)), note: record.note)
    }

    private static func playlistItem(_ record: PlaylistRecord) -> PlaylistItem {
        PlaylistItem(
            id: record.id, list: record.list, title: record.title, pageURL: record.pageUrl,
            mediaURL: record.mediaUrl, duration: record.duration,
            addedAt: Date(timeIntervalSince1970: TimeInterval(record.addedAt)), position: record.position,
            watched: record.watched, downloadState: record.downloadState)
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
