import AxionFFI
import Foundation

// Playlist downloads: the core's media downloader (`axion-mediadl`: plain files, HLS, DASH) with
// the app's network under it (`URLSessionMediaFetcher`). These are the plain Swift types of it;
// the views never see the generated ones.

/// One download's request: what to fetch and who to be while fetching it (the page's Referer,
/// the profile's cookies, the browser's user agent).
public struct MediaDownloadSpec: Equatable, Sendable {
    public var url: String
    /// `file`, `hls` or `dash`; empty: the core looks at the address.
    public var kind: String
    public var referer: String
    public var fallbackReferers: [String]
    public var userAgent: String
    public var acceptLanguage: String
    /// The profile's cookies; the core sends those a browser would send to each address.
    public var cookies: [HTTPCookie]
    /// Headers the page's own request for the video carried.
    public var headers: [(name: String, value: String)]
    public var directory: String
    /// The finished file's name without extension.
    public var name: String
    /// Names the work files: the same key continues an earlier try.
    public var key: String
    public var maxHeight: UInt32
    public var parallel: UInt32
    public var retries: UInt32
    public var retrySeconds: Float

    public static func == (a: MediaDownloadSpec, b: MediaDownloadSpec) -> Bool {
        a.url == b.url && a.kind == b.kind && a.referer == b.referer && a.fallbackReferers == b.fallbackReferers
            && a.userAgent == b.userAgent && a.acceptLanguage == b.acceptLanguage && a.cookies == b.cookies
            && a.headers.map { [$0.name, $0.value] } == b.headers.map { [$0.name, $0.value] }
            && a.directory == b.directory && a.name == b.name && a.key == b.key && a.maxHeight == b.maxHeight
            && a.parallel == b.parallel && a.retries == b.retries && a.retrySeconds == b.retrySeconds
    }

    /// The core's `SameSite` code of a cookie (0 unspecified, 1 none, 2 lax, 3 strict).
    /// `HTTPCookie` knows only `Lax` and `Strict`; a cookie with neither is "unspecified" (0),
    /// which the core treats as `Lax`.
    static func sameSiteCode(_ cookie: HTTPCookie) -> Int32 {
        if cookie.sameSitePolicy == HTTPCookieStringPolicy.sameSiteLax { return 2 }
        if cookie.sameSitePolicy == HTTPCookieStringPolicy.sameSiteStrict { return 3 }
        return 0
    }

    /// `cookie` as the core takes it: `HTTPCookie.domain` already has the leading dot of a domain
    /// cookie.
    static func coreCookie(_ cookie: HTTPCookie) -> MediaCookie {
        MediaCookie(
            name: cookie.name, value: cookie.value, domain: cookie.domain, path: cookie.path,
            secure: cookie.isSecure, sameSite: sameSiteCode(cookie))
    }

    /// The same request in the core's type.
    func coreJob() -> DownloadJob {
        DownloadJob(
            url: url, kind: kind, referer: referer, fallbackReferers: fallbackReferers, userAgent: userAgent,
            acceptLanguage: acceptLanguage, cookies: cookies.map(Self.coreCookie),
            headers: headers.map { HeaderPair(name: $0.name, value: $0.value) }, directory: directory,
            name: name, key: key, maxHeight: maxHeight, parallel: parallel, retries: retries,
            retrySeconds: retrySeconds)
    }

    init(_ job: DownloadJob) {
        url = job.url
        kind = job.kind
        referer = job.referer
        fallbackReferers = job.fallbackReferers
        userAgent = job.userAgent
        acceptLanguage = job.acceptLanguage
        cookies = []
        headers = job.headers.map { (name: $0.name, value: $0.value) }
        directory = job.directory
        name = job.name
        key = job.key
        maxHeight = job.maxHeight
        parallel = job.parallel
        retries = job.retries
        retrySeconds = job.retrySeconds
    }
}

/// What downloading a Playlist item would be.
public enum ItemDownloadPlan: Equatable, Sendable {
    /// Fetch this (the caller adds user agent, language and cookies).
    case start(MediaDownloadSpec)
    /// The file is on disk already.
    case done
    /// It cannot be downloaded; the text says why (the video stays online only).
    case unavailable(String)
}

/// How far a running download is.
public struct MediaDownloadProgress: Equatable, Sendable {
    public enum Phase: String, Sendable { case idle, preparing, downloading, merging }

    public var phase: Phase
    public var received: Int64
    /// The whole size in bytes, when the server said (plain files); 0 when not.
    public var total: Int64
    /// 0-1 when known.
    public var fraction: Double?

