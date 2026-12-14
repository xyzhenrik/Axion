import AxionKit
import Foundation
import XCTest

final class AxionProfileTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-kit-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func openProfile() throws -> AxionProfile {
        try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
    }

    func testOpensAnEmptyProfile() throws {
        let profile = try openProfile()
        XCTAssertEqual(try profile.bookmarks(), [])
        XCTAssertEqual(try profile.recentHistory(limit: 10), [])
        XCTAssertTrue(
            FileManager.default.fileExists(
                atPath: profile.profileDirectory.appendingPathComponent("axion.sqlite").path))
    }

    func testBookmarksRoundTrip() throws {
        let profile = try openProfile()
        let id = try profile.addBookmark(url: "https://example.org/", title: "Example")
        let all = try profile.bookmarks()
        XCTAssertEqual(all.count, 1)
        XCTAssertEqual(all.first?.id, id)
        XCTAssertEqual(all.first?.title, "Example")
        XCTAssertEqual(all.first?.folderPath, "")
        try profile.removeBookmark(id: id)
        XCTAssertEqual(try profile.bookmarks(), [])
    }

    func testEmptyAddressIsRejected() throws {
        let profile = try openProfile()
        XCTAssertThrowsError(try profile.addBookmark(url: "   ", title: "")) { error in
            XCTAssertTrue(error is CoreError, "got \(error)")
        }
    }

    func testHistoryAndSearchEverything() throws {
        let profile = try openProfile()
        try profile.recordVisit(url: "https://rust-lang.org/", title: "Rust Programming Language")
        try profile.recordVisit(url: "https://example.org/", title: "Example")
        try profile.addBookmark(url: "https://docs.rs/", title: "Rust docs")
        XCTAssertEqual(try profile.recentHistory(limit: 10).count, 2)
        XCTAssertEqual(try profile.searchHistory("rust").map(\.url), ["https://rust-lang.org/"])

        let hits = try profile.searchEverything("rust")
        XCTAssertTrue(hits.contains { $0.kind == .bookmark && $0.url == "https://docs.rs/" }, "\(hits)")
        XCTAssertTrue(hits.contains { $0.kind == .history && $0.url == "https://rust-lang.org/" }, "\(hits)")

        // A later write is seen by the next search.
        try profile.addBookmark(url: "https://rustup.rs/", title: "rustup")
        XCTAssertTrue(try profile.searchEverything("rustup").contains { $0.url == "https://rustup.rs/" })
    }

    func testReopeningKeepsTheData() throws {
        do {
            let profile = try openProfile()
            try profile.addBookmark(url: "https://example.org/", title: "Example")
        }
        XCTAssertEqual(try openProfile().bookmarks().map(\.url), ["https://example.org/"])
    }
}

final class SettingsSchemaTests: XCTestCase {
    func testTheCoreSchemaDecodes() throws {
        let schema = try SettingsSchema.load()
        XCTAssertGreaterThan(schema.entries.count, 100)
        XCTAssertNotNil(schema.sections.first { $0.id == "tabs" })
        XCTAssertNil(schema.sections.first { $0.id == "theme" }, "rendering tokens are hidden")
        let search = try XCTUnwrap(schema.entry("general.search_url"))
        XCTAssertEqual(search.kind, .string)
        XCTAssertEqual(search.defaultValue.stringValue, AddressInput.defaultSearchTemplate)
        XCTAssertTrue(schema.entries.contains { $0.kind == .bool && $0.defaultValue.boolValue != nil })
    }

    func testGroupsAndLabels() throws {
        let json = """
            [{"key":"a.x","section":"a","kind":"int","default":3,"label":"X"},
             {"key":"a.t.y_z","section":"a","kind":"float","default":1.5,"label":"Y z"},
             {"key":"a.list","section":"a","kind":"list","default":["p","q"],"label":"List"},
             {"key":"a.opt","section":"a","kind":"optional","default":null,"label":"Opt"},
             {"key":"theme.c","section":"theme","kind":"string","default":"#fff","label":"C"}]
            """
        let schema = try SettingsSchema(json: json)
        XCTAssertEqual(schema.sections.map(\.id), ["a"])
        let groups = schema.sections[0].groups
        XCTAssertEqual(groups.map(\.id), ["", "t"])
        XCTAssertEqual(groups[0].entries.map(\.key), ["a.x", "a.list", "a.opt"])
        XCTAssertEqual(groups[1].title, "T")
        XCTAssertEqual(schema.entry("a.x")?.defaultValue.intValue, 3)
        XCTAssertEqual(schema.entry("a.t.y_z")?.defaultValue.doubleValue, 1.5)
        XCTAssertEqual(schema.entry("a.list")?.defaultValue.summary, "p, q")
        XCTAssertEqual(schema.entry("a.opt")?.defaultValue, .null)
        XCTAssertEqual(SettingsSchema.humanize("search_everything"), "Search everything")
    }
}

final class LocalizerTests: XCTestCase {
    func testGermanComesFromTheCoreCatalog() {
        XCTAssertEqual(Localizer(language: "de")("Bookmarks"), "Lesezeichen")
        XCTAssertEqual(Localizer(language: "en")("Bookmarks"), "Bookmarks")
        XCTAssertEqual(Localizer(language: "xx")("Bookmarks"), "Bookmarks")
        XCTAssertTrue(AxionCore.languages().contains { $0.code == "de" })
        XCTAssertEqual(Localizer.preferred(["de-DE", "en-US"]).language, "de")
    }
}

final class AddressInputTests: XCTestCase {
    func testClassifiesInput() {
        XCTAssertEqual(AddressInput.parse("https://example.org/a"), .url(URL(string: "https://example.org/a")!))
        XCTAssertEqual(AddressInput.parse(" example.org "), .url(URL(string: "https://example.org")!))
        XCTAssertEqual(AddressInput.parse("localhost:8080"), .url(URL(string: "https://localhost:8080")!))
        XCTAssertEqual(AddressInput.parse("rust borrow checker"), .search("rust borrow checker"))
        XCTAssertEqual(AddressInput.parse("swift"), .search("swift"))
        XCTAssertNil(AddressInput.parse("   "))
    }

    func testSearchDestinationEncodesTheQuery() {
        let url = AddressInput.search("a&b c").destination()
        XCTAssertEqual(url?.absoluteString, "https://duckduckgo.com/?q=a%26b%20c")
    }
}
