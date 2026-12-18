import AxionKit
import Foundation

// The pure parts of Shields' page messaging (no WebKit): tokens, message parsing, the frame filter
// of the stats reports. A page can send what it likes, so everything that arrives is checked.

/// The random tokens of recent pages. The request-blocking script of a page keeps its token in a
/// closure and sends it with every message; a message with a token that was not issued (a page
/// poking at the handler) is refused. A few recent tokens are valid at once: a document that is
/// still alive (back/forward cache, a navigation that was cancelled) keeps working.
public struct ShieldsTokenRing: Equatable, Sendable {
    public private(set) var tokens: [String] = []
    public let capacity: Int

    public init(capacity: Int = 8) {
        self.capacity = max(1, capacity)
    }

    /// The token new documents get.
    public var current: String? { tokens.last }

    /// Issues a new token (becomes the current one) and forgets the oldest beyond `capacity`.
    @discardableResult
    public mutating func rotate(_ make: () -> String = ShieldsTokenRing.makeToken) -> String {
        let token = make()
        tokens.append(token)
        if tokens.count > capacity { tokens.removeFirst(tokens.count - capacity) }
        return token
    }

    /// Whether `candidate` is a token that was issued (and is still remembered).
    public func accepts(_ candidate: Any?) -> Bool {
        guard let text = candidate as? String, text.count >= 16 else { return false }
        return tokens.contains(text)
    }

    public static func makeToken() -> String {
        (UUID().uuidString + UUID().uuidString).replacingOccurrences(of: "-", with: "")
    }
}

/// A request the page's script asks about before making it.
public struct ShieldsRequestQuery: Equatable, Sendable {
    public let url: String
    public let kind: String
}

public enum ShieldsRequestMessage {
    /// Kinds the request script asks about.
    static let kinds: Set<String> = ["xmlhttprequest", "ping", "websocket"]

    /// The question in `body` (`{token, url, kind}`), nil when the token is not one of `tokens`,
    /// the address is no http(s)/ws(s) address or the kind is unknown.
    public static func parse(_ body: Any, tokens: ShieldsTokenRing) -> ShieldsRequestQuery? {
        guard let dict = body as? [String: Any], tokens.accepts(dict["token"]),
            let url = dict["url"] as? String, url.count < 4096,
            let scheme = url.split(separator: ":", maxSplits: 1).first?.lowercased(),
            ["http", "https", "ws", "wss"].contains(scheme),
            let kind = dict["kind"] as? String, kinds.contains(kind)
        else { return nil }
        return ShieldsRequestQuery(url: url, kind: kind)
    }
}

/// What the stats script of a frame reports: cross-origin script, image and frame addresses.
public struct ShieldsStatsReport: Equatable, Sendable {
    /// The frame's address (as the frame says: the native side uses its own knowledge too).
    public let frame: String
    public let rows: [ShieldsFailedRequest]
}

extension ShieldsReport {
    static let statsKinds: Set<String> = ["script", "image", "subdocument"]

    /// `{stats: {frame, rows: [[url, kind], ...]}}`; nil when `body` is no stats report. Rows that
    /// are not an address with a known kind are dropped, at most `limit` are kept.
    public static func parseStats(_ body: Any, limit: Int = 200) -> ShieldsStatsReport? {
        guard let dict = body as? [String: Any], let stats = dict["stats"] as? [String: Any],
            let frame = stats["frame"] as? String, frame.count < 4096, let rows = stats["rows"] as? [Any]
        else { return nil }
        let parsed = rows.prefix(limit).compactMap { row -> ShieldsFailedRequest? in
            guard let pair = row as? [Any], pair.count == 2, let url = pair[0] as? String,
                let kind = pair[1] as? String, url.hasPrefix("http"), url.count < 4096,
                statsKinds.contains(kind)
            else { return nil }
            return ShieldsFailedRequest(url: url, kind: kind)
        }
        return ShieldsStatsReport(frame: frame, rows: parsed)
    }
}

/// Drops the stats of frames that have nothing to do with the tab: a frame's site (eTLD+1) must be
/// the tab's or one of an iframe the tab's frames have shown. `site` maps an address to its site
/// (the core's `registrableDomain`).
public struct ShieldsFrameFilter {
    private var allowed: Set<String> = []
    private let site: (String) -> String?

    public init(pageURL: String, site: @escaping (String) -> String?) {
        self.site = site
        if let own = site(pageURL) { allowed.insert(own) }
    }

    /// A new page in the tab.
    public mutating func reset(pageURL: String) {
        allowed = []
        if let own = site(pageURL) { allowed.insert(own) }
    }

    /// Whether reports of the frame at `frame` count.
    public func accepts(frame: String) -> Bool {
        guard let frameSite = site(frame) else { return false }
        return allowed.contains(frameSite)
    }

    /// Frames the tab's frames showed are known from now on (their own reports count).
    public mutating func learn(_ rows: [ShieldsFailedRequest]) {
        for row in rows where row.kind == "subdocument" {
            if let found = site(row.url) { allowed.insert(found) }
        }
    }
}

/// What the cosmetic script asks for besides the frame's resources: generic selectors for the
/// classes and ids it found.
public struct ShieldsGenericQuery: Equatable, Sendable {
    public let classes: [String]
    public let ids: [String]
    public let exceptions: [String]
}

public enum ShieldsCosmeticMessage {
    public static let limit = 1000
    public static let maxLength = 256

    /// The kind of message (`resources` or `generic`), nil for anything else.
    public static func type(of body: Any) -> String? {
        (body as? [String: Any])?["type"] as? String
    }

    /// `{type: 'generic', classes, ids, exceptions}` with every list capped (a page can send what
    /// it likes; the script itself sends at most `limit` of each).
    public static func parseGeneric(_ body: Any) -> ShieldsGenericQuery? {
        guard let dict = body as? [String: Any], dict["type"] as? String == "generic" else { return nil }
        func strings(_ key: String, cap: Int) -> [String] {
            ((dict[key] as? [Any]) ?? []).prefix(cap).compactMap {
                guard let text = $0 as? String, text.count <= maxLength else { return nil }
                return text
            }
        }
        return ShieldsGenericQuery(
            classes: strings("classes", cap: limit), ids: strings("ids", cap: limit),
            exceptions: strings("exceptions", cap: 20_000))
    }
}

/// Address comparisons of the navigation policy.
public enum ShieldsURLRules {
    /// Whether going from `current` to `next` loads a new document: another address, ignoring the
    /// fragment (`#top` stays in the same document).
    public static func isNewDocument(from current: URL?, to next: URL) -> Bool {
        guard let current else { return true }
        return stripped(current) != stripped(next)
    }

    static func stripped(_ url: URL) -> String {
        guard var parts = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return url.absoluteString }
        parts.fragment = nil
        return parts.string ?? url.absoluteString
    }
}
