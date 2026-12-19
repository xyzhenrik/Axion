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
    /// What names the element on the page when it has no `title`: its `aria-label`, the caption
    /// of its figure, or the nearest heading around it. Empty when there is none.
    public var heading: String

    public init(
        src: String, duration: TimeInterval, title: String = "", poster: String = "", playing: Bool = false,
        heading: String = ""
    ) {
        self.src = src
        self.duration = duration
        self.title = title
        self.poster = poster
        self.playing = playing
        self.heading = heading
    }

    /// The most candidates one page offers (the media script and `candidates(of:)` both cap).
    public static let maxCandidates = 10

    /// The name shown for the element in a list: its title, else its heading, else empty.
    public var displayName: String {
        [title, heading].first { !$0.isEmpty } ?? ""
    }

    /// "1:05" or "1:02:03" for a length in seconds (rounded down).
    public static func durationText(_ seconds: TimeInterval) -> String {
        guard seconds.isFinite, seconds > 0 else { return "0:00" }
        let total = Int(seconds)
        let hours = total / 3600
        let minutes = (total % 3600) / 60
        let rest = total % 60
        let two = rest < 10 ? "0\(rest)" : "\(rest)"
        if hours > 0 {
            let mm = minutes < 10 ? "0\(minutes)" : "\(minutes)"
            return "\(hours):\(mm):\(two)"
        }
        return "\(minutes):\(two)"
    }

    /// Reads a list of element reports (an array of what `parse` takes); what is not playable
    /// media is left out.
    public static func parseList(_ body: Any?) -> [PageMedia] {
        guard let list = body as? [Any] else { return [] }
        return list.compactMap { parse($0) }
    }

    /// The media a page offers out of what its frames reported (main frame first): without
    /// repeats (the same address once, playing if any copy plays), the playing one first, then
    /// in the order of the page; at most `maxCandidates`.
    public static func candidates(of reports: [PageMedia]) -> [PageMedia] {
        var unique: [PageMedia] = []
        var seen: [String: Int] = [:]
        for media in reports {
            if let index = seen[media.src] {
                if media.playing { unique[index].playing = true }
                if unique[index].poster.isEmpty { unique[index].poster = media.poster }
                if unique[index].displayName.isEmpty {
                    unique[index].title = media.title
                    unique[index].heading = media.heading
                }
            } else {
                seen[media.src] = unique.count
                unique.append(media)
            }
        }
        // Stable: playing ones first, the others keep the page's order.
        let playing = unique.filter { $0.playing }
        let others = unique.filter { !$0.playing }
        return Array((playing + others).prefix(maxCandidates))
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
            poster: (body["poster"] as? String) ?? "", playing: body["playing"] as? Bool ?? false,
            heading: (body["heading"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "")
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

    /// nil when the page is not a web page or has no media. `chosen` is the one the user picked
    /// (else the page's best). The title is the media's own, else its heading, else the page's,
    /// else the address.
    public static func make(page: PageState, chosen: PageMedia? = nil) -> PlaylistAddition? {
        guard let url = page.url, let media = chosen ?? page.media,
            let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https"
        else { return nil }
        let title = [media.title, media.heading, page.title].first { !$0.isEmpty } ?? url.absoluteString
        return PlaylistAddition(
            title: title, pageURL: url.absoluteString, mediaURL: media.src, duration: media.duration)
    }
}
