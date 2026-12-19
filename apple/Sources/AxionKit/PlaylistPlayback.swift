import Foundation

// The Playlist's playback rules, free of AVFoundation and WebKit so they can be tested: which
// player an item goes to, the queue (next, previous, repeat, shuffle), when a position is saved
// and resumed, and which report of a page's video counts as the queued item ending. They follow
// the desktop's `crates/axion-app/src/playlist.rs` (`step_index`, `progress`, `resume_position`,
// `is_finished`) and the `[playlist]` keys of `axion-config`.

/// The `[playlist]` settings playback follows (the desktop's keys and defaults).
public struct PlaylistPolicy: Equatable, Sendable {
    /// `playlist.resume_playback`: start where the video was left off.
    public var resumePlayback = true
    /// `playlist.autoadvance`: when a video ends, the next one starts.
    public var autoAdvance = true
    /// `playlist.watched_fraction`: an item counts as watched once this much (0...1) has played.
    public var watchedFraction = 0.9
    /// `playlist.position_save_seconds`: the position is saved at most this often while playing.
    public var positionSaveSeconds = 5.0
    /// `playlist.min_resume_seconds`: positions before this are not worth resuming from.
    public var minResumeSeconds = 5.0
    /// `playlist.resume_rewind_seconds`: resuming starts this many seconds before the stop.
    public var resumeRewindSeconds = 2.0
    /// `playlist.load_timeout_seconds`: a video that is not ready after this long is given up on
    /// (its page opens instead); 0 waits for ever.
    public var loadTimeoutSeconds = 45.0

    public init() {}

    /// Reads the keys through `value` (a missing or mistyped one keeps its default).
    public init(_ value: (String) -> SchemaValue?) {
        resumePlayback = value("playlist.resume_playback")?.boolValue ?? resumePlayback
        autoAdvance = value("playlist.autoadvance")?.boolValue ?? autoAdvance
        watchedFraction = value("playlist.watched_fraction")?.doubleValue ?? watchedFraction
        positionSaveSeconds = value("playlist.position_save_seconds")?.doubleValue ?? positionSaveSeconds
        minResumeSeconds = value("playlist.min_resume_seconds")?.doubleValue ?? minResumeSeconds
        resumeRewindSeconds = value("playlist.resume_rewind_seconds")?.doubleValue ?? resumeRewindSeconds
        loadTimeoutSeconds = value("playlist.load_timeout_seconds")?.doubleValue ?? loadTimeoutSeconds
    }
}

/// Where an item plays.
public enum PlaybackRoute: Equatable, Sendable {
    /// The system's player (AVKit) plays this file or stream.
    case player(URL)
    /// Probably playable by the system's player, but only a quick `isPlayable` check on the asset
    /// tells (WebM, Ogg, Matroska, an address without a file extension).
    case probe(URL)
    /// The page's own player, in a tab.
    case page(URL)

    /// The address of the media for the system's player, nil for a page.
    public var mediaURL: URL? {
        switch self {
        case .player(let url), .probe(let url): return url
        case .page: return nil
        }
    }
}

/// Decides by file extension and MIME type whether a Playlist item is a plain media file or
/// stream the system's player can take, or a page that has to play it.
public enum MediaRouting {
    /// Containers and streams AVFoundation plays.
    public static let nativeExtensions: Set<String> = [
        "mp4", "m4v", "mov", "m3u8", "mp3", "m4a", "aac", "wav", "aif", "aiff", "caf", "flac", "ac3", "ec3",
    ]
    /// Containers AVFoundation takes only sometimes (depends on the codecs and the system).
    public static let probeExtensions: Set<String> = ["webm", "ogg", "ogv", "oga", "opus", "mkv", "avi", "3gp", "mpg", "mpeg"]
    /// Manifests the system's player cannot read.
    public static let pageExtensions: Set<String> = ["mpd", "m3u", "html", "htm", "php", "asp", "aspx"]
    /// Hosts whose media addresses expire or need the page's player (they never go to AVPlayer).
    public static let pageOnlySuffixes = ["googlevideo.com"]

