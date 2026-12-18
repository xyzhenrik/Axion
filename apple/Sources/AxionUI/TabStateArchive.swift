import AxionKit
import Foundation

/// The engine's own state of each saved tab (WebKit's `interactionState`: the exact back/forward
/// list and the scroll position), on disk for session restore. The core's session tables hold
/// each tab's address and back/forward entries for every platform; this archive adds what only
/// WebKit can put back. It lives in the caches (Caches/Axion/TabState/<profile key>/): losing it
/// costs only the scroll position and the exact list, the tabs come back from the core.
///
/// Files: `<tab id>.state` per tab, and `session.json`, the tab ids of the last saved session per
/// window in the saved order with their addresses. The core's tables have no tab ids, so a
/// restored tab takes the id at its place only when the address there still matches (the desktop
/// browser may have written the session since).
@MainActor
public final class TabStateArchive {
    /// A tab of `session.json`.
    public struct Entry: Codable, Hashable, Sendable {
        public var id: UUID
        public var url: String

        public init(id: UUID, url: String) {
            self.id = id
            self.url = url
        }
    }

    public let directory: URL
    /// What was last written per tab (a state that did not change is not written again).
    private var written: [UUID: Data] = [:]

    private static let manifestName = "session.json"
    private static let suffix = ".state"

    public init(directory: URL) {
        self.directory = directory
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    /// The archive of the profile at `profileDirectory` in the user's caches (each profile has
    /// its own; nil when there is no caches directory).
    public static func inCaches(profileDirectory: URL) -> TabStateArchive? {
        guard let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first else {
            return nil
        }
        let directory = caches.appendingPathComponent("Axion", isDirectory: true)
            .appendingPathComponent("TabState", isDirectory: true)
            .appendingPathComponent(key(of: profileDirectory), isDirectory: true)
        return TabStateArchive(directory: directory)
    }

    /// A short stable name for a profile directory (FNV-1a of its standardized path).
    static func key(of profileDirectory: URL) -> String {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in profileDirectory.standardizedFileURL.path.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0000_0100_0000_01b3
        }
        return String(hash, radix: 16)
    }

    private func file(of id: UUID) -> URL {
        directory.appendingPathComponent(id.uuidString + Self.suffix, isDirectory: false)
    }

    /// The saved state of a tab (nil: none).
    public func state(of id: UUID) -> Data? {
        if let data = written[id] { return data }
        return try? Data(contentsOf: file(of: id))
    }

    /// Writes a tab's state unless it is what was written last.
    public func write(_ data: Data, for id: UUID) {
        guard written[id] != data else { return }
        do {
            try data.write(to: file(of: id), options: .atomic)
            written[id] = data
        } catch {
            written[id] = nil
        }
    }

    /// The tab ids of the last saved session, per window.
    public func manifest() -> [[Entry]] {
        let url = directory.appendingPathComponent(Self.manifestName, isDirectory: false)
        guard let data = try? Data(contentsOf: url) else { return [] }
        return (try? JSONDecoder().decode([[Entry]].self, from: data)) ?? []
    }

    public func writeManifest(_ windows: [[Entry]]) {
        let url = directory.appendingPathComponent(Self.manifestName, isDirectory: false)
        guard let data = try? JSONEncoder().encode(windows) else { return }
        try? data.write(to: url, options: .atomic)
    }

    private static let homeMarksName = "home.json"
    /// The tabs' start page links (`home.json`), read on first use.
    private var homeMarkCache: [UUID: HomeMark]?

    /// The start page link of a tab (nil: none; the tab's history did not begin on the start page).
    public func homeMark(of id: UUID) -> HomeMark? {
        homeMarks()[id]
    }

    /// Every saved start page link, by tab id.
    public func homeMarks() -> [UUID: HomeMark] {
        if let homeMarkCache { return homeMarkCache }
        let url = directory.appendingPathComponent(Self.homeMarksName, isDirectory: false)
        var marks: [UUID: HomeMark] = [:]
        if let data = try? Data(contentsOf: url),
            let decoded = try? JSONDecoder().decode([String: HomeMark].self, from: data)
        {
            for (key, mark) in decoded {
                if let id = UUID(uuidString: key) { marks[id] = mark }
            }
        }
        homeMarkCache = marks
        return marks
    }

    /// Replaces the saved start page links (tabs not in `marks` have none).
    public func writeHomeMarks(_ marks: [UUID: HomeMark]) {
        guard marks != homeMarks() else { return }
        let url = directory.appendingPathComponent(Self.homeMarksName, isDirectory: false)
        let keyed = Dictionary(uniqueKeysWithValues: marks.map { ($0.key.uuidString, $0.value) })
        guard let data = try? JSONEncoder().encode(keyed) else { return }
        try? data.write(to: url, options: .atomic)
        homeMarkCache = marks
    }

    /// Removes the states of tabs that are not in `ids` (closed tabs, private ones).
    public func prune(keeping ids: Set<UUID>) {
        let files = (try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)) ?? []
        for file in files where file.lastPathComponent.hasSuffix(Self.suffix) {
            let name = String(file.lastPathComponent.dropLast(Self.suffix.count))
            guard let id = UUID(uuidString: name), !ids.contains(id) else { continue }
            try? FileManager.default.removeItem(at: file)
            written[id] = nil
        }
    }

    /// The ids to give the tabs of a saved window: the id at the same place of the last saved
    /// session when the address there matches, else nil (a new id; the tab loads its address).
    public static func ids(for window: SessionWindowState, in manifest: [Entry]) -> [UUID?] {
        window.tabs.enumerated().map { index, tab in
            index < manifest.count && manifest[index].url == tab.url ? manifest[index].id : nil
        }
    }
}
