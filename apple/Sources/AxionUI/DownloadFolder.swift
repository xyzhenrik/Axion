import Foundation
import Observation

// iOS and iPadOS: downloads go to a folder in the Files app that the user grants once (Safari's
// "Downloads" folder), not to a place asked for each file. The grant is a security-scoped
// bookmark kept in the profile. WebKit writes the file to a staging folder; when it is complete,
// `DownloadFolderGrant.deliver` moves it into the granted folder. A bookmark that went stale, or a
// folder that cannot be opened, gives up the grant: the file stays in Axion's own
// `Documents/Downloads` (which the Files app shows too) and the next download asks again.

/// Where the bookmark of the granted folder is kept.
public protocol DownloadFolderBookmarkStore: AnyObject {
    func load() -> Data?
    /// Saves the bookmark; nil forgets it.
    func save(_ data: Data?)
}

/// A bookmark resolved to the folder it names.
public struct ResolvedFolder: Equatable, Sendable {
    public let url: URL
    /// The system says the bookmark must be made again (the folder moved or was recreated).
    public let isStale: Bool

    public init(url: URL, isStale: Bool) {
        self.url = url
        self.isStale = isStale
    }
}

/// The system's part: making and resolving bookmarks and opening a folder's scope (a fake in tests).
public protocol DownloadFolderAccessing {
    func bookmark(for folder: URL) throws -> Data
    func resolve(_ bookmark: Data) throws -> ResolvedFolder
    /// Starts access to the folder; false when it is not allowed. Every `true` is paired with `stopAccess`.
    func startAccess(_ folder: URL) -> Bool
    func stopAccess(_ folder: URL)
}

/// The bookmark in a file of the profile.
public final class FileDownloadFolderBookmarkStore: DownloadFolderBookmarkStore {
    private let file: URL

    public init(file: URL) {
        self.file = file
    }

    /// `<profile>/downloads/folder.bookmark`.
    public convenience init(profileDirectory: URL) {
        self.init(file: profileDirectory.appendingPathComponent("downloads/folder.bookmark"))
    }

    public func load() -> Data? {
        try? Data(contentsOf: file)
    }

    public func save(_ data: Data?) {
        guard let data else {
            try? FileManager.default.removeItem(at: file)
            return
        }
        try? FileManager.default.createDirectory(
            at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: file, options: .atomic)
    }
}

/// Security-scoped bookmarks of the system.
public struct SecurityScopedFolderAccess: DownloadFolderAccessing {
    public init() {}

    #if os(macOS)
        private static let createOptions: URL.BookmarkCreationOptions = [.withSecurityScope]
        private static let resolveOptions: URL.BookmarkResolutionOptions = [.withSecurityScope]
    #else
        private static let createOptions: URL.BookmarkCreationOptions = []
        private static let resolveOptions: URL.BookmarkResolutionOptions = []
    #endif

    public func bookmark(for folder: URL) throws -> Data {
        try folder.bookmarkData(options: Self.createOptions, includingResourceValuesForKeys: nil, relativeTo: nil)
    }

    public func resolve(_ bookmark: Data) throws -> ResolvedFolder {
        var stale = false
        let url = try URL(
            resolvingBookmarkData: bookmark, options: Self.resolveOptions, relativeTo: nil,
            bookmarkDataIsStale: &stale)
        return ResolvedFolder(url: url, isStale: stale)
    }

    public func startAccess(_ folder: URL) -> Bool {
        folder.startAccessingSecurityScopedResource()
    }

    public func stopAccess(_ folder: URL) {
        folder.stopAccessingSecurityScopedResource()
    }
}

/// Where a finished download ended up.
public enum DownloadDelivery: Equatable, Sendable {
    /// In the granted folder.
    case inFolder(URL)
    /// In Axion's own downloads folder (no usable grant).
    case keptLocal(URL)

    public var url: URL {
        switch self {
        case .inFolder(let url), .keptLocal(let url): return url
        }
    }
}

/// The granted download folder of iOS and iPadOS: asks for it once, remembers it as a bookmark,
/// moves finished downloads into it, and gives it up when it can no longer be used.
@MainActor
@Observable
public final class DownloadFolderGrant {
    /// The granted folder's name for Settings; nil without a grant.
    public private(set) var folderName: String?

    /// Shows the system's folder picker and calls back with the chosen folder (nil: cancelled).
    /// The app sets it; without it a grant can never be asked for.
    @ObservationIgnored public var presentPicker: ((@escaping @MainActor (URL?) -> Void) -> Void)?

    @ObservationIgnored private let bookmarks: any DownloadFolderBookmarkStore
    @ObservationIgnored private let access: any DownloadFolderAccessing
    @ObservationIgnored private let files: FileManager
    @ObservationIgnored private var cachedFolder: URL?
    /// Callers waiting for the picker that is up.
    @ObservationIgnored private var waiting: [@MainActor (Bool) -> Void] = []