    static let nativeMimeTypes: Set<String> = [
        "video/mp4", "video/quicktime", "video/x-m4v", "audio/mpeg", "audio/mp3", "audio/mp4", "audio/x-m4a", "audio/aac",
        "audio/wav", "audio/x-wav", "audio/flac", "application/vnd.apple.mpegurl", "application/x-mpegurl",
        "audio/mpegurl", "audio/x-mpegurl",
    ]
    static let probeMimeTypes: Set<String> = [
        "video/webm", "audio/webm", "video/ogg", "audio/ogg", "application/ogg", "video/x-matroska", "video/x-msvideo",
        "video/3gpp", "video/mpeg",
    ]

    /// The route of an item: its saved media address, else its page's address when that is
    /// itself a media file. `mimeType` is what the server said, when known (the extension wins
    /// when it is a known one).
    public static func route(mediaURL: String?, pageURL: String, mimeType: String? = nil) -> PlaybackRoute {
        let page = URL(string: pageURL.trimmingCharacters(in: .whitespacesAndNewlines))
        if let media = mediaURL.flatMap({ URL(string: $0.trimmingCharacters(in: .whitespacesAndNewlines)) }),
            isWeb(media)
        {
            if let route = classify(media, mimeType: mimeType) { return route }
            return page.map { .page($0) } ?? .page(media)
        }
        // No usable media address: the page may be the file itself (a tab on a .mp4).
        if let page, isWeb(page), let route = classify(page, mimeType: mimeType, requiresKnownExtension: true) {
            return route
        }
        return .page(page ?? URL(fileURLWithPath: "/"))
    }

    /// `http(s)` and nothing else (never `blob:`, `data:` or `file:`).
    static func isWeb(_ url: URL) -> Bool {
        let scheme = url.scheme?.lowercased()
        return (scheme == "http" || scheme == "https") && url.host != nil
    }

    /// The route of a media address; nil when only the page can play it.
    static func classify(_ url: URL, mimeType: String?, requiresKnownExtension: Bool = false) -> PlaybackRoute? {
        if let host = url.host?.lowercased(),
            pageOnlySuffixes.contains(where: { host == $0 || host.hasSuffix("." + $0) })
        {
            return nil
        }
        let ext = url.pathExtension.lowercased()
        if nativeExtensions.contains(ext) { return .player(url) }
        if probeExtensions.contains(ext) { return .probe(url) }
        if pageExtensions.contains(ext) { return nil }
        // Not an extension we know: the MIME type decides, else (for a saved media address) the
        // asset check does. A page without a media extension is a page.
        let mime = mimeType?.split(separator: ";").first.map { $0.trimmingCharacters(in: .whitespaces).lowercased() }
        if let mime {
            if nativeMimeTypes.contains(mime) { return .player(url) }
            if probeMimeTypes.contains(mime) { return .probe(url) }
            if mime.hasPrefix("text/") || mime.contains("html") || mime.contains("manifest") || mime.contains("dash") {
                return nil
            }
        }
        return requiresKnownExtension ? nil : .probe(url)
    }
}

/// How the queue repeats.
public enum PlaylistRepeat: String, CaseIterable, Sendable {
    case off
    /// Start again from the first after the last.
    case all
    /// The same video again (when one ends; Next still moves on).
    case one
}

/// The order videos play in: the list's order, or a random one with Shuffle. Holds item ids, so a
/// removal or a reorder of the list keeps the playing item.
public struct PlaylistQueue: Equatable, Sendable {
    public private(set) var ids: [Int64]
    public private(set) var current: Int64?
    /// Where the current item was when it was removed from the list: what plays next is the item
    /// that moved up into its place.
    private var vacatedIndex: Int?
    public var shuffle: Bool
    public var repeatMode: PlaylistRepeat

    public init(ids: [Int64] = [], current: Int64? = nil, shuffle: Bool = false, repeatMode: PlaylistRepeat = .off) {
        self.ids = ids
        self.current = current.flatMap { ids.contains($0) ? $0 : nil }
        self.shuffle = shuffle
        self.repeatMode = repeatMode
    }

