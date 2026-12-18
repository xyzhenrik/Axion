import AxionFFI
import Foundation

/// A site the user pinned to, or removed from, the start page's top sites (the desktop's own
/// table, so both browsers show the same Favourites).
public struct TopSiteOverride: Equatable, Sendable {
    /// The registrable domain (`example.com`).
    public let host: String
    public let url: String
    public let title: String
    /// Order among the pinned sites.
    public let position: Int
    /// Removed: never listed from history again (until restored).
    public let hidden: Bool

    public init(host: String, url: String, title: String, position: Int, hidden: Bool) {
        self.host = host
        self.url = url
        self.title = title
        self.position = position
        self.hidden = hidden
    }
}

extension AxionProfile {
    /// The pinned and removed top sites, pinned ones in their order.
    public func topSiteOverrides() throws -> [TopSiteOverride] {
        try core { try profile.topSiteOverrides() }.map {
            TopSiteOverride(host: $0.host, url: $0.url, title: $0.title, position: Int($0.position), hidden: $0.hidden)
        }
    }

    /// The key a site is pinned or removed under (its registrable domain).
    public func topSiteKey(of host: String) -> String {
        profile.topSiteKey(host: host)
    }

    /// Pins a site (an existing pin keeps its place; new pins go last).
    public func pinTopSite(host: String, url: String, title: String) throws {
        try core { try profile.pinTopSite(host: host, url: url, title: title) }
    }

    /// Removes a site from the top sites (and unpins it).
    public func hideTopSite(host: String) throws {
        try core { try profile.hideTopSite(host: host) }
    }

    /// Unpins a site (it may still show from history).
    public func unpinTopSite(host: String) throws {
        try core { try profile.unpinTopSite(host: host) }
    }

    /// Brings back every removed site.
    public func restoreHiddenTopSites() throws {
        try core { try profile.restoreHiddenTopSites() }
    }
}
