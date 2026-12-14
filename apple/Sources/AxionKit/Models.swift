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