    public var currentIndex: Int? { current.flatMap { ids.firstIndex(of: $0) } }

    /// Makes `id` the playing item (ignored when it is not in the queue).
    public mutating func play(_ id: Int64) {
        guard ids.contains(id) else { return }
        current = id
        vacatedIndex = nil
    }

    /// Nothing plays any more (the queue keeps its items).
    public mutating func stop() {
        current = nil
        vacatedIndex = nil
    }

    /// The list changed (an item added, removed, reordered). The playing item stays the playing
    /// item; when it is gone the queue remembers its place.
    public mutating func update(ids newIDs: [Int64]) {
        let before = currentIndex
        ids = newIDs
        if let playing = current, !newIDs.contains(playing) {
            vacatedIndex = before
            current = nil
        }
    }

    /// The item to play after the current one. `ended`: the current one ran to its end (then
    /// repeat-one plays it again; a manual Next moves on). `random` picks while shuffling. nil:
    /// the list ends here.
    public func following(ended: Bool, random: UInt64 = 0) -> Int64? {
        guard !ids.isEmpty else { return nil }
        if let playing = current, let index = currentIndex {
            if ended && repeatMode == .one { return playing }
            if shuffle && ids.count > 1 {
                let pick = Int(random % UInt64(ids.count - 1))
                return ids[pick >= index ? pick + 1 : pick]
            }
            if index + 1 < ids.count { return ids[index + 1] }
            return repeatMode == .all ? ids[0] : nil
        }
        if let place = vacatedIndex {
            if place < ids.count { return ids[place] }
            return repeatMode == .all ? ids[0] : nil
        }
        return ids[0]
    }

    /// The item to play before the current one; before the first it is the first again (it
    /// starts over).
    public func preceding() -> Int64? {
        guard !ids.isEmpty else { return nil }
        if let index = currentIndex { return ids[max(index - 1, 0)] }
        if let place = vacatedIndex { return ids[min(max(place - 1, 0), ids.count - 1)] }
        return ids[0]
    }

    /// Whether a Next exists (the Now Playing card's button is enabled).
    public var hasNext: Bool { following(ended: false) != nil }
    /// Whether a Previous exists.
    public var hasPrevious: Bool {
        guard let index = currentIndex else { return !ids.isEmpty }
        return index > 0
    }
}

/// Saving and resuming playback positions.
public enum PlaylistProgress {
    /// The position to save and whether the video counts as watched, for a player at `time` of
    /// `duration` seconds. A video that has played to its last second is saved at the start (it
    /// starts over next time).
    public static func progress(time: TimeInterval, duration: TimeInterval, policy: PlaylistPolicy)
        -> (position: TimeInterval, watched: Bool)
    {
        guard duration.isFinite, duration > 0 else { return (max(time.isFinite ? time : 0, 0), false) }
        let time = time.isFinite ? time : 0
        let watched = time / duration >= policy.watchedFraction
        let finished = duration - time < 1
        return (finished ? 0 : max(time, 0), watched)
    }

    /// An item counts as finished when it was played up to the watched fraction, or it was marked
    /// watched and reset to the start. Finished videos start over.
    public static func isFinished(_ item: PlaylistItem, policy: PlaylistPolicy) -> Bool {
        let fraction = item.duration > 0 ? item.position / item.duration : 0
        return fraction >= policy.watchedFraction || (item.watched && item.position < policy.minResumeSeconds)
    }

    /// Where playing an item starts: where it stopped (a little before), unless that is not worth
    /// resuming, the video was finished, or resuming is off.
    public static func resumePosition(_ item: PlaylistItem, policy: PlaylistPolicy) -> TimeInterval {
        guard policy.resumePlayback, item.position >= policy.minResumeSeconds,
            !isFinished(item, policy: policy)
        else { return 0 }
        return max(item.position - policy.resumeRewindSeconds, 0)
    }
}

