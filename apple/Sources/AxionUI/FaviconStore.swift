import AxionKit
import Foundation
import Observation
import SwiftUI

#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

/// The site icons of every window, by site (`FaviconKey`: the host without `www.`). An icon
/// comes from the memory cache, the disk cache (Caches/Axion/Favicons) or the network: the
/// icons a loaded page declares (`<link rel="icon">`, Apple touch icons), else the site's
/// `/apple-touch-icon.png` and `/favicon.ico`. Requests use an ephemeral session (no cookies,
/// no shared cache). Icons of private tabs stay in memory only.
@MainActor
@Observable
public final class FaviconStore {
    public static let shared = FaviconStore()

    private enum Limits {
        /// Icon files kept on disk (the oldest go first).
        static let maxFiles = 600
        /// A bigger response is not an icon.
        static let maxBytes = 1_000_000
        /// Seconds per request.
        static let timeout: TimeInterval = 10
    }

    /// The icons, one observed slot per site (`ImageSlot`): an icon that arrives redraws the
    /// views showing that site, not every icon on screen (a start page full of tiles redrew all
    /// of them for each icon that came in).
    @ObservationIgnored private var slots: [String: ImageSlot] = [:]
    /// Sites whose icon could not be found in this launch (asked again only after a visit).
    @ObservationIgnored private var missing: Set<String> = []
    @ObservationIgnored private var inFlight: Set<String> = []
    /// Links a page declared while its site's fallback lookup was still running.
    @ObservationIgnored private var waitingLinks: [String: (links: [FaviconLink], isPrivate: Bool)] = [:]
    private let files = ImageFileCache.inCaches("Favicons", maxFiles: Limits.maxFiles)
    private let session: URLSession

    init() {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = Limits.timeout
        configuration.httpCookieAcceptPolicy = .never
        configuration.httpShouldSetCookies = false
        session = URLSession(configuration: configuration)
        files?.prune()
    }

    /// The icon of `pageURL`'s site, if it is loaded (observed: a view showing it updates when
    /// it arrives).
    public func image(for pageURL: URL?) -> PlatformImage? {
        guard let pageURL, let key = FaviconKey.key(for: pageURL) else { return nil }
        return slot(key).image
    }

    /// The site's slot, made on first use (from a view's body too: the dictionary is not observed).
    private func slot(_ key: String) -> ImageSlot {
        if let slot = slots[key] { return slot }
        let slot = ImageSlot()
        slots[key] = slot
        return slot
    }

    /// Whether the site's icon is in memory already.
    public func hasIcon(for pageURL: URL) -> Bool {
        FaviconKey.key(for: pageURL).map { slots[$0]?.image != nil } ?? false
    }

    /// Whether sites that were not visited in this launch (bookmarks, history, start page
    /// tiles) are asked for their icon (`home.fetch_missing_site_icons`, as on the desktop).
    /// Off: they show an icon from the caches only, else the globe.
    public var fetchesUnvisitedSites = true

    /// Finds the icon of `pageURL`'s site unless it is known. `visited`: a tab has just loaded
    /// the page, `links` are the icons it declares; a private tab's icon is not written to disk.
    public func load(for pageURL: URL, isPrivate: Bool, links: [FaviconLink] = [], visited: Bool = false) {
        guard let key = FaviconKey.key(for: pageURL), slots[key]?.image == nil else { return }
        if inFlight.contains(key) {
            if visited { waitingLinks[key] = (links, isPrivate) }
            return
        }
        if !visited && missing.contains(key) { return }
        let fileName = FaviconKey.fileName(for: key)
        if let data = files?.read(fileName), let image = PlatformImage(data: data) {
            slot(key).image = image
            return
        }
        guard visited || fetchesUnvisitedSites else { return }
        let candidates = FaviconKey.candidates(for: pageURL, links: links)
        guard !candidates.isEmpty else { return }
        inFlight.insert(key)
        let urlSession = self.session
        Task { [weak self] in
            let data = await Self.fetchFirstImage(candidates, session: urlSession)
            self?.finish(key: key, pageURL: pageURL, data: data, isPrivate: isPrivate)
        }
    }

    private func finish(key: String, pageURL: URL, data: Data?, isPrivate: Bool) {
        inFlight.remove(key)
        if let data, let image = PlatformImage(data: data) {
            slot(key).image = image
            missing.remove(key)
            waitingLinks[key] = nil
            if !isPrivate { files?.write(data, as: FaviconKey.fileName(for: key)) }
            return
        }
        missing.insert(key)
        if let waiting = waitingLinks.removeValue(forKey: key), !waiting.links.isEmpty {
            load(for: pageURL, isPrivate: waiting.isPrivate, links: waiting.links, visited: true)
        }
    }

    /// The first candidate that answers with a picture the platform can decode.
    nonisolated private static func fetchFirstImage(_ candidates: [URL], session: URLSession) async -> Data? {
        for url in candidates {
            guard !Task.isCancelled else { return nil }
            guard let answer = try? await session.data(from: url) else { continue }
            let (data, response) = answer
            if let http = response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) { continue }
            guard !data.isEmpty, data.count <= Limits.maxBytes, let image = PlatformImage(data: data),
                image.size.width > 0, image.size.height > 0
            else { continue }
            return data
        }
        return nil
    }
}

/// A site's icon: the real one once it is loaded; until then (or when the site has none, or
/// the network is off) the globe symbol. Starts the lookup when it appears.
public struct FaviconView: View {
    let pageURL: URL?
    let size: CGFloat
    let isPrivate: Bool

    public init(url: URL?, size: CGFloat, isPrivate: Bool = false) {
        pageURL = url
        self.size = size
        self.isPrivate = isPrivate
    }

    public init(address: String, size: CGFloat) {
        self.init(url: URL(string: address), size: size)
    }

    public var body: some View {
        ZStack {
            if let image = FaviconStore.shared.image(for: pageURL) {
                Image(platformImage: image)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .clipShape(RoundedRectangle(cornerRadius: size * 0.2, style: .continuous))
            } else {
                Image(systemName: "globe")
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .fontWeight(.light)
                    .foregroundStyle(.secondary)
                    .padding(size * 0.06)
            }
        }
        .frame(width: size, height: size)
        .task(id: pageURL) {
            if let pageURL { FaviconStore.shared.load(for: pageURL, isPrivate: isPrivate) }
        }
        .accessibilityHidden(true)
    }
}

extension PlatformImage {
    /// The longest side in pixels (a 16 px favicon is drawn small, a touch icon fills a tile).
    var pixelSide: CGFloat {
        #if os(macOS)
            let side = representations.map { CGFloat(max($0.pixelsWide, $0.pixelsHigh)) }.max() ?? 0
            return side > 0 ? side : max(size.width, size.height)
        #else
            return max(size.width, size.height) * scale
        #endif
    }
}
