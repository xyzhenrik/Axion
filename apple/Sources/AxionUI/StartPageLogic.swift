import AxionKit
import Foundation

// The start page's pure logic (settings, wallpaper choice, top sites ranking, tile layout, the
// privacy card slot). No SwiftUI and no files, so XCTest covers it (Tests/AxionUITests).

/// One of Axion's built-in wallpapers: the same pictures and names as the desktop's
/// (`crates/axion-app/src/home/landscapes.rs`), so `home.background` means the same everywhere.
public struct StartWallpaper: Identifiable, Hashable, Sendable {
    /// The `home.background` value (`axion-dawn-peaks.webp`).
    public let id: String
    /// The file in the bundle's `Wallpapers` folder, without extension.
    public let resource: String
    /// The photographer or artist to credit, when the picture has one. Axion's wallpapers are
    /// drawn by `tools/make-wallpapers.py` (no photograph, nothing to credit), so this is nil
    /// for all of them; the start page shows the line as soon as one has a name.
    public let credit: String?

    public init(resource: String, credit: String? = nil) {
        self.resource = resource
        self.credit = credit
        id = "axion-" + resource + ".webp"
    }

    /// All wallpapers, in the order of the desktop's Settings.
    public static let all: [StartWallpaper] = [
        "dawn-peaks", "golden-dunes", "alpine-lake", "forest-mist", "aurora-night", "dusk-ridges",
        "snow-peaks", "desert-dusk", "lake-sunrise", "pine-golden", "misty-valley", "starry-lake",
    ].map { StartWallpaper(resource: $0) }

    public static func named(_ id: String) -> StartWallpaper? {
        all.first { $0.id == id }
    }
}

/// What the wallpaper shows.
public enum WallpaperChoice: Equatable, Sendable {
    case builtIn(StartWallpaper)
    /// A picture the user added (a file name in the profile's `home/backgrounds`).
    case custom(String)

    /// The `home.background` value: empty and `landscapes` mean "a random built-in one", a built-in
    /// name, or the name of an added picture (`customFiles`: the file names that exist). A name
    /// that does not exist any more falls back to the random one. `random` picks it
    /// (`random % count`), so the caller decides when a new start page gets a new picture.
    public static func resolve(setting: String, customFiles: [String], random: Int) -> WallpaperChoice {
        if let known = StartWallpaper.named(setting) { return .builtIn(known) }
        if customFiles.contains(setting) { return .custom(setting) }
        let all = StartWallpaper.all
        return .builtIn(all[((random % all.count) + all.count) % all.count])
    }

    public var credit: String? {
        if case .builtIn(let wallpaper) = self { return wallpaper.credit }
        return nil
    }
}

/// The random number each tab's start page picks its "landscapes" wallpaper with. Chosen once
/// per tab (on first use) and kept, so the start page showing again (after the tab overview, a
/// back navigation, a re-render) and its card in the tab overview all show the same picture; a
/// new tab gets a new number.
public struct WallpaperSeeds: Sendable {
    private var seeds: [UUID: Int] = [:]

    public init() {}

    /// The tab's number; `make` is asked only the first time.
    public mutating func seed(for tab: UUID, make: () -> Int) -> Int {
        if let known = seeds[tab] { return known }
        let value = make()
        seeds[tab] = value
        return value
    }

    /// The tab is closed.
    public mutating func forget(_ tab: UUID) {
        seeds[tab] = nil
    }
}

/// The start page's settings: the desktop's `home.*` keys, read from the core's values.
public struct StartPageConfig: Equatable, Sendable {
    public var showTopSites = true
    public var topSitesCount = 5
    public var topSitesWindowDays = 90
    public var showBookmarks = true
    public var bookmarkCount = 5
    public var showReadingList = false
    public var showStats = true
    public var background = "landscapes"
    public var dim = 0.2
    public var blur = 0.0
    /// The share of a tile its icon fills (`home.tile_icon_ratio`).
    public var tileIconRatio = 0.75
    public var maxBackgrounds = 24

    public init() {}

    public static let keys = [
        "home.show_top_sites", "home.top_sites_count", "home.top_sites_window_days",
        "home.show_bookmarks", "home.bookmark_count", "home.show_reading_list", "home.show_stats",
        "home.background", "home.background_dim", "home.background_blur", "home.tile_icon_ratio",
        "home.max_backgrounds",
    ]