    public init(
        bookmarks: any DownloadFolderBookmarkStore, access: any DownloadFolderAccessing,
        fileManager: FileManager = FileManager.default
    ) {
        self.bookmarks = bookmarks
        self.access = access
        self.files = fileManager
        _ = resolveFolder()
    }

    /// The grant of the app: the bookmark in the profile, the system's scoped access.
    public static func standard(profileDirectory: URL) -> DownloadFolderGrant {
        DownloadFolderGrant(
            bookmarks: FileDownloadFolderBookmarkStore(profileDirectory: profileDirectory),
            access: SecurityScopedFolderAccess())
    }

    /// Whether a folder is granted and usable.
    public var hasFolder: Bool { cachedFolder != nil }

    /// The granted folder, to start the picker near it (Change...).
    public var folderURL: URL? { cachedFolder }

    /// Reads the bookmark. A stale or unreadable one is given up (the next download asks again).
    @discardableResult
    func resolveFolder() -> URL? {
        guard let data = bookmarks.load() else {
            setFolder(nil)
            return nil
        }
        guard let resolved = try? access.resolve(data), !resolved.isStale else {
            giveUp()
            return nil
        }
        setFolder(resolved.url)
        return resolved.url
    }

    /// Forgets the grant.
    public func giveUp() {
        bookmarks.save(nil)
        setFolder(nil)
    }

    private func setFolder(_ url: URL?) {
        cachedFolder = url
        let name = url?.lastPathComponent
        if folderName != name { folderName = name }
    }

    /// Makes sure a folder is granted before a download starts: a usable grant answers at once,
    /// else the picker is shown. `completion(false)`: no folder (cancelled, or no picker), so the
    /// download stays in Axion's own folder.
    public func ensureFolder(completion: @escaping @MainActor (Bool) -> Void) {
        if resolveFolder() != nil {
            completion(true)
            return
        }
        chooseFolder(completion: completion)
    }

    /// Shows the picker whatever the state is (Settings > Change...). A cancelled picker keeps the
    /// grant there was.
    public func chooseFolder(completion: @escaping @MainActor (Bool) -> Void) {
        waiting.append(completion)
        // The picker is up already: this caller gets its answer too.
        guard waiting.count == 1 else { return }
        guard let presentPicker else {
            finishRequest(false)
            return
        }
        presentPicker { [weak self] url in
            guard let self else { return }
            var granted = false
            if let url { granted = self.grant(url) }
            self.finishRequest(granted)
        }
    }

    private func finishRequest(_ granted: Bool) {
        let callbacks = waiting
        waiting = []
        for callback in callbacks { callback(granted) }
    }

    /// Takes the folder the picker returned: a bookmark of it is kept. False when none could be made.
    @discardableResult
    public func grant(_ folder: URL) -> Bool {
        let opened = access.startAccess(folder)
        defer { if opened { access.stopAccess(folder) } }
        guard let data = try? access.bookmark(for: folder) else { return false }
        bookmarks.save(data)
        setFolder(folder)
        return true
    }

    /// Runs `body` with the granted folder's scope open (reading a delivered file needs it).
    public func withAccess<T>(_ body: () -> T) -> T {
        guard let folder = cachedFolder, access.startAccess(folder) else { return body() }
        defer { access.stopAccess(folder) }
        return body()
    }

    /// Moves a finished download into the granted folder under a name that is free there. With no
    /// usable grant, or when the folder cannot be written, the grant is given up and the file goes
    /// to `fallbackDirectory` (no move when it is there already).
    public func deliver(_ file: URL, fallbackDirectory: URL) -> DownloadDelivery {
        if let folder = resolveFolder() {
            if access.startAccess(folder) {
                defer { access.stopAccess(folder) }
                let target = freeName(for: file, in: folder)
                do {
                    try files.moveItem(at: file, to: target)
                    return .inFolder(target)
                } catch {
                    // The folder cannot be written: ask again next time.
                    giveUp()
                }
            } else {
                giveUp()
            }
        }
        return .keptLocal(keepLocal(file, in: fallbackDirectory))
    }

    private func keepLocal(_ file: URL, in directory: URL) -> URL {
        guard file.deletingLastPathComponent().standardizedFileURL != directory.standardizedFileURL else {
            return file
        }
        try? files.createDirectory(at: directory, withIntermediateDirectories: true)
        let target = freeName(for: file, in: directory)
        do {
            try files.moveItem(at: file, to: target)
            return target
        } catch {
            return file
        }
    }

    private func freeName(for file: URL, in directory: URL) -> URL {
        let name = DownloadNames.unique(DownloadNames.sanitized(file.lastPathComponent)) {
            files.fileExists(atPath: directory.appendingPathComponent($0).path)
        }
        return directory.appendingPathComponent(name)
    }
}
