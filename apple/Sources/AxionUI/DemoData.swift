import AxionKit

/// `--seed-demo`: bookmarks (the start page's Favourites and the sidebar's Bookmarks) and
/// history (Recently Visited, the sidebar's History) for an empty profile, so screenshots show
/// real-looking content. A profile that has bookmarks already is left alone. Shared by the
/// macOS and iOS/iPadOS apps.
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

    /// Sites for `--demo-tabs`: four open tabs, so screenshots show a full tab bar.
    public static let tabs = [
        "https://example.org/",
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

    public static func seed(_ profile: AxionProfile) throws {
        guard try profile.bookmarks().isEmpty else { return }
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
