import AxionKit
import AxionUI
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers
import XCTest

/// The start page's logic: settings, wallpaper choice, top sites, tile layout, the privacy slot,
/// and the store with a temp profile (adding and removing a photo, saving the switches).
@MainActor
final class StartPageTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-startpage-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func item(_ url: String, visits: Int, daysAgo: Double = 1) -> HistoryItem {
        HistoryItem(url: url, title: "", visitCount: visits, lastVisit: Date().addingTimeInterval(-daysAgo * 86_400))
    }

    // MARK: Config

    func testConfigDefaultsAndValues() {
        XCTAssertEqual(StartPageConfig(values: [:]), StartPageConfig())
        let config = StartPageConfig(values: [
            "home.show_top_sites": .bool(false), "home.top_sites_count": .int(8),
            "home.show_reading_list": .bool(true), "home.background": .string("bg-1.jpg"),
            "home.background_dim": .float(3), "home.bookmark_count": .int(-4),
        ])
        XCTAssertFalse(config.showTopSites)
        XCTAssertEqual(config.topSitesCount, 8)
        XCTAssertTrue(config.showReadingList)
        XCTAssertEqual(config.background, "bg-1.jpg")
        XCTAssertEqual(config.dim, 1, "dim is clamped to 0...1")
        XCTAssertEqual(config.bookmarkCount, 5, "a negative count keeps the default")
    }

    // MARK: Wallpaper choice

    func testWallpaperNamesMatchTheDesktop() {
        XCTAssertEqual(StartWallpaper.all.count, 12)
        XCTAssertEqual(StartWallpaper.all.first?.id, "axion-dawn-peaks.webp")
        XCTAssertEqual(Set(StartWallpaper.all.map(\.id)).count, 12)
    }

    func testResolveChoice() {
        XCTAssertEqual(
            WallpaperChoice.resolve(setting: "axion-snow-peaks.webp", customFiles: [], random: 0),
            .builtIn(StartWallpaper(resource: "snow-peaks")))
        XCTAssertEqual(
            WallpaperChoice.resolve(setting: "bg-1.jpg", customFiles: ["bg-1.jpg"], random: 0), .custom("bg-1.jpg"))
        // Random: "landscapes", empty and a picture that is gone all pick by the seed.
        for setting in ["landscapes", "", "bg-gone.jpg"] {
            XCTAssertEqual(
                WallpaperChoice.resolve(setting: setting, customFiles: [], random: 13),
                .builtIn(StartWallpaper.all[1]))
        }
        XCTAssertEqual(
            WallpaperChoice.resolve(setting: "landscapes", customFiles: [], random: -1),
            .builtIn(StartWallpaper.all[11]))
        XCTAssertNil(WallpaperChoice.custom("x").credit)
    }

    // MARK: Top sites

    func testTopSitesRanking() {
        let history = [
            item("https://www.example.com/a", visits: 3),
            item("https://example.com/b", visits: 4),
            item("https://news.site.co.uk/x", visits: 5),
            item("https://old.example.org/", visits: 50, daysAgo: 400),
            item("ftp://files.example.net/", visits: 9),
            item("https://other.dev/", visits: 5, daysAgo: 0.5),
        ]
        let sites = TopSites.rank(history, windowDays: 90, limit: 10)
        XCTAssertEqual(sites.map(\.url), ["https://example.com/", "https://other.dev/", "https://news.site.co.uk/"])
        XCTAssertEqual(sites.map(\.title), ["Example", "Other", "Site"])
        XCTAssertEqual(sites.first?.visits, 7)
        XCTAssertEqual(TopSites.rank(history, windowDays: 90, limit: 1).count, 1)
        XCTAssertTrue(TopSites.rank(history, windowDays: 90, limit: 0).isEmpty)
        // Window 0: all of the history counts.
        XCTAssertEqual(TopSites.rank(history, windowDays: 0, limit: 10).first?.url, "https://old.example.org/")
    }

    func testSiteNames() {
        XCTAssertEqual(TopSites.siteName(host: "github.com"), "Github")
        XCTAssertEqual(TopSites.siteName(host: "bbc.co.uk"), "Bbc")
        XCTAssertEqual(TopSites.siteName(host: "localhost"), "Localhost")
    }

    // MARK: Layout

    func testSectionsNeedSwitchAndData() {
        var config = StartPageConfig()
        config.showReadingList = true
        let summary = PrivacySummary(trackersBlocked: 1, bytesSaved: 2, secondsSaved: 3)
        XCTAssertEqual(
            StartPageLayout.sections(config, topSites: 3, bookmarks: 2, unreadReadingList: 1, summary: nil),
            [.topSites, .favorites, .readingList], "no counter, no privacy card, whatever show_stats says")
        XCTAssertEqual(
            StartPageLayout.sections(config, topSites: 3, bookmarks: 0, unreadReadingList: 0, summary: summary),
            [.privacySummary, .topSites])
        config.showStats = false
        config.showTopSites = false
        XCTAssertEqual(
            StartPageLayout.sections(config, topSites: 3, bookmarks: 2, unreadReadingList: 0, summary: summary),
            [.favorites])
    }

    func testTileColumnsAndShowMore() {
        XCTAssertEqual(StartPageLayout.columns(width: 342, tile: 84, spacing: 12), 3)
        XCTAssertEqual(StartPageLayout.columns(width: 0, tile: 84, spacing: 12), 1)
        XCTAssertEqual(StartPageLayout.columns(width: 700, tile: 84, spacing: 12), 7)
        // 5 sites wanted, 3 fit a row: collapsed shows 3, expanded all 5 (up to 24).
        func shown(_ total: Int, _ columns: Int, _ expanded: Bool) -> Int {
            StartPageLayout.visibleCount(
                total: total, columns: columns, limit: 5, expandedLimit: 24, expanded: expanded)
        }
        XCTAssertEqual(shown(20, 3, false), 3)
        XCTAssertEqual(shown(20, 8, false), 5)
        XCTAssertEqual(shown(20, 8, true), 20)
        XCTAssertEqual(shown(2, 8, false), 2)
        XCTAssertTrue(StartPageLayout.hasMore(total: 20, columns: 8, limit: 5, expandedLimit: 24))
        XCTAssertFalse(StartPageLayout.hasMore(total: 2, columns: 8, limit: 5, expandedLimit: 24))
    }

    // MARK: Store

    private func makeProfile() throws -> AxionProfile {
        try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
    }

    /// A small PNG made with ImageIO, for the photo import.
    private func pngData(width: Int, height: Int) throws -> Data {
        let space = CGColorSpaceCreateDeviceRGB()
        let context = try XCTUnwrap(
            CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(CGColor(red: 0.2, green: 0.5, blue: 0.8, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        let image = try XCTUnwrap(context.makeImage())
        let data = NSMutableData()
        let destination = try XCTUnwrap(CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(destination, image, nil)
        XCTAssertTrue(CGImageDestinationFinalize(destination))
        return data as Data
    }

    func testStoreSavesSwitchesThroughTheCore() throws {
        let profile = try makeProfile()
        let store = StartPageStore(profile: profile)
        XCTAssertTrue(store.config.showTopSites)
        store.setBool("home.show_top_sites", false)
        store.setBool("home.show_reading_list", true)
        XCTAssertFalse(store.config.showTopSites)
        let again = StartPageStore(profile: profile)
        XCTAssertFalse(again.config.showTopSites, "saved to config.toml")
        XCTAssertTrue(again.config.showReadingList)
        XCTAssertNil(store.privacySummary, "no counter yet: the card stays hidden")
    }

    func testImportPhotoAndRemoveIt() throws {
        let store = StartPageStore(profile: try makeProfile())
        XCTAssertTrue(store.customFiles.isEmpty)
        try store.importPhoto(try pngData(width: 40, height: 30))
        let name = try XCTUnwrap(store.customFiles.first)
        XCTAssertTrue(name.hasPrefix("bg-") && name.hasSuffix(".jpg"))
        XCTAssertEqual(store.config.background, name, "the added photo is selected")
        XCTAssertEqual(store.choice(random: 0), .custom(name))
        let file = try XCTUnwrap(store.fileURL(custom: name))
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path))
        store.removeCustom(name)
        XCTAssertTrue(store.customFiles.isEmpty)
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
        XCTAssertEqual(store.config.background, "landscapes", "back to the random wallpapers")
    }

    func testImportRefusesNonImagesAndTooMany() throws {
        let store = StartPageStore(profile: try makeProfile())
        XCTAssertThrowsError(try store.importPhoto(Data("not a picture".utf8))) {
            XCTAssertEqual($0 as? StartPageError, .unreadable)
        }
        store.setCount("home.max_backgrounds", 1)
        try store.importPhoto(try pngData(width: 8, height: 8))
        XCTAssertThrowsError(try store.importPhoto(try pngData(width: 8, height: 8))) {
            XCTAssertEqual($0 as? StartPageError, .tooMany)
        }
    }

    func testBuiltInWallpapersAreBundled() async throws {
        let store = StartPageStore(profile: nil)
        for wallpaper in StartWallpaper.all {
            let image = await store.image(for: .builtIn(wallpaper), maxPixel: 200)
            XCTAssertNotNil(image, "\(wallpaper.id) is in the bundle and decodes")
        }
    }

    func testTopSitesFromTheProfileHistory() throws {
        let profile = try makeProfile()
        try profile.recordVisit(url: "https://example.com/a", title: "A")
        try profile.recordVisit(url: "https://example.com/b", title: "B")
        try profile.recordVisit(url: "https://rust-lang.org/", title: "Rust")
        let store = StartPageStore(profile: profile)
        XCTAssertEqual(store.topSites.first?.url, "https://example.com/")
        XCTAssertEqual(store.topSites.count, 2)
    }

    // MARK: Editing the tiles

    private func site(_ host: String) -> TopSite {
        TopSite(url: "https://\(host)/", title: host, visits: 1)
    }

    private func pin(_ host: String, _ position: Int) -> TopSiteOverride {
        TopSiteOverride(host: host, url: "https://\(host)/", title: host.capitalized, position: position, hidden: false)
    }

    func testPinnedSitesComeFirstInTheirOrderAndRemovedOnesAreGone() {
        let ranked = [site("a.com"), site("b.com"), site("c.com")]
        let overrides = [
            pin("c.com", 1), pin("d.org", 0),
            TopSiteOverride(host: "a.com", url: "", title: "", position: 0, hidden: true),
        ]
        let shown = TopSites.applying(overrides, to: ranked, key: { $0 })
        XCTAssertEqual(shown.map(\.url), ["https://d.org/", "https://c.com/", "https://b.com/"])
    }

    func testAPinnedSiteIsNotListedTwice() {
        let shown = TopSites.applying([pin("a.com", 0)], to: [site("a.com"), site("b.com")], key: { $0 })
        XCTAssertEqual(shown.map(\.url), ["https://a.com/", "https://b.com/"])
    }

    func testTheKeyMatchesSitesOfTheSameDomain() {
        // `news.example.com` is ranked, the user removed `example.com`: the key is the domain.
        let key: (String) -> String = { $0.hasSuffix("example.com") ? "example.com" : $0 }
        let hidden = TopSiteOverride(host: "example.com", url: "", title: "", position: 0, hidden: true)
        let shown = TopSites.applying([hidden], to: [site("news.example.com"), site("b.com")], key: key)
        XCTAssertEqual(shown.map(\.url), ["https://b.com/"])
    }

    func testAPinWithoutAnAddressOpensItsHost() {
        let bare = TopSiteOverride(host: "x.org", url: "", title: "", position: 0, hidden: false)
        let shown = TopSites.applying([bare], to: [], key: { $0 })
        XCTAssertEqual(shown.first?.url, "https://x.org/")
        XCTAssertEqual(shown.first?.title, "X")
    }

    func testMovingATileToAnothersPlace() {
        let sites = [site("a.com"), site("b.com"), site("c.com")]
        XCTAssertEqual(
            TopSites.moving(sites, url: "https://c.com/", before: "https://a.com/").map(\.title),
            ["c.com", "a.com", "b.com"])
        XCTAssertEqual(
            TopSites.moving(sites, url: "https://a.com/", before: "https://c.com/").map(\.title),
            ["b.com", "c.com", "a.com"])
        XCTAssertEqual(TopSites.moving(sites, url: "https://a.com/", before: "https://a.com/"), sites)
        XCTAssertEqual(TopSites.moving(sites, url: "https://zzz.com/", before: "https://a.com/"), sites)
    }

    func testTheHostDropsWww() {
        XCTAssertEqual(TopSites.host(of: "https://www.Example.com/x"), "example.com")
        XCTAssertNil(TopSites.host(of: "not a url"))
    }

    func testRemovingAndRestoringATileThroughTheProfile() throws {
        let profile = try makeProfile()
        try profile.recordVisit(url: "https://example.com/a", title: "A")
        try profile.recordVisit(url: "https://rust-lang.org/", title: "Rust")
        let store = StartPageStore(profile: profile)
        XCTAssertEqual(store.topSites.count, 2)
        let first = try XCTUnwrap(store.topSites.first)
        store.removeTopSite(first)
        XCTAssertEqual(store.topSites.count, 1)
        XCTAssertEqual(store.removedTopSiteCount, 1)
        store.restoreRemovedTopSites()
        XCTAssertEqual(store.topSites.count, 2)
        XCTAssertEqual(store.removedTopSiteCount, 0)
    }

    func testReorderingPinsTheRowInTheNewOrder() throws {
        let profile = try makeProfile()
        try profile.recordVisit(url: "https://example.com/a", title: "A")
        try profile.recordVisit(url: "https://example.com/b", title: "B")
        try profile.recordVisit(url: "https://rust-lang.org/", title: "Rust")
        let store = StartPageStore(profile: profile)
        let urls = store.topSites.map(\.url)
        XCTAssertEqual(urls.count, 2)
        store.moveTopSite(url: urls[1], before: urls[0])
        XCTAssertEqual(store.topSites.map(\.url), [urls[1], urls[0]])
        store.beginEditingTiles()
        XCTAssertTrue(store.editsTiles)
        store.endEditingTiles()
        XCTAssertFalse(store.editsTiles)
    }
}
