import AxionKit
import Foundation

/// Which content blocker lists a tab has at a Shields level. Plain logic (no WebKit), so it is
/// tested. A site's level is "which lists its tab has": Off has none, Standard the third-party
/// network rules, Aggressive those and the first-party counterparts. The cosmetic and cookie lists
/// follow their own settings and apply at both blocking levels.
public enum ShieldsAttachment {
    public static func families(for level: ShieldLevel, settings: ShieldsSettings) -> [ShieldsRuleFamily] {
        guard level != .off else { return [] }
        var out: [ShieldsRuleFamily] = [.network]
        if level == .aggressive { out.append(.networkFirstParty) }
        if settings.hideAdElements { out.append(.cosmetic) }
        if settings.blockThirdPartyCookies { out.append(.cookies) }
        return out
    }

    /// The rule sets of those families, in the export's order (exceptions are inside each list).
    public static func ruleSets(
        for level: ShieldLevel, settings: ShieldsSettings, from all: [ShieldsRuleSet]
    ) -> [ShieldsRuleSet] {
        let wanted = families(for: level, settings: settings)
        return all.filter { wanted.contains($0.family) }
    }

    /// The lists every tab has, whatever its level (mixed content upgrades).
    public static func alwaysOn(from all: [ShieldsRuleSet]) -> [ShieldsRuleSet] {
        all.filter { $0.family == .mixedContent }
    }

    /// Whether the lists of `level` include the first-party counterparts (compiled only when a
    /// site or the default needs them).
    public static func needsFirstParty(defaultLevel: ShieldLevel, siteLevels: [ShieldLevel]) -> Bool {
        defaultLevel == .aggressive || siteLevels.contains(.aggressive)
    }
}

/// What a page has had blocked so far, for Shields' panel and the address field. Addresses count
/// once per page; the host list keeps the first `maxHosts` different hosts (the count itself is not
/// capped), most requests first when read.
public struct ShieldsPageCounter: Equatable, Sendable {
    public private(set) var blocked = 0
    private var seen: Set<String> = []
    private var perHost: [String: Int] = [:]
    private var order: [String] = []
    private let maxHosts: Int

    public init(maxHosts: Int = 64) {
        self.maxHosts = max(1, maxHosts)
    }

    /// Adds blocked requests; returns how many were new for this page.
    @discardableResult
    public mutating func add(_ requests: [ShieldsBlockedRequest]) -> Int {
        var added = 0
        for request in requests where seen.insert(request.url).inserted {
            added += 1
            blocked += 1
            if perHost[request.host] != nil {
                perHost[request.host, default: 0] += 1
            } else if order.count < maxHosts {
                perHost[request.host] = 1
                order.append(request.host)
            }
        }
        return added
    }

    /// The blocked hosts, the ones with most requests first (ties in order of appearance).
    public var hosts: [(host: String, count: Int)] {
        order.enumerated()
            .sorted { a, b in
                let ca = perHost[a.element] ?? 0
                let cb = perHost[b.element] ?? 0
                return ca != cb ? ca > cb : a.offset < b.offset
            }
            .map { (host: $0.element, count: perHost[$0.element] ?? 0) }
    }

    /// Whether `url` was counted already.
    public func hasCounted(_ url: String) -> Bool { seen.contains(url) }
}

/// What the page reports to Shields: `[url, kind]` pairs from the page's script. Anything that is
/// not a list of two strings is ignored (a page can send what it likes).
public enum ShieldsReport {
    public static func parse(_ body: Any, limit: Int = 200) -> [ShieldsFailedRequest] {
        guard let dict = body as? [String: Any], let rows = dict["failed"] as? [Any] else { return [] }
        return rows.prefix(limit).compactMap { row in
            guard let pair = row as? [Any], pair.count == 2, let url = pair[0] as? String,
                let kind = pair[1] as? String, url.hasPrefix("http"), url.count < 4096
            else { return nil }
            return ShieldsFailedRequest(url: url, kind: kind)
        }
    }
}