/// The order of the list after the user moves rows.
public enum PlaylistOrdering {
    /// `ids` with the rows at `offsets` moved so they come before the row that was at
    /// `destination` (SwiftUI's `onMove` convention: `destination` counts the original rows, and
    /// `ids.count` means the end).
    public static func moving(_ ids: [Int64], from offsets: IndexSet, to destination: Int) -> [Int64] {
        let valid = offsets.filter { $0 >= 0 && $0 < ids.count }
        guard !valid.isEmpty else { return ids }
        let moved = valid.sorted().map { ids[$0] }
        var rest: [Int64] = []
        for (index, id) in ids.enumerated() where !valid.contains(index) { rest.append(id) }
        let before = valid.filter { $0 < destination }.count
        let at = min(max(destination - before, 0), rest.count)
        rest.insert(contentsOf: moved, at: at)
        return rest
    }
}

extension PlaylistItem {
    /// The same item with where playback stopped and whether it counts as watched changed.
    public func with(position: TimeInterval, watched: Bool) -> PlaylistItem {
        PlaylistItem(
            id: id, list: list, title: title, pageURL: pageURL, mediaURL: mediaURL, duration: duration,
            addedAt: addedAt, position: position, watched: watched, downloadState: downloadState,
            thumbnailPath: thumbnailPath, playedAt: playedAt)
    }
}

/// What the media script reports of a page's main video: its address, where it is, how long it
/// is, and whether it ended.
public struct PageVideoReport: Equatable, Sendable {
    public var src: String
    public var currentTime: TimeInterval
    public var duration: TimeInterval
    public var ended: Bool

    public init(src: String, currentTime: TimeInterval, duration: TimeInterval, ended: Bool) {
        self.src = src
        self.currentTime = currentTime
        self.duration = duration
        self.ended = ended
    }

    /// Reads a script message body (`{src, currentTime, duration, ended}`); nil when it has no
    /// finite positive duration.
    public static func parse(_ body: Any?) -> PageVideoReport? {
        guard let body = body as? [String: Any] else { return nil }
        let duration = (body["duration"] as? NSNumber)?.doubleValue ?? 0
        let time = (body["currentTime"] as? NSNumber)?.doubleValue ?? 0
        guard duration.isFinite, duration > 0, time.isFinite else { return nil }
        return PageVideoReport(
            src: (body["src"] as? String) ?? "", currentTime: max(time, 0), duration: duration,
            ended: body["ended"] as? Bool ?? false)
    }

    /// Whether this is the queued item's video and not something else the page plays (an
    /// advertisement, a preview): the same media address, or a length within 5 % (at least 2 s)
    /// of the item's saved one. An item saved without a length takes any report.
    public func isVideo(of item: PlaylistItem) -> Bool {
        if let media = item.mediaURL, !media.isEmpty, media == src { return true }
        guard item.duration > 0 else { return true }
        return abs(duration - item.duration) <= max(2, item.duration * 0.05)
    }
}

/// Which of a web view's cookies the system's player sends with a media request (AVPlayer has
/// its own cookie storage, so the site's cookies are copied into the asset's options).
public enum PlaybackCookies {
    /// The cookies that apply to `url`: the domain matches the host (a leading dot or a parent
    /// domain), the path is a prefix, a secure cookie only goes to https, an expired one never.
    public static func relevant(_ cookies: [HTTPCookie], for url: URL, now: Date = Date()) -> [HTTPCookie] {
        guard let host = url.host?.lowercased() else { return [] }
        let path = url.path.isEmpty ? "/" : url.path
        let secure = url.scheme?.lowercased() == "https"
        return cookies.filter { cookie in
            var domain = cookie.domain.lowercased()
            if domain.hasPrefix(".") { domain.removeFirst() }
            guard host == domain || host.hasSuffix("." + domain) else { return false }
            guard path.hasPrefix(cookie.path) else { return false }
            if cookie.isSecure && !secure { return false }
            if let expires = cookie.expiresDate, expires <= now { return false }
            return true
        }
    }
}
