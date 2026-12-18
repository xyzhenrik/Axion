import AxionKit
import CoreGraphics
import Foundation
import ImageIO
import Observation
import UniformTypeIdentifiers

/// Why a photo could not be added as a start page background.
public enum StartPageError: Error, Equatable {
    case tooMany
    case unreadable
    case notSaved
}

/// The start page's state: the `home.*` settings (read and saved through the core, the same
/// `config.toml` as the desktop's start page), the pictures the user added, and the top sites.
///
/// Added pictures live in the profile at `home/backgrounds/` (the desktop's directory; names
/// start with `bg-`), downscaled to at most 3072 px on the long side and stored as JPEG so a
/// 48 MP photo does not fill the phone. Axion's own wallpapers are in the app bundle
/// (`Resources/Wallpapers`).
@MainActor
@Observable
public final class StartPageStore {
    public private(set) var config = StartPageConfig()
    /// File names of the added pictures, oldest first.
    public private(set) var customFiles: [String] = []
    public private(set) var topSites: [TopSite] = []
    /// The tiles are being edited (Mac): they wiggle, show a remove badge and can be reordered.
    public private(set) var editsTiles = false
    /// How many removed sites "Restore Removed Sites" would bring back.
    public private(set) var removedTopSiteCount = 0
    /// The privacy summary card's numbers: Shields' lifetime counters (nil without Shields, then
    /// the card is not drawn). Setting it overrides them (screenshots, tests).
    public var privacySummary: PrivacySummary? {
        get { summaryOverride ?? shields?.summary }
        set { summaryOverride = newValue }
    }
    @ObservationIgnored private var summaryOverride: PrivacySummary? = nil
    /// The profile's Shields, where the numbers come from.
    @ObservationIgnored private let shields: ShieldsController?
    /// The last failure (a setting that could not be saved, a photo that could not be added).
    public var lastError: StartPageError? = nil

    @ObservationIgnored private let profile: AxionProfile?
    @ObservationIgnored private var settings: AxionSettings?
    /// The picture last decoded for the page, by choice and size, so a new start page tab does
    /// not decode it again.
    @ObservationIgnored private var decoded: [(key: String, image: CGImage)] = []
    /// Pictures kept (the shown start page and the cards of the tab overview use different ones).
    private static let decodedKept = 6

    /// The longest side of the added pictures (px).
    public static let maxPhotoEdge = 3072
    /// The most sites "Show More" reveals.
    public static let expandedTopSites = 24

    public init(profile: AxionProfile?, shields: ShieldsController? = nil) {
        self.profile = profile
        self.shields = shields
        settings = profile.flatMap { try? AxionSettings(configDirectory: $0.configDirectory) }
        refresh()
    }

    /// The directory of the added pictures (nil without a profile).
    public var backgroundsDirectory: URL? {
        profile?.profileDirectory.appendingPathComponent("home/backgrounds", isDirectory: true)
    }

    /// Reads the settings again (Settings or the desktop may have changed them), lists the added
    /// pictures and ranks the top sites.
    public func refresh() {
        refreshSettings()
        if let profile, let history = try? profile.recentHistory(limit: 1000) {
            let ranked = TopSites.rank(history, windowDays: config.topSitesWindowDays, limit: Self.expandedTopSites)
            let overrides = (try? profile.topSiteOverrides()) ?? []
            noteRemoved(overrides)
            setTopSites(
                Array(
                    TopSites.applying(overrides, to: ranked, key: { profile.topSiteKey(of: $0) })
                        .prefix(Self.expandedTopSites)))
        }
    }

    private func noteRemoved(_ overrides: [TopSiteOverride]) {
        let count = overrides.filter(\.hidden).count
        if count != removedTopSiteCount { removedTopSiteCount = count }
    }

    /// `refresh()` for a start page that appears: the settings at once, the top sites (a
    /// thousand history rows read through the core and ranked) off the main thread, so the page
    /// appearing (a new tab, Back to the start page, the overview closing onto one) does not wait
    /// for the database. Only what changed is written, so an unchanged page does not redraw.
    public func refreshInBackground() {
        refreshSettings()
        guard let profile else { return }
        rankGeneration += 1
        let generation = rankGeneration
        let windowDays = config.topSitesWindowDays
        let limit = Self.expandedTopSites
        Task.detached(priority: .utility) { [weak self] in
            guard let history = try? profile.recentHistory(limit: 1000) else { return }
            let ranked = TopSites.rank(history, windowDays: windowDays, limit: limit)
            let overrides = (try? profile.topSiteOverrides()) ?? []
            let shown = Array(
                TopSites.applying(overrides, to: ranked, key: { profile.topSiteKey(of: $0) }).prefix(limit))
            await self?.ranked(shown, overrides: overrides, generation: generation)
        }
    }

