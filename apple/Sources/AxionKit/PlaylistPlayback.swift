import Foundation

// The Playlist's playback rules, free of AVFoundation and WebKit so they can be tested: which
// player an item goes to, the queue (next, previous, repeat, shuffle), when a position is saved
// and resumed, and which report of a page's video counts as the queued item ending. They follow
// the desktop's `crates/axion-app/src/playlist.rs` (`step_index`, `progress`, `resume_position`,
// `is_finished`) and the `[playlist]` keys of `axion-config`.

/// The `[playlist]` settings playback follows (the desktop's keys and defaults).
public struct PlaylistPolicy: Equatable, Sendable {
    /// `playlist.sort`: how the list is ordered (below the continue-watching item).
    public var sort = PlaylistSort.newest
    /// `playlist.continue_on_top`: the most recently played unfinished video stays on top.
    public var continueOnTop = true
    /// `playlist.thumbnail_wait_seconds`: how long a thumbnail download may take before it is given up on.
    public var thumbnailWaitSeconds = 8.0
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
        sort = value("playlist.sort")?.stringValue.flatMap(PlaylistSort.init(rawValue:)) ?? sort
        continueOnTop = value("playlist.continue_on_top")?.boolValue ?? continueOnTop
        thumbnailWaitSeconds = value("playlist.thumbnail_wait_seconds")?.doubleValue ?? thumbnailWaitSeconds
        resumePlayback = value("playlist.resume_playback")?.boolValue ?? resumePlayback
        autoAdvance = value("playlist.autoadvance")?.boolValue ?? autoAdvance
        watchedFraction = value("playlist.watched_fraction")?.doubleValue ?? watchedFraction
        positionSaveSeconds = value("playlist.position_save_seconds")?.doubleValue ?? positionSaveSeconds
        minResumeSeconds = value("playlist.min_resume_seconds")?.doubleValue ?? minResumeSeconds
        resumeRewindSeconds = value("playlist.resume_rewind_seconds")?.doubleValue ?? resumeRewindSeconds
        loadTimeoutSeconds = value("playlist.load_timeout_seconds")?.doubleValue ?? loadTimeoutSeconds
    }
}

/// How the Playlist is ordered (`playlist.sort`; the desktop's menu: Newest First, Oldest First,
/// Custom Order).
public enum PlaylistSort: String, CaseIterable, Sendable {
    case newest
    case oldest
    /// The order the user arranged by hand (the core's stored order).
    case manual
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
    /// The same video again when one ends (the desktop: a manual Next moves on to the next video).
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

    /// The item to play after the current one, as the desktop's `step_index` decides. `ended`: the
    /// current one ran to its end (Repeat One plays it again, and the list ends after the last one
    /// unless Repeat All wraps). A manual Next (`ended: false`) moves on and wraps around at the
    /// end, whatever the repeat mode says. Shuffle picks any other one (`random`). nil: the list
    /// ends here.
    public func following(ended: Bool, random: UInt64 = 0) -> Int64? {
        guard !ids.isEmpty else { return nil }
        let wraps = !ended || repeatMode == .all
        if let playing = current, let index = currentIndex {
            if ended && repeatMode == .one { return playing }
            if shuffle && ids.count > 1 { return ids[otherIndex(than: index, random: random)] }
            if index + 1 < ids.count { return ids[index + 1] }
            return wraps ? ids[0] : nil
        }
        if let place = vacatedIndex {
            if place < ids.count { return ids[place] }
            return wraps ? ids[0] : nil
        }
        return ids[0]
    }

    /// The item to play before the current one (a random other one while shuffling); before the
    /// first it is the first again (it starts over).
    public func preceding(random: UInt64 = 0) -> Int64? {
        guard !ids.isEmpty else { return nil }
        if let index = currentIndex {
            if shuffle && ids.count > 1 { return ids[otherIndex(than: index, random: random)] }
            return ids[max(index - 1, 0)]
        }
        if let place = vacatedIndex { return ids[min(max(place - 1, 0), ids.count - 1)] }
        return ids[0]
    }

    /// An index other than `index` (needs at least two items), picked by `random`.
    private func otherIndex(than index: Int, random: UInt64) -> Int {
        let pick = Int(random % UInt64(ids.count - 1))
        return pick >= index ? pick + 1 : pick
    }

