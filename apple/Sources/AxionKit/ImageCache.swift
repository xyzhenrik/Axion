import Foundation

/// A `<link rel=...>` icon a page declares (`rel` lowercased, `sizes` as written, e.g. "32x32").
public struct FaviconLink: Hashable, Sendable {
    public var rel: String
    public var href: URL
    public var sizes: String

    public init(rel: String, href: URL, sizes: String = "") {
        self.rel = rel.lowercased()
        self.href = href
        self.sizes = sizes
    }

    /// An Apple touch icon (180 px squares, the best fit for start page tiles).
    var isTouchIcon: Bool {
        rel.split(separator: " ").contains { $0.hasPrefix("apple-touch-icon") }
    }

    /// The largest side `sizes` names (0: none, or `any`).
    var largestSide: Int {
        sizes.lowercased().split(separator: " ").compactMap { size -> Int? in
            let parts = size.split(separator: "x")
            guard parts.count == 2, let width = Int(parts[0]), let height = Int(parts[1]) else { return nil }
            return max(width, height)
        }.max() ?? 0
    }

    /// Formats the image decoders of the Apple platforms cannot draw (SVG).
    var isDecodable: Bool {
        let path = href.path.lowercased()
        if path.hasSuffix(".svg") || path.hasSuffix(".svgz") { return false }
        if href.scheme == "data" { return !href.absoluteString.lowercased().hasPrefix("data:image/svg") }
        return href.scheme == "https" || href.scheme == "http"
    }
}

/// Site icons are cached per site: the host (lowercased, without `www.`) plus a port that is
/// not the scheme's default. Only web pages (http, https) have one.
public enum FaviconKey {
    public static func key(for url: URL) -> String? {
        guard let scheme = url.scheme?.lowercased(), scheme == "https" || scheme == "http",
            var host = url.host?.lowercased(), !host.isEmpty
        else { return nil }
        if host.hasPrefix("www.") { host.removeFirst(4) }
        if let port = url.port, !(scheme == "https" && port == 443), !(scheme == "http" && port == 80) {
            return "\(host):\(port)"
        }
        return host
    }

    /// The cache file of a key: the key percent-encoded (letters, digits, `.` and `-` stay),
    /// so every key has its own file and no key leaves the cache directory.
    public static func fileName(for key: String) -> String {
        var allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyz0123456789.-")
        allowed.insert(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZ")
        let encoded = key.addingPercentEncoding(withAllowedCharacters: allowed) ?? key
        // A key of only dots would name the directory itself or its parent.
        let safe = encoded.allSatisfy { $0 == "." } ? encoded.replacingOccurrences(of: ".", with: "%2E") : encoded
        return safe + ".icon"
    }

    /// Where to look for a page's icon, best first: the icons the page declares (touch icons,
    /// then the largest), then the site's `/apple-touch-icon.png` and `/favicon.ico`. SVG icons
    /// are left out (no decoder); duplicates appear once.
    public static func candidates(for pageURL: URL, links: [FaviconLink] = []) -> [URL] {
        let declared = links.enumerated()
            .filter { $0.element.isDecodable }
            .sorted { a, b in
                if a.element.isTouchIcon != b.element.isTouchIcon { return a.element.isTouchIcon }
                if a.element.largestSide != b.element.largestSide {
                    return a.element.largestSide > b.element.largestSide
                }
                return a.offset < b.offset
            }
            .map(\.element.href)
        var fallbacks: [URL] = []
        if key(for: pageURL) != nil, var root = URLComponents(url: pageURL, resolvingAgainstBaseURL: false) {
            root.user = nil
            root.password = nil
            root.query = nil
            root.fragment = nil
            for path in ["/apple-touch-icon.png", "/favicon.ico"] {
                root.path = path
                if let url = root.url { fallbacks.append(url) }
            }
        }
        var seen = Set<URL>()
        return (declared + fallbacks).filter { seen.insert($0).inserted }
    }
}

/// Tab thumbnails on disk are found by the page's address (without the fragment): a tab that
/// shows the same page after a relaunch gets its picture at once.
public enum ThumbnailKey {
    public static func fileName(for url: URL) -> String? {
        guard let scheme = url.scheme?.lowercased(), ["https", "http", "file"].contains(scheme),
            var parts = URLComponents(url: url, resolvingAgainstBaseURL: false)
        else { return nil }
        parts.fragment = nil
        guard let address = parts.url?.absoluteString else { return nil }
        return hexHash(address) + ".jpg"
    }

    /// FNV-1a, 64 bit: stable across launches (Swift's `hashValue` is not).
    static func hexHash(_ text: String) -> String {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in text.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0000_0100_0000_01b3
        }
        let hex = String(hash, radix: 16)
        return String(repeating: "0", count: 16 - hex.count) + hex
    }
}

/// A directory of small cached files (site icons, tab thumbnails) under the app's caches
/// directory: the system may empty it, nothing in it is needed. Holds at most `maxFiles`
/// files; `prune()` removes the oldest beyond that.
public struct ImageFileCache: Sendable {
    public let directory: URL
    public let maxFiles: Int

    public init(directory: URL, maxFiles: Int) {
        self.directory = directory
        self.maxFiles = maxFiles
    }

    /// `Caches/Axion/NAME` of the app (nil when the system names no caches directory).
    public static func inCaches(_ name: String, maxFiles: Int) -> ImageFileCache? {
        guard let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first else {
            return nil
        }
        let directory = caches.appendingPathComponent("Axion", isDirectory: true)
            .appendingPathComponent(name, isDirectory: true)
        return ImageFileCache(directory: directory, maxFiles: maxFiles)
    }

    private func file(_ name: String) -> URL {
        directory.appendingPathComponent(name, isDirectory: false)
    }

    public func read(_ name: String) -> Data? {
        try? Data(contentsOf: file(name))
    }

    /// Writes atomically; a failure only means the file is not cached.
    public func write(_ data: Data, as name: String) {
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try data.write(to: file(name), options: .atomic)
        } catch {
            // A cache: not having the file is fine.
        }
    }

    public func remove(_ name: String) {
        try? FileManager.default.removeItem(at: file(name))
    }

    public func contains(_ name: String) -> Bool {
        FileManager.default.fileExists(atPath: file(name).path)
    }

    /// Keeps the `maxFiles` newest files (by modification date).
    public func prune() {
        let keys: [URLResourceKey] = [.contentModificationDateKey]
        guard
            let files = try? FileManager.default.contentsOfDirectory(
                at: directory, includingPropertiesForKeys: keys, options: [.skipsHiddenFiles]),
            files.count > maxFiles
        else { return }
        let dated = files.map { url -> (URL, Date) in
            let date = (try? url.resourceValues(forKeys: Set(keys)).contentModificationDate) ?? .distantPast
            return (url, date)
        }
        for (url, _) in dated.sorted(by: { $0.1 > $1.1 }).dropFirst(maxFiles) {
            try? FileManager.default.removeItem(at: url)
        }
    }
}