    /// Orders the background rankings: only the newest one's result is kept.
    @ObservationIgnored private var rankGeneration = 0

    private func ranked(_ sites: [TopSite], overrides: [TopSiteOverride], generation: Int) {
        guard generation == rankGeneration else { return }
        noteRemoved(overrides)
        setTopSites(sites)
    }

    // MARK: Editing the tiles (Mac)

    public func beginEditingTiles() {
        editsTiles = true
    }

    public func endEditingTiles() {
        editsTiles = false
    }

    /// Removes a site from the Favourites row (it stays out until restored).
    public func removeTopSite(_ site: TopSite) {
        guard let profile, let host = TopSites.host(of: site.url) else { return }
        do {
            try profile.hideTopSite(host: host)
            lastError = nil
        } catch {
            lastError = .notSaved
        }
        refresh()
    }

    /// Moves the tile at `url` to where the tile at `target` is. The row is pinned in its new
    /// order (pinned sites come first, in their order), as the desktop's start page does.
    public func moveTopSite(url: String, before target: String) {
        guard let profile else { return }
        let order = TopSites.moving(topSites, url: url, before: target)
        guard order != topSites else { return }
        do {
            for site in order {
                guard let host = TopSites.host(of: site.url) else { continue }
                try profile.unpinTopSite(host: host)
            }
            for site in order {
                guard let host = TopSites.host(of: site.url) else { continue }
                try profile.pinTopSite(host: host, url: site.url, title: site.title)
            }
            lastError = nil
        } catch {
            lastError = .notSaved
        }
        refresh()
    }

    /// Brings back every removed site.
    public func restoreRemovedTopSites() {
        guard let profile else { return }
        do {
            try profile.restoreHiddenTopSites()
            lastError = nil
        } catch {
            lastError = .notSaved
        }
        refresh()
    }

    private func setTopSites(_ sites: [TopSite]) {
        rankGeneration += 1
        if sites != topSites { topSites = sites }
    }

    private func refreshSettings() {
        shields?.refreshTotals()
        if let settings {
            _ = try? settings.reload()
            let next = StartPageConfig(values: settings.values())
            if next != config { config = next }
        }
        let files = listCustomFiles()
        if files != customFiles { customFiles = files }
    }

    // MARK: Settings

    /// Sets and saves a switch (`home.show_top_sites`, ...).
    public func setBool(_ key: String, _ on: Bool) {
        save(key, .bool(on))
    }

    public func setNumber(_ key: String, _ value: Double) {
        save(key, .float(value))
    }

    /// Sets and saves a whole number (`home.max_backgrounds`, ...).
    public func setCount(_ key: String, _ value: Int) {
        save(key, .int(Int64(value)))
    }

    public func select(background name: String) {
        save("home.background", .string(name))
    }

    private func save(_ key: String, _ value: SchemaValue) {
        guard let settings else { return }
        do {
            try settings.set(key, value)
            try settings.save()
            lastError = nil
        } catch {
            lastError = .notSaved
        }
        let next = StartPageConfig(values: settings.values())
        if next != config { config = next }
    }

    // MARK: Pictures

    /// What the page shows now; `random` picks the built-in one for "landscapes".
    public func choice(random: Int) -> WallpaperChoice {
        WallpaperChoice.resolve(setting: config.background, customFiles: customFiles, random: random)
    }

    /// The file of an added picture.
    public func fileURL(custom name: String) -> URL? {
        backgroundsDirectory?.appendingPathComponent(name)
    }