    public init(phase: Phase = .idle, received: Int64 = 0, total: Int64 = 0, fraction: Double? = nil) {
        self.phase = phase
        self.received = received
        self.total = total
        self.fraction = fraction
    }

    init(_ core: DownloadProgress) {
        self.init(
            phase: Phase(rawValue: core.phase) ?? .downloading, received: Int64(clamping: core.received),
            total: Int64(clamping: core.total), fraction: core.fraction.map { Double($0) })
    }
}

/// A finished download.
public struct MediaDownloadResult: Equatable, Sendable {
    public var path: String
    public var size: Int64
    /// What a person should know about the result (empty when nothing).
    public var note: String
}

/// A download that did not complete.
public enum MediaDownloadFailure: Error, Equatable, Sendable {
    case cancelled
    /// DRM: never works.
    case protected(String)
    /// A live stream has no end to download.
    case live(String)
    case failed(String)

    /// For people, in the UI language the core was told.
    public var message: String {
        switch self {
        case .cancelled: return ""
        case .protected(let text), .live(let text), .failed(let text): return text
        }
    }

    /// DRM and live streams can only be watched online.
    public var isOnlineOnly: Bool {
        switch self {
        case .protected, .live: return true
        default: return false
        }
    }
}

/// One download in the core. `run` blocks (call it off the main thread); `progress` and `cancel`
/// are safe from any thread.
public final class MediaDownloadTask: @unchecked Sendable {
    private let download: MediaDownload
    private let fetcher: URLSessionMediaFetcher

    public init(spec: MediaDownloadSpec, fetcher: URLSessionMediaFetcher = URLSessionMediaFetcher()) {
        self.fetcher = fetcher
        download = MediaDownload(job: spec.coreJob(), fetcher: fetcher)
    }

    public func run() throws -> MediaDownloadResult {
        do {
            let out = try download.run()
            return MediaDownloadResult(path: out.path, size: Int64(clamping: out.size), note: out.note)
        } catch let error as DownloadError {
            switch error {
            case .Cancelled: throw MediaDownloadFailure.cancelled
            case .Protected(let message): throw MediaDownloadFailure.protected(message)
            case .Live(let message): throw MediaDownloadFailure.live(message)
            case .Failed(let message): throw MediaDownloadFailure.failed(message)
            }
        }
    }

    /// Stops the download: the core ends it and the running requests are cancelled.
    public func cancel() {
        download.cancel()
        fetcher.cancelAll()
    }

    public var progress: MediaDownloadProgress { MediaDownloadProgress(download.progress()) }
}

// MARK: The profile's side

extension AxionProfile {
    /// What downloading the Playlist item would be (settings `media.download_*` applied).
    public func playlistDownloadPlan(id: Int64) throws -> ItemDownloadPlan {
        switch try core({ try profile.playlistDownloadPlan(id: id) }) {
        case .start(let job): return .start(MediaDownloadSpec(job))
        case .done: return .done
        case .unavailable(let note): return .unavailable(note)
        }
    }

    /// The folder Playlist downloads go to (`playlist.directory`, else `<profile>/playlist`).
    public func playlistDownloadDirectory() -> URL {
        URL(fileURLWithPath: profile.playlistDownloadDirectory(), isDirectory: true)
    }

    /// Records a download's state (`none`, `queued`, `downloading`, `merging`, `done`, `failed`,
    /// `streaming`), its file and size, and a note for people.
    public func setPlaylistDownload(id: Int64, state: String, path: String = "", size: Int64 = 0, note: String = "")
        throws
    {
        try core { try profile.setPlaylistDownload(id: id, state: state, path: path, size: size, note: note) }
    }

    /// Downloads that were running when the app ended are not running now: back to `none`.
    @discardableResult
    public func resetInterruptedPlaylistDownloads() throws -> Int {
        Int(try core { try profile.resetInterruptedPlaylistDownloads() })
    }

    /// Deletes the downloaded file of an item (the item stays).
    public func deletePlaylistDownload(id: Int64) throws {
        try core { try profile.deletePlaylistDownload(id: id) }
    }

    /// The items whose downloaded file is due to go (`playlist.keep_downloads_days`,
    /// `playlist.remove_watched_downloads`).
    public func expiredPlaylistDownloads() throws -> [Int64] {
        try core { try profile.expiredPlaylistDownloads() }
    }

    /// `playlist.auto_download`: download a video as soon as it is added.
    public func playlistAutoDownload() -> Bool {
        profile.playlistAutoDownload()
    }
}
