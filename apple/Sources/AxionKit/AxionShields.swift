import AxionFFI
import Foundation

/// How hard Shields blocks on a site (the core's `Level`; `shields.default_level` in the
/// settings, a site's own level in the profile).
public enum ShieldLevel: String, CaseIterable, Sendable {
    case off
    case standard
    case aggressive

    init(_ level: ShieldsLevel) {
        switch level {
        case .off: self = .off
        case .standard: self = .standard
        case .aggressive: self = .aggressive
        }
    }

    var ffi: ShieldsLevel {
        switch self {
        case .off: .off
        case .standard: .standard
        case .aggressive: .aggressive
        }
    }
}

/// The `shields.*` settings the app acts on.
public struct ShieldsSettings: Equatable, Sendable {
    public var defaultLevel: ShieldLevel
    public var hideAdElements: Bool
    public var blockPopups: Bool
    public var blockRedirects: Bool
    public var stripTrackingParameters: Bool
    public var blockThirdPartyCookies: Bool
    public var lists: [String]
    public var updateIntervalHours: Float
    /// How many blocked hosts a page keeps for the panel's list.
    public var pageListMax: Int
    /// `home.show_stats`.
    public var showStats: Bool

    public init(
        defaultLevel: ShieldLevel = .standard, hideAdElements: Bool = true, blockPopups: Bool = true,
        blockRedirects: Bool = true, stripTrackingParameters: Bool = true,
        blockThirdPartyCookies: Bool = true, lists: [String] = [], updateIntervalHours: Float = 96,
        pageListMax: Int = 64, showStats: Bool = true
    ) {
        self.defaultLevel = defaultLevel
        self.hideAdElements = hideAdElements
        self.blockPopups = blockPopups
        self.blockRedirects = blockRedirects
        self.stripTrackingParameters = stripTrackingParameters
        self.blockThirdPartyCookies = blockThirdPartyCookies
        self.lists = lists
        self.updateIntervalHours = updateIntervalHours
        self.pageListMax = pageListMax
        self.showStats = showStats
    }
}

/// Which part of the protection a compiled rule list is.
public enum ShieldsRuleFamily: Sendable {
    /// Third-party ads and trackers (Standard and Aggressive).
    case network
    /// The first-party counterparts, on top of `network` for Aggressive.
    case networkFirstParty
    /// Ad placeholders hidden (`shields.hide_ad_elements`).
    case cosmetic
    /// Third-party cookies blocked (`shields.block_third_party_cookies`).
    case cookies
}

/// One content blocker rule list: JSON at `fileURL`, named by a hash of its content.
public struct ShieldsRuleSet: Equatable, Sendable {
    public let identifier: String
    public let family: ShieldsRuleFamily
    public let ruleCount: Int
    public let fileURL: URL

    public init(identifier: String, family: ShieldsRuleFamily, ruleCount: Int, fileURL: URL) {
        self.identifier = identifier
        self.family = family
        self.ruleCount = ruleCount
        self.fileURL = fileURL
    }
}

/// A filter list to download: write its text to `fileURL`.
public struct ShieldsListDownload: Equatable, Sendable {
    public let url: URL
    public let fileURL: URL
}

/// A request a page saw fail. `kind` is the filter-list type (`script`, `image`, `stylesheet`,
/// `subdocument`, `font`, `media`, `object`, `xmlhttprequest`, `ping`, `websocket`, `other`).
public struct ShieldsFailedRequest: Equatable, Sendable {
    public var url: String
    public var kind: String

    public init(url: String, kind: String) {
        self.url = url
        self.kind = kind
    }
}

/// A failed request Shields is the reason for.
public struct ShieldsBlockedRequest: Equatable, Sendable {
    public let url: String
    public let host: String

    public init(url: String, host: String) {
        self.url = url
        self.host = host
    }
}

/// The lifetime numbers (blocked, and the desktop's estimates of data and time saved).
public struct ShieldsCounters: Equatable, Sendable {
    public var blocked: UInt64
    public var bytesSaved: UInt64
    public var secondsSaved: Double

    public init(blocked: UInt64 = 0, bytesSaved: UInt64 = 0, secondsSaved: Double = 0) {
        self.blocked = blocked
        self.bytesSaved = bytesSaved
        self.secondsSaved = secondsSaved
    }

    init(_ totals: ShieldsTotals) {
        self.init(blocked: totals.blocked, bytesSaved: totals.bytesSaved, secondsSaved: totals.secondsSaved)
    }
}

/// Shields of one profile: filter list files, the WebKit content blocker export, the matcher that
/// recognises what the blocker blocked, per-site levels and the counters. The core object is
/// thread-safe, so this wrapper is `Sendable`; `prepare()` is slow and meant for a background
/// task.
public final class AxionShields: @unchecked Sendable {
    private let engine: ShieldsEngine