    /// Reads the values by key (`AxionSettings.values()`); a missing or mistyped one keeps its default.
    public init(values: [String: SchemaValue]) {
        self.init()
        showTopSites = values["home.show_top_sites"]?.boolValue ?? showTopSites
        topSitesCount = Self.count(values["home.top_sites_count"], topSitesCount)
        topSitesWindowDays = Self.count(values["home.top_sites_window_days"], topSitesWindowDays)
        showBookmarks = values["home.show_bookmarks"]?.boolValue ?? showBookmarks
        bookmarkCount = Self.count(values["home.bookmark_count"], bookmarkCount)
        showReadingList = values["home.show_reading_list"]?.boolValue ?? showReadingList
        showStats = values["home.show_stats"]?.boolValue ?? showStats
        background = values["home.background"]?.stringValue ?? background
        dim = min(1, max(0, values["home.background_dim"]?.doubleValue ?? dim))
        blur = max(0, values["home.background_blur"]?.doubleValue ?? blur)
        tileIconRatio = min(1, max(0.2, values["home.tile_icon_ratio"]?.doubleValue ?? tileIconRatio))
        maxBackgrounds = Self.count(values["home.max_backgrounds"], maxBackgrounds)
    }

    private static func count(_ value: SchemaValue?, _ fallback: Int) -> Int {
        guard let raw = value?.intValue, raw >= 0, raw < 100_000 else { return fallback }
        return Int(raw)
    }
}

/// A site of the top sites row.
public struct TopSite: Identifiable, Hashable, Sendable {
    /// The site's front page (`https://example.com/`).
    public let url: String
    /// The name under the tile: the site's own label of its host, capitalised.
    public let title: String
    public let visits: Int

    public init(url: String, title: String, visits: Int) {
        self.url = url
        self.title = title
        self.visits = visits
    }

    public var id: String { url }
}

public enum TopSites {
    /// The most visited sites of `history`: visits are summed by host (a leading `www.` does not
    /// count), only pages visited within `windowDays` of `now` count (0: all), most visits
    /// first, the most recent visit breaks ties. Each site opens its front page over the scheme
    /// of its most visited page. Only http and https pages count.
    public static func rank(
        _ history: [HistoryItem], now: Date = Date(), windowDays: Int, limit: Int
    ) -> [TopSite] {
        guard limit > 0 else { return [] }
        let oldest = windowDays > 0 ? now.addingTimeInterval(-Double(windowDays) * 86_400) : .distantPast
        struct Entry {
            var visits = 0
            var last = Date.distantPast
            var scheme = "https"
            var schemeVisits = 0
            var host = ""
        }
        var byHost: [String: Entry] = [:]
        for item in history where item.lastVisit >= oldest {
            guard let url = URL(string: item.url), let scheme = url.scheme?.lowercased(),
                scheme == "http" || scheme == "https", let rawHost = url.host?.lowercased(), !rawHost.isEmpty
            else { continue }
            let host = rawHost.hasPrefix("www.") ? String(rawHost.dropFirst(4)) : rawHost
            var entry = byHost[host] ?? Entry(host: host)
            entry.visits += max(1, item.visitCount)
            entry.last = max(entry.last, item.lastVisit)
            if item.visitCount >= entry.schemeVisits {
                entry.schemeVisits = item.visitCount
                entry.scheme = scheme
            }
            byHost[host] = entry
        }
        let ranked = byHost.values.sorted {
            if $0.visits != $1.visits { return $0.visits > $1.visits }
            if $0.last != $1.last { return $0.last > $1.last }
            return $0.host < $1.host
        }
        return ranked.prefix(limit).map {
            TopSite(url: "\($0.scheme)://\($0.host)/", title: siteName(host: $0.host), visits: $0.visits)
        }
    }

    /// The host of a tile's address without a leading `www.` (nil: no host).
    public static func host(of address: String) -> String? {
        guard let host = URL(string: address)?.host?.lowercased(), !host.isEmpty else { return nil }
        return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    }

    /// `ranked` with the user's pins and removals (the core's `top_sites` table, the desktop's
    /// too): the pinned sites first in their order, the removed ones gone, the rest as ranked.
    /// `key` is the site's key in that table (its registrable domain).
    public static func applying(
        _ overrides: [TopSiteOverride], to ranked: [TopSite], key: (String) -> String
    ) -> [TopSite] {
        let hidden = Set(overrides.filter(\.hidden).map { key($0.host) })
        let pinned = overrides.filter { !$0.hidden }.sorted { $0.position < $1.position }
        let pinnedKeys = Set(pinned.map { key($0.host) })
        var out = pinned.map { pin -> TopSite in
            TopSite(
                url: pin.url.isEmpty ? "https://\(pin.host)/" : pin.url,
                title: pin.title.isEmpty ? siteName(host: pin.host) : pin.title, visits: 0)
        }
        for site in ranked {
            guard let siteHost = TopSites.host(of: site.url) else { continue }
            let siteKey = key(siteHost)
            if hidden.contains(siteKey) || pinnedKeys.contains(siteKey) { continue }
            out.append(site)
        }
        return out
    }

