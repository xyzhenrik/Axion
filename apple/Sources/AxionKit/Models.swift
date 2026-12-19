import Foundation

/// A failed call into the Rust core (the message of `FfiError`).
public struct CoreError: Error, LocalizedError, Equatable, Sendable {
    public let message: String

    public init(message: String) {
        self.message = message
    }

    public var errorDescription: String? { message }
}

/// A bookmark.
public struct Bookmark: Identifiable, Hashable, Sendable {
    public let id: Int64
    public let url: String
    public let title: String
    /// "Dev / Rust"; empty for the top level.
    public let folderPath: String

    public init(id: Int64, url: String, title: String, folderPath: String) {
        self.id = id
        self.url = url
        self.title = title
        self.folderPath = folderPath
    }

    /// The title, or the address when the page had none.
    public var displayTitle: String { title.isEmpty ? url : title }
}

/// A visited page.
public struct HistoryItem: Identifiable, Hashable, Sendable {
    public let url: String
    public let title: String
    public let visitCount: Int
    public let lastVisit: Date

    public init(url: String, title: String, visitCount: Int, lastVisit: Date) {
        self.url = url
        self.title = title
        self.visitCount = visitCount
        self.lastVisit = lastVisit
    }

    public var id: String { url }
    public var displayTitle: String { title.isEmpty ? url : title }
}

/// Where a "search everything" hit comes from.
public enum HitKind: String, Hashable, Sendable {
    case tab, bookmark, history, readingList, download, playlist, setting, command
}

/// A match of "search everything".
public struct SearchResult: Identifiable, Hashable, Sendable {
    public let kind: HitKind
    public let title: String
    public let url: String
    /// More text to show (a bookmark's folder).
    public let detail: String
    public let score: Float

    public init(kind: HitKind, title: String, url: String, detail: String, score: Float) {
        self.kind = kind
        self.title = title
        self.url = url
        self.detail = detail
        self.score = score
    }

    public var id: String { "\(kind.rawValue)|\(url)" }
    public var displayTitle: String { title.isEmpty ? url : title }
}

/// A language the interface is translated into.
public struct InterfaceLanguage: Identifiable, Hashable, Sendable {
    /// The tag (`de`, `pt-BR`).
    public let code: String
    public let nativeName: String

    public init(code: String, nativeName: String) {
        self.code = code
        self.nativeName = nativeName
    }

    public var id: String { code }
}

/// Where a download of the downloads list is. `running` and `paused` are not over yet; the
/// raw values are the core's `downloads.state` texts.
public enum DownloadState: String, Hashable, Sendable {
    case running, paused, complete, cancelled, failed

    /// The download is over (it can only be removed, or retried when it did not complete).
    public var isEnded: Bool { self == .complete || self == .cancelled || self == .failed }

    /// Still being worked on or waiting to be resumed.
    public var isActive: Bool { !isEnded }
}

/// An entry of the downloads list: a download that is running, paused or has ended.
public struct DownloadItem: Identifiable, Hashable, Sendable {
    public let id: Int64
    public let url: String
    /// Where the file is saved (empty when nothing was saved).
    public let path: String
    public let fileName: String
    public let mimeType: String
    /// Bytes: the size of the file, or while it is not over what the server announced (0:
    /// unknown).
    public let size: Int64
    public let state: DownloadState
    /// When it ended; while it is not over, when it started.
    public let finished: Date
    /// Why it failed, or a remark on the result; empty for none.
    public let note: String
    /// Bytes received so far.
    public let received: Int64
    /// When it started (the Unix epoch when unknown).
    public let started: Date
    /// The file with the resume data of a paused download (empty: none).
    public let resumePath: String

    public init(
        id: Int64, url: String, path: String, fileName: String, mimeType: String, size: Int64,
        state: DownloadState, finished: Date, note: String, received: Int64 = 0,
        started: Date = Date(timeIntervalSince1970: 0), resumePath: String = ""
    ) {
        self.id = id
        self.url = url
        self.path = path
        self.fileName = fileName
        self.mimeType = mimeType
        self.size = size
        self.state = state
        self.finished = finished
        self.note = note
        self.received = received
        self.started = started
        self.resumePath = resumePath
    }

