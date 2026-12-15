import AxionKit

/// `--seed-demo`: bookmarks (the start page's Favourites and the sidebar's Bookmarks), history
/// (Recently Visited, the sidebar's History), Reading List pages, Playlist videos and downloads
/// for an empty profile, so screenshots show real-looking content. A profile that has bookmarks
/// already is left alone. Shared by the macOS and iOS/iPadOS apps.
public enum DemoData {
    public static let bookmarks = [
        ("https://www.apple.com/", "Apple"),
        ("https://www.rust-lang.org/", "Rust"),
        ("https://developer.apple.com/documentation/swiftui", "SwiftUI"),
        ("https://github.com/", "GitHub"),
        ("https://en.wikipedia.org/", "Wikipedia"),
        ("https://news.ycombinator.com/", "Hacker News"),
        ("https://www.openstreetmap.org/", "OpenStreetMap"),
        ("https://www.tagesschau.de/", "tagesschau.de"),
        ("https://www.mozilla.org/", "Mozilla"),
        ("https://www.youtube.com/", "YouTube"),
        ("https://www.reddit.com/", "Reddit"),
        ("https://archive.org/", "Internet Archive"),
    ]

    /// Sites for `--demo-tabs`: four open tabs, so screenshots show a full tab bar. Real sites
    /// with their own icons, so the tab bar, the sidebar and the tab overview show real favicons
    /// and page pictures (fetched at run time; offline the icons are the globe symbol).
    public static let tabs = [
        "https://www.mozilla.org/",
        "https://www.rust-lang.org/",
        "https://en.wikipedia.org/wiki/Web_browser",
        "https://www.swift.org/",
    ]

    /// Pages and how often they were visited; the last one is the newest visit.
    public static let visits = [
        ("https://docs.rs/", "Docs.rs", 3),
        ("https://crates.io/", "crates.io: Rust Package Registry", 2),
        ("https://www.swift.org/documentation/", "Swift Documentation", 1),
        ("https://duckduckgo.com/", "DuckDuckGo", 4),
        ("https://developer.apple.com/design/human-interface-guidelines/", "Human Interface Guidelines", 2),
        ("https://www.heise.de/", "heise online", 1),
        ("https://doc.rust-lang.org/book/", "The Rust Programming Language", 2),
        ("https://github.com/brave/adblock-rust", "brave/adblock-rust", 1),
        ("https://www.theverge.com/", "The Verge", 1),
        ("https://en.wikipedia.org/wiki/Web_browser", "Web browser - Wikipedia", 1),
    ]

    /// Reading List pages (real sites, so the rows show their favicons), oldest first: address,
    /// title and whether it was read already (so the list shows both states).
    public static let readingList: [(url: String, title: String, read: Bool)] = [
        ("https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html", "What Is Ownership? - The Rust Programming Language", true),
        ("https://www.swift.org/documentation/concurrency/", "Swift Concurrency", false),
        ("https://en.wikipedia.org/wiki/Web_browser", "Web browser - Wikipedia", false),
        ("https://developer.mozilla.org/en-US/docs/Web/HTTP/Overview", "An overview of HTTP - MDN Web Docs", false),
    ]

    /// Playlist videos: page address, title and length in seconds.
    public static let playlist: [(url: String, title: String, duration: Double)] = [
        ("https://www.youtube.com/watch?v=demo1", "Rust in 100 Seconds", 156),
        ("https://developer.apple.com/videos/play/wwdc2025/219/", "Meet Liquid Glass", 1325),
        ("https://archive.org/details/night_of_the_living_dead", "Night of the Living Dead", 5760),
        ("https://www.tagesschau.de/multimedia/sendung/tagesschau_20_uhr", "tagesschau 20:00 Uhr", 900),
    ]

    /// Downloads: file name, address, size in bytes, MIME type and how it ended.
    public static let downloads: [(name: String, url: String, size: Int64, mime: String, state: DownloadState)] = [
        ("axion-0.4.1-macos.zip", "https://example.org/axion-0.4.1-macos.zip", 48_300_000, "application/zip", .complete),
        ("Quarterly report.pdf", "https://example.org/report.pdf", 2_410_000, "application/pdf", .complete),
        ("wallpaper-dunes.heic", "https://example.org/wallpaper-dunes.heic", 8_700_000, "image/heic", .complete),
        ("installer.dmg", "https://example.org/installer.dmg", 0, "application/x-apple-diskimage", .failed),
        ("lecture-recording.mp4", "https://example.org/lecture-recording.mp4", 0, "video/mp4", .cancelled),
    ]

    /// Logins for the CI's `--vault-test-mode` (debug builds only): real sites, so the
    /// Passwords rows show their real icons; made-up user names, generated passwords.
    public static let passwords: [(site: String, username: String)] = [
        ("https://github.com", "alex.demo"),
        ("https://en.wikipedia.org", "AlexDemo"),
        ("https://www.mozilla.org", "alex@example.org"),
        ("https://www.apple.com", "alex@example.org"),
    ]

    /// Unlocks the (in-memory, test mode) vault, fills an empty one with `passwords` and locks
    /// it again unless `staysUnlocked`.
    @MainActor
    public static func seedPasswords(_ store: VaultStore, staysUnlocked: Bool) async {
        await store.unlock(reason: "Axion demo vault")
        guard store.state == .unlocked else { return }
        if store.entries.isEmpty {
            for login in passwords {
                store.add(
                    PasswordDraft(site: login.site, username: login.username, password: store.generatePassword()))
            }
        }
        if !staysUnlocked { store.lock() }
    }

    public static func seed(_ profile: AxionProfile) throws {
        guard try profile.bookmarks().isEmpty else { return }
        for video in playlist {
            try profile.addPlaylistItem(title: video.title, pageURL: video.url, duration: video.duration)
        }
        for file in downloads {
            try profile.addDownload(
                url: file.url, path: "", fileName: file.name, mimeType: file.mime, size: file.size,
                state: file.state)
        }
        for page in readingList {
            let id = try profile.addReadingListItem(url: page.url, title: page.title)
            if page.read { try profile.markReadingRead(id: id, read: true) }
        }
        for (url, title) in bookmarks {
            try profile.addBookmark(url: url, title: title)
        }
        for (url, title, count) in visits {
            for _ in 0..<count {
                try profile.recordVisit(url: url, title: title)
            }
        }
    }
}
