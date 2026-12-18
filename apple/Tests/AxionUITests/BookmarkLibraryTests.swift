import AxionKit
import AxionUI
import Foundation
import XCTest

/// The model's bookmark and history editing over a real profile (a temp directory). No page is
/// opened, so no page host is made.
@MainActor
final class BookmarkLibraryTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-ui-library-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func makeModel() throws -> BrowserModel {
        let profile = try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
        return BrowserModel(profile: profile)
    }

    func testTheSheetSavesANewBookmarkInAFolderAndEditsAnExistingOne() throws {
        let model = try makeModel()
        let folder = try XCTUnwrap(model.createBookmarkFolder(parent: "", name: "Dev"))
        XCTAssertTrue(
            model.saveBookmark(AddBookmarkDraft(title: "Rust", url: " https://rust-lang.org/ ", folder: folder)))
        let saved = try XCTUnwrap(model.bookmarks.first)
        XCTAssertEqual(saved.url, "https://rust-lang.org/")
        XCTAssertEqual(saved.folderPath, "Dev")
        XCTAssertTrue(model.favourites.isEmpty, "a bookmark in a folder is not a favourite")
        XCTAssertTrue(
            model.saveBookmark(
                AddBookmarkDraft(existingID: saved.id, title: "Rust site", url: saved.url, folder: "")))
        XCTAssertEqual(model.favourites.map(\.title), ["Rust site"])
        XCTAssertFalse(model.saveBookmark(AddBookmarkDraft(title: "x", url: "  ")), "no address, no bookmark")
    }

    func testDraftValidity() {
        XCTAssertTrue(AddBookmarkDraft(title: "", url: "https://a.example/").isValid)
        XCTAssertFalse(AddBookmarkDraft(title: "", url: "").isValid)
        XCTAssertFalse(AddBookmarkDraft(title: "", url: "a b").isValid)
    }

    func testDroppingMovesBookmarksAndFoldersButNeverIntoTheOwnSubtree() throws {
        let model = try makeModel()
        model.createBookmarkFolder(parent: "", name: "A")
        model.createBookmarkFolder(parent: "A", name: "B")
        model.createBookmarkFolder(parent: "", name: "C")
        model.saveBookmark(AddBookmarkDraft(title: "One", url: "https://one.example/"))
        model.saveBookmark(AddBookmarkDraft(title: "Two", url: "https://two.example/"))
        let one = try XCTUnwrap(model.bookmarks.first { $0.title == "One" })
        let two = try XCTUnwrap(model.bookmarks.first { $0.title == "Two" })

        // A bookmark onto a folder, then in front of another bookmark of that folder.
        XCTAssertTrue(model.handleDrop([.bookmark(one.id)], into: "C"))
        XCTAssertTrue(model.handleDrop([.bookmark(two.id)], into: "C", before: one.id))
        XCTAssertEqual(model.bookmarkTree.bookmarks(in: "C").map(\.title), ["Two", "One"])

        // A folder into another, and the refusals.
        XCTAssertTrue(model.handleDrop([.folder("C")], into: "A / B"))
        XCTAssertEqual(model.bookmarkFolders, ["A", "A / B", "A / B / C"])
        XCTAssertFalse(model.handleDrop([.folder("A")], into: "A / B"), "into its own subfolder")
        XCTAssertFalse(model.handleDrop([.folder("A")], into: "A"), "into itself")
        XCTAssertNil(model.errorMessage, "the refusal is made before the core is asked")
        XCTAssertEqual(model.bookmarkTree.bookmarks(in: "A / B / C").map(\.title), ["Two", "One"])
    }

    func testOnMoveReordersAFoldersBookmarks() throws {
        let model = try makeModel()
        for name in ["A", "B", "C"] {
            model.saveBookmark(AddBookmarkDraft(title: name, url: "https://\(name.lowercased()).example/"))
        }
        let list = model.favourites
        // Drag the first one to the end of the list (SwiftUI's destination 3 = after the last).
        model.reorderBookmarks(list, source: IndexSet(integer: 0), destination: 3, in: "")
        XCTAssertEqual(model.favourites.map(\.title), ["B", "C", "A"])
        model.reorderBookmarks(model.favourites, source: IndexSet(integer: 2), destination: 0, in: "")
        XCTAssertEqual(model.favourites.map(\.title), ["A", "B", "C"])
    }

    func testDeletingAFolderRemovesItsBookmarks() throws {
        let model = try makeModel()
        model.createBookmarkFolder(parent: "", name: "Gone")
        model.saveBookmark(AddBookmarkDraft(title: "In", url: "https://in.example/", folder: "Gone"))
        model.saveBookmark(AddBookmarkDraft(title: "Out", url: "https://out.example/"))
        model.deleteBookmarkFolder("Gone")
        XCTAssertEqual(model.bookmarks.map(\.title), ["Out"])
        XCTAssertEqual(model.bookmarkFolders, [])
    }

    func testHistoryDeletionsAndClearing() throws {
        let model = try makeModel()
        let profile = try XCTUnwrap(model.profile)
        try profile.recordVisit(url: "https://a.example/one", title: "One")
        try profile.recordVisit(url: "https://a.example/two", title: "Two")
        try profile.recordVisit(url: "https://b.example/", title: "B")
        model.loadHistory(query: "")
        XCTAssertEqual(model.historyEntries.count, 3)
        model.loadHistory(query: "two")
        XCTAssertEqual(model.historyEntries.map(\.url), ["https://a.example/two"])
        model.loadHistory(query: "")
        let one = try XCTUnwrap(model.historyEntries.first { $0.url.hasSuffix("/one") })
        model.deleteHistory(one)
        XCTAssertEqual(model.historyEntries.count, 2)
        model.deleteHistory(site: "a.example")
        XCTAssertEqual(model.historyEntries.map(\.url), ["https://b.example/"])
        model.clearHistory(.lastHour)
        XCTAssertTrue(model.historyEntries.isEmpty)
        XCTAssertTrue(model.history.isEmpty)
    }

    func testPrivateTabsLeaveNoHistoryByRule() {
        // The model records a visit only for tabs that are not private (`pageChanged`).
        XCTAssertTrue(BrowserTab(tabSet: .privateTabs).isPrivate)
        XCTAssertFalse(BrowserTab(tabSet: .normal).isPrivate)
    }
}