    /// Adds a photo (any format ImageIO reads) and selects it.
    public func importPhoto(_ data: Data) throws {
        guard let directory = backgroundsDirectory else { throw StartPageError.notSaved }
        guard customFiles.count < max(1, config.maxBackgrounds) else {
            lastError = .tooMany
            throw StartPageError.tooMany
        }
        guard let image = WallpaperImages.image(data: data, maxPixel: Self.maxPhotoEdge),
            let jpeg = WallpaperImages.jpeg(image, quality: 0.85)
        else {
            lastError = .unreadable
            throw StartPageError.unreadable
        }
        let name = "bg-" + UUID().uuidString.lowercased() + ".jpg"
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try jpeg.write(to: directory.appendingPathComponent(name), options: .atomic)
        } catch {
            lastError = .notSaved
            throw StartPageError.notSaved
        }
        lastError = nil
        customFiles = listCustomFiles()
        select(background: name)
    }

    /// Deletes an added picture; when it was the selected one the page goes back to the random
    /// built-in wallpapers.
    public func removeCustom(_ name: String) {
        guard customFiles.contains(name), let url = fileURL(custom: name) else { return }
        try? FileManager.default.removeItem(at: url)
        customFiles = listCustomFiles()
        if config.background == name { select(background: "landscapes") }
    }

    private func listCustomFiles() -> [String] {
        guard let directory = backgroundsDirectory,
            let names = try? FileManager.default.contentsOfDirectory(atPath: directory.path)
        else { return [] }
        let kept = names.filter { $0.hasPrefix("bg-") && !$0.hasSuffix(".tmp") }
        // Oldest first by modification date (the names are random).
        func date(_ name: String) -> Date {
            let path = directory.appendingPathComponent(name).path
            let attributes = try? FileManager.default.attributesOfItem(atPath: path)
            return (attributes?[.modificationDate] as? Date) ?? .distantPast
        }
        return kept.sorted { (date($0), $0) < (date($1), $1) }
    }

    private func cacheKey(for choice: WallpaperChoice, maxPixel: Int) -> String {
        switch choice {
        case .builtIn(let wallpaper): return wallpaper.id + "@\(maxPixel)"
        case .custom(let name): return name + "@\(maxPixel)"
        }
    }

    /// The picture of `choice` if it was decoded before: a start page that appears again shows
    /// it in its first frame (no dark frame while it loads again).
    public func cachedImage(for choice: WallpaperChoice, maxPixel: Int) -> CGImage? {
        let key = cacheKey(for: choice, maxPixel: maxPixel)
        return decoded.first { $0.key == key }?.image
    }

    /// The picture of `choice`, decoded down to `maxPixel` on its long side.
    public func image(for choice: WallpaperChoice, maxPixel: Int) async -> CGImage? {
        let key = cacheKey(for: choice, maxPixel: maxPixel)
        if let known = cachedImage(for: choice, maxPixel: maxPixel) { return known }
        let url: URL?
        switch choice {
        case .builtIn(let wallpaper): url = StartWallpaperFiles.url(for: wallpaper)
        case .custom(let name): url = fileURL(custom: name)
        }
        guard let url else { return nil }
        let image = await Task.detached(priority: .userInitiated) {
            WallpaperImages.image(url: url, maxPixel: maxPixel)
        }.value
        if let image {
            decoded.removeAll { $0.key == key }
            decoded.append((key, image))
            if decoded.count > Self.decodedKept { decoded.removeFirst() }
        }
        return image
    }
}

/// Where Axion's own wallpapers are.
enum StartWallpaperFiles {
    /// The SwiftPM resource bundle of this target. The generated `Bundle.module` looks next to
    /// the app bundle, which a signed `.app` does not allow, so the places an app keeps it
    /// (`Contents/Resources` on the Mac, the app's root on iOS) are tried first.
    private static let bundle: Bundle? = {
        let name = "Axion_AxionUI.bundle"
        for base in [Bundle.main.resourceURL, Bundle.main.bundleURL] {
            if let base, let found = Bundle(url: base.appendingPathComponent(name)) { return found }
        }
        return nil
    }()

    static func url(for wallpaper: StartWallpaper) -> URL? {
        let file: (Bundle) -> URL? = {
            $0.url(forResource: wallpaper.resource, withExtension: "webp", subdirectory: "Wallpapers")
        }
        if let bundle, let url = file(bundle) { return url }
        // Tests and `swift run` find the bundle through the generated accessor.
        return file(Bundle.module)
    }
}

/// Decoding and encoding with ImageIO (no UIKit or AppKit, so macOS and iOS share it).
enum WallpaperImages {
    private static func options(_ maxPixel: Int) -> CFDictionary {
        [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixel,
        ] as CFDictionary
    }

    static func image(url: URL, maxPixel: Int) -> CGImage? {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        return decode(source, maxPixel: maxPixel)
    }

    static func image(data: Data, maxPixel: Int) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        return decode(source, maxPixel: maxPixel)
    }

    /// Decodes at most `maxPixel` on the long side, never larger than the picture itself.
    private static func decode(_ source: CGImageSource, maxPixel: Int) -> CGImage? {
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let width = (properties?[kCGImagePropertyPixelWidth] as? Int) ?? maxPixel
        let height = (properties?[kCGImagePropertyPixelHeight] as? Int) ?? maxPixel
        let edge = max(1, min(maxPixel, max(width, height)))
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options(edge))
    }

    static func jpeg(_ image: CGImage, quality: Double) -> Data? {
        let data = NSMutableData()
        guard
            let destination = CGImageDestinationCreateWithData(
                data, UTType.jpeg.identifier as CFString, 1, nil)
        else { return nil }
        CGImageDestinationAddImage(
            destination, image, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
        guard CGImageDestinationFinalize(destination) else { return nil }
        return data as Data
    }
}