    /// `sites` with the tile at `url` moved to the place the tile at `target` has (the others
    /// make room: dragging a tile to the left of another puts it in front of it, to the right
    /// behind it); unchanged when either is missing or they are the same.
    public static func moving(_ sites: [TopSite], url: String, before target: String) -> [TopSite] {
        guard url != target, let from = sites.firstIndex(where: { $0.url == url }),
            let to = sites.firstIndex(where: { $0.url == target })
        else { return sites }
        var out = sites
        let moved = out.remove(at: from)
        out.insert(moved, at: to)
        return out
    }

    /// The name of a site under its tile: the last label of the host before the top level domain
    /// (and a second level `co`, `com`, `org`, `net`, `gov`, `ac`, `edu`), capitalised:
    /// `news.example.co.uk` is "Example". A host of one label stays whole.
    public static func siteName(host: String) -> String {
        var labels = host.split(separator: ".").map(String.init)
        if labels.count > 1 { labels.removeLast() }
        if labels.count > 1, ["co", "com", "org", "net", "gov", "ac", "edu"].contains(labels[labels.count - 1]) {
            labels.removeLast()
        }
        let name = labels.last ?? host
        return name.prefix(1).uppercased() + name.dropFirst()
    }
}

/// The start page's rows and how the tiles lay out.
public enum StartPageLayout {
    /// The sections of the page, top to bottom.
    public enum Section: Hashable, Sendable { case privacySummary, topSites, favorites, readingList }

    /// Which sections show: a section needs its toggle on and something to show. The privacy
    /// summary needs a real counter (`summary` non-nil), never made-up numbers.
    public static func sections(
        _ config: StartPageConfig, topSites: Int, bookmarks: Int, unreadReadingList: Int,
        summary: PrivacySummary?
    ) -> [Section] {
        var out: [Section] = []
        if config.showStats, summary != nil { out.append(.privacySummary) }
        if config.showTopSites, topSites > 0 { out.append(.topSites) }
        if config.showBookmarks, bookmarks > 0 { out.append(.favorites) }
        if config.showReadingList, unreadReadingList > 0 { out.append(.readingList) }
        return out
    }

    /// How many tiles fit a row of `width`.
    public static func columns(width: CGFloat, tile: CGFloat, spacing: CGFloat) -> Int {
        guard width > 0 else { return 1 }
        return max(1, Int(((width + spacing) / (tile + spacing)).rounded(.down)))
    }

    /// How many tiles show: one row (at most `limit`) while collapsed, up to `expandedLimit`
    /// (never fewer than `limit`) when expanded.
    public static func visibleCount(
        total: Int, columns: Int, limit: Int, expandedLimit: Int, expanded: Bool
    ) -> Int {
        if expanded { return min(total, max(limit, expandedLimit)) }
        return min(total, limit, max(1, columns))
    }

    /// Whether "Show More" has something to reveal.
    public static func hasMore(total: Int, columns: Int, limit: Int, expandedLimit: Int) -> Bool {
        visibleCount(total: total, columns: columns, limit: limit, expandedLimit: expandedLimit, expanded: true)
            > visibleCount(total: total, columns: columns, limit: limit, expandedLimit: expandedLimit, expanded: false)
    }
}

/// The numbers of the privacy summary card (trackers blocked, data and time saved).
///
/// SLOT: nothing produces this yet. `StartPageStore.privacySummary` stays nil until the
/// blocker's real counter exists (another work package); the card is not drawn while it is nil,
/// whatever `home.show_stats` says. When the counter lands, set the store's property from it
/// (a `PrivacySummary` per profile, lifetime or since a reset); `PrivacySummaryCard` renders it.
public struct PrivacySummary: Equatable, Sendable {
    public var trackersBlocked: Int
    public var bytesSaved: Int64
    public var secondsSaved: Double

    public init(trackersBlocked: Int, bytesSaved: Int64, secondsSaved: Double) {
        self.trackersBlocked = trackersBlocked
        self.bytesSaved = bytesSaved
        self.secondsSaved = secondsSaved
    }
}