    /// The file name, or the address when the download had none.
    public var displayName: String { fileName.isEmpty ? url : fileName }

    /// The saved file (nil when nothing was saved).
    public var fileURL: URL? { path.isEmpty ? nil : URL(fileURLWithPath: path) }

    /// The site it came from: a `blob:` address names its page's site (`blob:https://site/id`),
    /// a `data:` address has none (empty).
    public var sourceHost: String {
        if url.lowercased().hasPrefix("blob:") {
            return URL(string: String(url.dropFirst(5)))?.host ?? ""
        }
        return URL(string: url)?.host ?? ""
    }

    /// 0...1 while the total is known, else nil.
    public var fraction: Double? {
        guard size > 0 else { return nil }
        return min(max(Double(received) / Double(size), 0), 1)
    }
}

/// A video saved in the Playlist.
public struct PlaylistItem: Identifiable, Hashable, Sendable {
    public let id: Int64
    /// The list it belongs to (the Playlist page's title).
    public let list: String
    public let title: String
    /// The page the video was on.
    public let pageURL: String
    /// A plain file's address when the page showed one.
    public let mediaURL: String?
    /// Seconds, 0 while unknown.
    public let duration: TimeInterval
    public let addedAt: Date
    /// Where playback stopped (seconds).
    public let position: TimeInterval
    public let watched: Bool
    /// The core's download state of the video (`none`, `downloading`, `done`, `failed`, ...).
    public let downloadState: String
    /// Path of the thumbnail file the core keeps, empty for none.
    public let thumbnailPath: String
    /// When playback last started, nil if never.
    public let playedAt: Date?
    /// The downloaded file (state `done`), empty otherwise.
    public let downloadPath: String
    /// The downloaded file's size in bytes.
    public let downloadSize: Int64
    /// Why a download failed or is not possible, for people.
    public let downloadNote: String

    public init(
        id: Int64, list: String, title: String, pageURL: String, mediaURL: String?, duration: TimeInterval,
        addedAt: Date, position: TimeInterval, watched: Bool, downloadState: String,
        thumbnailPath: String = "", playedAt: Date? = nil, downloadPath: String = "", downloadSize: Int64 = 0,
        downloadNote: String = ""
    ) {
        self.downloadPath = downloadPath
        self.downloadSize = downloadSize
        self.downloadNote = downloadNote
        self.thumbnailPath = thumbnailPath
        self.playedAt = playedAt
        self.id = id
        self.list = list
        self.title = title
        self.pageURL = pageURL
        self.mediaURL = mediaURL
        self.duration = duration
        self.addedAt = addedAt
        self.position = position
        self.watched = watched
        self.downloadState = downloadState
    }

    /// The title, or the page address when the video had none.
    public var displayTitle: String { title.isEmpty ? pageURL : title }
}

/// A page saved to the Reading List.
public struct ReadingListItem: Identifiable, Hashable, Sendable {
    public let id: Int64
    /// The saved (normalised) address.
    public let url: String
    /// Empty when the page was saved without one.
    public let title: String
    public let addedAt: Date
    /// When it was read; nil while unread.
    public let readAt: Date?
    /// A line of the article, when one was saved.
    public let preview: String?

    public init(id: Int64, url: String, title: String, addedAt: Date, readAt: Date?, preview: String?) {
        self.id = id
        self.url = url
        self.title = title
        self.addedAt = addedAt
        self.readAt = readAt
        self.preview = preview
    }

    public var isRead: Bool { readAt != nil }

    /// The address's host without "www." ("en.wikipedia.org"), or the address itself.
    public var host: String {
        guard let host = URL(string: url)?.host, !host.isEmpty else { return url }
        return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    }

    /// The title, or the host when the page was saved without one.
    public var displayTitle: String { title.isEmpty ? host : title }
}
