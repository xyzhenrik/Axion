import AxionKit
import Foundation
import XCTest

final class FaviconKeyTests: XCTestCase {
    private func key(_ address: String) -> String? {
        URL(string: address).flatMap(FaviconKey.key(for:))
    }

    func testKeyIsTheHostWithoutWww() {
        XCTAssertEqual(key("https://www.rust-lang.org/learn"), "rust-lang.org")
        XCTAssertEqual(key("https://rust-lang.org/"), "rust-lang.org")
        XCTAssertEqual(key("HTTPS://WWW.Swift.ORG/documentation/?q=1#top"), "swift.org")
        XCTAssertEqual(key("http://en.wikipedia.org/wiki/Web_browser"), "en.wikipedia.org")
    }

    func testKeyKeepsAPortThatIsNotTheDefault() {
        XCTAssertEqual(key("http://localhost:8080/"), "localhost:8080")
        XCTAssertEqual(key("https://example.org:443/"), "example.org")
        XCTAssertEqual(key("http://example.org:80/"), "example.org")
        XCTAssertEqual(key("https://example.org:8443/"), "example.org:8443")
    }

    func testOnlyWebPagesHaveAKey() {
        XCTAssertNil(key("file:///tmp/page.html"))
        XCTAssertNil(key("about:blank"))
        XCTAssertNil(key("data:text/html,hello"))
        XCTAssertNil(key("ftp://example.org/"))
    }

    func testFileNamesStayInsideTheCacheDirectory() {
        XCTAssertEqual(FaviconKey.fileName(for: "rust-lang.org"), "rust-lang.org.icon")
        XCTAssertEqual(FaviconKey.fileName(for: "localhost:8080"), "localhost%3A8080.icon")
        XCTAssertFalse(FaviconKey.fileName(for: "../../etc").contains("/"))
        XCTAssertEqual(FaviconKey.fileName(for: ".."), "%2E%2E.icon")
        XCTAssertNotEqual(FaviconKey.fileName(for: "a:b"), FaviconKey.fileName(for: "a_b"))
    }

    func testCandidatesPreferTouchIconsThenTheLargestThenTheSiteFallbacks() throws {
        let page = try XCTUnwrap(URL(string: "https://www.swift.org/documentation/?q=1"))
        let small = FaviconLink(rel: "icon", href: URL(string: "https://www.swift.org/favicon-16.png")!, sizes: "16x16")
        let large = FaviconLink(rel: "icon", href: URL(string: "https://www.swift.org/favicon-96.png")!, sizes: "96x96")
        let svg = FaviconLink(rel: "icon", href: URL(string: "https://www.swift.org/icon.svg")!)
        let touch = FaviconLink(
            rel: "apple-touch-icon", href: URL(string: "https://www.swift.org/touch.png")!)
        let candidates = FaviconKey.candidates(for: page, links: [small, svg, large, touch]).map(\.absoluteString)
        XCTAssertEqual(
            candidates,
            [
                "https://www.swift.org/touch.png",
                "https://www.swift.org/favicon-96.png",
                "https://www.swift.org/favicon-16.png",
                "https://www.swift.org/apple-touch-icon.png",
                "https://www.swift.org/favicon.ico",
            ])
    }

    func testCandidatesWithoutLinksAreTheSiteFallbacksOnce() throws {
        let page = try XCTUnwrap(URL(string: "http://user:secret@localhost:8080/a/b"))
        let ico = FaviconLink(rel: "shortcut icon", href: URL(string: "http://localhost:8080/favicon.ico")!)
        XCTAssertEqual(
            FaviconKey.candidates(for: page, links: [ico]).map(\.absoluteString),
            ["http://localhost:8080/favicon.ico", "http://localhost:8080/apple-touch-icon.png"])
        XCTAssertEqual(FaviconKey.candidates(for: URL(string: "about:blank")!), [])
    }
}

final class ThumbnailKeyTests: XCTestCase {
    func testTheFragmentDoesNotMatter() throws {
        let plain = ThumbnailKey.fileName(for: URL(string: "https://en.wikipedia.org/wiki/Web_browser")!)
        let anchored = ThumbnailKey.fileName(for: URL(string: "https://en.wikipedia.org/wiki/Web_browser#History")!)
        XCTAssertNotNil(plain)
        XCTAssertEqual(plain, anchored)
        XCTAssertNotEqual(plain, ThumbnailKey.fileName(for: URL(string: "https://en.wikipedia.org/wiki/Safari")!))
    }

    func testNamesAreStableHexFiles() throws {
        let name = try XCTUnwrap(ThumbnailKey.fileName(for: URL(string: "https://www.swift.org/")!))
        XCTAssertEqual(name, ThumbnailKey.fileName(for: URL(string: "https://www.swift.org/")!))
        XCTAssertTrue(name.hasSuffix(".jpg"))
        XCTAssertEqual(name.count, 16 + 4)
        XCTAssertNil(ThumbnailKey.fileName(for: URL(string: "about:blank")!))
    }
}

final class ImageFileCacheTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-image-cache-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    func testWriteReadRemove() {
        let cache = ImageFileCache(directory: directory, maxFiles: 10)
        XCTAssertNil(cache.read("a.icon"))
        cache.write(Data([1, 2, 3]), as: "a.icon")
        XCTAssertEqual(cache.read("a.icon"), Data([1, 2, 3]))
        XCTAssertTrue(cache.contains("a.icon"))
        cache.remove("a.icon")
        XCTAssertFalse(cache.contains("a.icon"))
    }

    func testPruneKeepsTheNewest() throws {
        let cache = ImageFileCache(directory: directory, maxFiles: 2)
        for (index, name) in ["old", "middle", "new"].enumerated() {
            cache.write(Data([UInt8(index)]), as: name)
            let date = Date(timeIntervalSince1970: 1_000_000 + Double(index) * 60)
            try FileManager.default.setAttributes(
                [.modificationDate: date], ofItemAtPath: directory.appendingPathComponent(name).path)
        }
        cache.prune()
        XCTAssertFalse(cache.contains("old"))
        XCTAssertTrue(cache.contains("middle"))
        XCTAssertTrue(cache.contains("new"))
    }
}