    /// Whether a Next exists (the Now Playing card's button is enabled).
    public var hasNext: Bool { following(ended: false) != nil }
    /// Whether a Previous exists.
    public var hasPrevious: Bool {
        guard let index = currentIndex else { return !ids.isEmpty }
        return index > 0 || (shuffle && ids.count > 1)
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

/// The order of the list: the sort, the continue-watching item, and moving rows by hand.
public enum PlaylistOrdering {
    /// The list as the desktop shows it (`order_items`): `policy.sort` for everything, except that
    /// with `continueOnTop` the most recently played unfinished item (the one to continue
    /// watching) goes first. `items` arrives in the core's stored (manual) order, which is what
    /// Custom Order keeps.
    public static func order(_ items: [PlaylistItem], policy: PlaylistPolicy) -> [PlaylistItem] {
        var items = items
        switch policy.sort {
        case .newest:
            items.sort { $0.addedAt != $1.addedAt ? $0.addedAt > $1.addedAt : $0.id > $1.id }
        case .oldest:
            items.sort { $0.addedAt != $1.addedAt ? $0.addedAt < $1.addedAt : $0.id < $1.id }
        case .manual:
            break
        }
        if policy.continueOnTop {
            var top: Int?
            for (index, item) in items.enumerated() {
                guard let played = item.playedAt, !PlaylistProgress.isFinished(item, policy: policy) else { continue }
                // The latest wins; of equal times the later one in the list (the desktop's `max_by_key`).
                if let current = top, let best = items[current].playedAt, played < best { continue }
                top = index
            }
            if let top, top != 0 { items.insert(items.remove(at: top), at: 0) }
        }
        return items
    }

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
            thumbnailPath: thumbnailPath, playedAt: playedAt, downloadPath: downloadPath,
            downloadSize: downloadSize, downloadNote: downloadNote)
    }
}

extension PlaylistItem {
    /// The same item with the time playback last started changed.
    public func with(playedAt: Date?) -> PlaylistItem {
        PlaylistItem(
            id: id, list: list, title: title, pageURL: pageURL, mediaURL: mediaURL, duration: duration,
            addedAt: addedAt, position: position, watched: watched, downloadState: downloadState,
            thumbnailPath: thumbnailPath, playedAt: playedAt, downloadPath: downloadPath,
            downloadSize: downloadSize, downloadNote: downloadNote)
    }
}

/// What the media script reports of a page's main video: its address, where it is, how long it
/// is, and whether it ended.
public struct PageVideoReport: Equatable, Sendable {
    public var src: String
    public var currentTime: TimeInterval
    public var duration: TimeInterval
    public var ended: Bool
    /// The page is being left (its document unloads, or its tab closes): the video's last
    /// position, to be saved.
    public var isFinal: Bool

    public init(
        src: String, currentTime: TimeInterval, duration: TimeInterval, ended: Bool, isFinal: Bool = false
    ) {
        self.src = src
        self.currentTime = currentTime
        self.duration = duration
        self.ended = ended
        self.isFinal = isFinal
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
            ended: body["ended"] as? Bool ?? false, isFinal: body["final"] as? Bool ?? false)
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

/// Finding and checking the picture of a new Playlist item (the desktop's `candidates` and
/// `start_thumbnail`: the page's own picture, fetched with the account's cookies and kept by the
/// core, which scales it to `playlist.thumbnail_max_px`).
public enum PlaylistThumbnailSource {
    /// The most bytes a thumbnail download may have (a bigger response is not a thumbnail).
    public static let maxBytes = 8_000_000

    /// The addresses to try, best first: the media's own poster, then the pictures the page offers
    /// (`og:image`, `twitter:image`). Relative ones are resolved against the page; only http(s)
    /// addresses count; none twice.
    public static func candidates(poster: String, pageImages: [String], pageURL: String) -> [URL] {
        let base = URL(string: pageURL.trimmingCharacters(in: .whitespacesAndNewlines))
        var seen = Set<String>()
        var urls: [URL] = []
        for raw in [poster] + pageImages {
            let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty, let url = URL(string: text, relativeTo: base)?.absoluteURL,
                MediaRouting.isWeb(url), seen.insert(url.absoluteString).inserted
            else { continue }
            urls.append(url)
        }
        return urls
    }

    /// Whether a response can be a picture: a success status, not a page, not too big, not empty.
    public static func isPicture(status: Int, mimeType: String?, byteCount: Int) -> Bool {
        guard (200..<300).contains(status), byteCount > 0, byteCount <= maxBytes else { return false }
        guard let mime = mimeType?.lowercased() else { return true }
        return !(mime.hasPrefix("text/") || mime.contains("html") || mime.contains("json") || mime.contains("xml"))
    }

    /// Reads the page script's answer (an array of addresses) into the strings in it.
    public static func parsePageImages(_ result: Any?) -> [String] {
        (result as? [Any])?.compactMap { $0 as? String } ?? []
    }

    /// The script that lists the pictures a page offers for itself (run in the page; the addresses
    /// come back absolute).
    public static let pageImagesScript = """
        (() => {
          const out = [];
          const add = (value) => {
            if (typeof value !== 'string' || !value.trim()) { return; }
            try { out.push(new URL(value.trim(), document.baseURI).href); } catch (e) {}
          };
          const selectors = [
            'meta[property="og:image"]', 'meta[property="og:image:url"]',
            'meta[property="og:image:secure_url"]', 'meta[name="twitter:image"]',
            'meta[name="twitter:image:src"]', 'link[rel="image_src"]'
          ];
          for (const selector of selectors) {
            document.querySelectorAll(selector).forEach((node) => {
              add(node.getAttribute('content') || node.getAttribute('href'));
            });
          }
          return out;
        })()
        """
}