    public init(profile: AxionProfile) {
        engine = ShieldsEngine(profile: profile.profile)
    }

    /// The `shields.*` settings as of the last `reloadConfig()` (`AxionProfile.reloadConfig()`
    /// first when Settings saved a change: this does both).
    public func settings() -> ShieldsSettings {
        let c = engine.config()
        return ShieldsSettings(
            defaultLevel: ShieldLevel(c.defaultLevel), hideAdElements: c.hideAdElements,
            blockPopups: c.blockPopups, blockRedirects: c.blockRedirects,
            stripTrackingParameters: c.stripTrackingParameters,
            blockThirdPartyCookies: c.blockThirdPartyCookies, lists: c.lists,
            updateIntervalHours: c.updateIntervalHours, pageListMax: Int(c.pageListMax),
            showStats: c.showStats)
    }

    /// Reads `config.toml` again.
    public func reloadConfig() throws {
        try core { try engine.reloadConfig() }
    }

    /// The lists that are missing or older than `shields.update_interval_hours` (all with `force`).
    public func listsToDownload(force: Bool = false) -> [ShieldsListDownload] {
        engine.listsToDownload(force: force).compactMap {
            guard let url = URL(string: $0.url) else { return nil }
            return ShieldsListDownload(url: url, fileURL: URL(fileURLWithPath: $0.path))
        }
    }

    /// Some filter list text is cached (the lists were downloaded at least once).
    public func hasLists() -> Bool { engine.hasLists() }

    /// Converts the cached lists (unless that was done for these texts) and builds the matcher.
    /// Slow the first time: call it off the main thread.
    public func prepare() throws -> [ShieldsRuleSet] {
        try core { try engine.prepare() }.map {
            let family: ShieldsRuleFamily =
                switch $0.family {
                case .network: .network
                case .networkFirstParty: .networkFirstParty
                case .cosmetic: .cosmetic
                case .cookies: .cookies
                }
            return ShieldsRuleSet(
                identifier: $0.identifier, family: family, ruleCount: Int($0.ruleCount),
                fileURL: URL(fileURLWithPath: $0.path))
        }
    }

    /// The site key of an address (its host without `www.`).
    public func siteKey(_ url: URL) -> String? { engine.siteKey(url: url.absoluteString) }

    /// The level on the page's site (its own, else the default).
    public func level(for url: URL) -> ShieldLevel { ShieldLevel(engine.level(pageUrl: url.absoluteString)) }

    /// The site's own level, nil when it follows the default.
    public func ownLevel(for url: URL) -> ShieldLevel? {
        engine.ownLevel(pageUrl: url.absoluteString).map(ShieldLevel.init)
    }

    /// Gives the page's site its own level (nil: back to the default).
    public func setLevel(_ level: ShieldLevel?, for url: URL) throws {
        try core { try engine.setLevel(pageUrl: url.absoluteString, level: level?.ffi) }
    }

    /// Every site that has its own level.
    public func siteLevels() -> [(host: String, level: ShieldLevel)] {
        engine.siteLevels().map { ($0.host, ShieldLevel($0.level)) }
    }

    /// `url` without click-tracking parameters; nil when there is nothing to remove or Shields is
    /// off for the site.
    public func strippedTracking(_ url: URL) -> URL? {
        engine.stripTracking(url: url.absoluteString, pageUrl: url.absoluteString).flatMap { URL(string: $0) }
    }

    public func allowNavigation(
        from: URL?, to: URL, userGesture: Bool, serverRedirect: Bool, browserInitiated: Bool
    ) -> Bool {
        engine.allowNavigation(
            from: from?.absoluteString ?? "", to: to.absoluteString, userGesture: userGesture,
            serverRedirect: serverRedirect, browserInitiated: browserInitiated)
    }

    public func allowPopup(opener: URL?, frame: URL?, url: URL, userGesture: Bool) -> Bool {
        engine.allowPopup(
            openerUrl: opener?.absoluteString ?? "", openerFrame: frame?.absoluteString,
            url: url.absoluteString, userGesture: userGesture)
    }

    /// Of the requests a page saw fail, those Shields is the reason for.
    public func classifyBlocked(pageURL: URL, requests: [ShieldsFailedRequest]) -> [ShieldsBlockedRequest] {
        engine.classifyBlocked(
            pageUrl: pageURL.absoluteString,
            requests: requests.map { ReportedRequest(url: $0.url, kind: $0.kind) }
        ).map { ShieldsBlockedRequest(url: $0.url, host: $0.host) }
    }

    /// Adds blocked requests to the lifetime counter.
    @discardableResult
    public func recordBlocked(_ count: Int) throws -> ShieldsCounters {
        ShieldsCounters(try core { try engine.recordBlocked(count: UInt64(max(0, count))) })
    }

    public func totals() throws -> ShieldsCounters {
        ShieldsCounters(try core { try engine.totals() })
    }
}
