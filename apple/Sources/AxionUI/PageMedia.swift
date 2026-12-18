import Foundation

/// A playable video or audio the page shows (a `<video>` / `<audio>` element with a duration and
/// an address), as the media script reports it. The address field offers "Add to Playlist"
/// while the page has one.
public struct PageMedia: Hashable, Sendable {
    /// The element's `currentSrc` or `src`: an http(s) address (never a `blob:` or `data:` one).
    public var src: String
    /// Seconds; a live stream (infinite) or an unknown length is not reported.
    public var duration: TimeInterval
    /// The element's `title` attribute, empty when the page gives none.
    public var title: String
    /// The poster image's address, when the element has one.
    public var poster: String
    /// The element is playing right now.
    public var playing: Bool

    public init(src: String, duration: TimeInterval, title: String = "", poster: String = "", playing: Bool = false) {
        self.src = src
        self.duration = duration
        self.title = title
        self.poster = poster
        self.playing = playing
    }

    /// Reads one element's report (`{src, duration, title?, poster?, playing?}`); nil when it is
    /// not playable media: no web address, no finite positive duration.
    public static func parse(_ body: Any?) -> PageMedia? {
        guard let body = body as? [String: Any] else { return nil }
        let src = (body["src"] as? String)?.trimmingCharacters(in: .whitespaces) ?? ""
        let lower = src.lowercased()
        guard lower.hasPrefix("http://") || lower.hasPrefix("https://") else { return nil }
        let duration = (body["duration"] as? NSNumber)?.doubleValue ?? 0
        guard duration.isFinite, duration > 0 else { return nil }
        return PageMedia(
            src: src, duration: duration,
            title: (body["title"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "",
            poster: (body["poster"] as? String) ?? "", playing: body["playing"] as? Bool ?? false)
    }

    /// The one media the page offers out of what its frames reported: a playing one first, then
    /// the longest (the page's main video, not a short clip). Ties keep the first.
    public static func best(of reports: [PageMedia]) -> PageMedia? {
        var best: PageMedia?
        for media in reports {
            guard let current = best else {
                best = media
                continue
            }
            if (media.playing && !current.playing)
                || (media.playing == current.playing && media.duration > current.duration)
            {
                best = media
            }
        }
        return best
    }
}

/// What "Add to Playlist" saves for the selected tab.
public struct PlaylistAddition: Equatable, Sendable {
    public let title: String
    public let pageURL: String
    public let mediaURL: String
    public let duration: TimeInterval

    /// nil when the page is not a web page or has no media. The title is the media's own, else
    /// the page's, else the address.
    public static func make(page: PageState) -> PlaylistAddition? {
        guard let url = page.url, let media = page.media,
            let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https"
        else { return nil }
        let title = [media.title, page.title].first { !$0.isEmpty } ?? url.absoluteString
        return PlaylistAddition(
            title: title, pageURL: url.absoluteString, mediaURL: media.src, duration: media.duration)
    }
}
