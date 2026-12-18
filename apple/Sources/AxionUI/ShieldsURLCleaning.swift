import Foundation

// The pure parts of Shields' address cleaning (no WebKit): the redirect request that keeps the
// Referer, and HTTPS-first's bookkeeping.

public enum ShieldsRequestRewrite {
    /// The request that loads `target` instead of `original` (a link the policy cancelled because
    /// its address was cleaned or upgraded): a plain GET that keeps the Referer the click had, so
    /// the destination sees the same referrer it would have seen. `fallbackReferrer` stands in
    /// when the original request carries none (a click WebKit did not annotate): its origin.
    public static func request(
        from original: URLRequest, to target: URL, fallbackReferrer: URL? = nil
    ) -> URLRequest {
        var request = URLRequest(url: target)
        if let referer = original.value(forHTTPHeaderField: "Referer"), !referer.isEmpty {
            request.setValue(referer, forHTTPHeaderField: "Referer")
        } else if let origin = fallbackReferrer.flatMap(originOf) {
            request.setValue(origin, forHTTPHeaderField: "Referer")
        }
        return request
    }

    /// `https://host/` of an address (the strict-origin referrer), nil without a host.
    static func originOf(_ url: URL) -> String? {
        guard let scheme = url.scheme, scheme.hasPrefix("http"), let host = url.host else { return nil }
        let port = url.port.map { ":\($0)" } ?? ""
        return "\(scheme)://\(host)\(port)/"
    }
}

/// HTTPS-first for top-level navigations: an `http://` address is cancelled and its `https://`
/// twin is loaded; when that fails (or takes longer than `security.https_fallback_s`) the original
/// is loaded and its host stays on `http://` for `security.https_fallback_minutes`.
public struct HttpsUpgradeTracker {
    public struct Pending: Equatable {
        public let original: URL
        public let upgraded: URL
    }

    public private(set) var pending: Pending?
    private var fallbackUntil: [String: Date] = [:]
    /// The `http://` address being loaded after a failed upgrade (let through once).
    private var fallbackLoad: URL?

    public init() {}

    /// Whether `url` may load as plain `http://` now: its host fell back before, or it is the
    /// fallback load itself.
    public mutating func allowsPlainHTTP(_ url: URL, now: Date = Date()) -> Bool {
        if fallbackLoad == url {
            fallbackLoad = nil
            return true
        }
        guard let host = url.host?.lowercased(), let until = fallbackUntil[host] else { return false }
        if until > now { return true }
        fallbackUntil[host] = nil
        return false
    }

    /// An upgrade starts: `original` was cancelled, `upgraded` loads.
    public mutating func begin(original: URL, upgraded: URL) {
        pending = Pending(original: original, upgraded: upgraded)
    }

    /// The navigation to `url` is not the pending upgrade (the user went elsewhere).
    public mutating func navigated(to url: URL) {
        guard let pending else { return }
        if url != pending.upgraded && url != pending.original { self.pending = nil }
    }

    /// The upgraded page arrived.
    public mutating func committed() {
        pending = nil
    }

    /// The upgrade failed or timed out: the original address to load over `http://` (nil when no
    /// upgrade is pending). Its host is remembered for `minutes`.
    public mutating func fallBack(minutes: Int, now: Date = Date()) -> URL? {
        guard let pending else { return nil }
        self.pending = nil
        if let host = pending.original.host?.lowercased() {
            fallbackUntil[host] = now.addingTimeInterval(TimeInterval(max(0, minutes)) * 60)
        }
        fallbackLoad = pending.original
        return pending.original
    }

    /// Whether `error` is the kind that says "this site has no HTTPS" (or cannot be reached that
    /// way): connection and TLS failures, not a user cancel.
    public static func isUpgradeFailure(_ error: Error) -> Bool {
        let ns = error as NSError
        guard ns.domain == NSURLErrorDomain else { return false }
        return ns.code != NSURLErrorCancelled
    }
}
