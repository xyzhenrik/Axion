import AxionKit
import Foundation
import XCTest

private func bookmark(_ id: Int64, _ title: String, folder: String = "", url: String? = nil) -> Bookmark {
    Bookmark(id: id, url: url ?? "https://\(title.lowercased()).example/", title: title, folderPath: folder)
}

/// The folder tree, move rules and drag ordering (pure logic, no core).
final class BookmarkTreeTests: XCTestCase {
    func testPathsSplitAndJoin() {
        XCTAssertEqual(BookmarkPath.parts("Dev / Rust"), ["Dev", "Rust"])
        XCTAssertEqual(BookmarkPath.parts(""), [])
        XCTAssertEqual(BookmarkPath.name("Dev / Rust"), "Rust")
        XCTAssertEqual(BookmarkPath.parent("Dev / Rust"), "Dev")
        XCTAssertEqual(BookmarkPath.parent("Dev"), "")
        XCTAssertEqual(BookmarkPath.child("", "Dev"), "Dev")
        XCTAssertEqual(BookmarkPath.child("Dev", "Rust"), "Dev / Rust")
        XCTAssertEqual(BookmarkPath.depth("A / B / C"), 3)
        XCTAssertTrue(BookmarkPath.isInside("Dev / Rust", "Dev"))
        XCTAssertTrue(BookmarkPath.isInside("Dev", "Dev"))
        XCTAssertFalse(BookmarkPath.isInside("Devices", "Dev"), "a name that only starts the same is not inside")
        XCTAssertFalse(BookmarkPath.isInside("Dev", "Dev / Rust"))
        XCTAssertTrue(BookmarkPath.isInside("Anything", ""), "everything is inside the top level")
    }

    func testTreeAddsParentsAndSortsDepthFirst() {
        let tree = BookmarkTree(
            folderPaths: ["Work", "Dev / Rust"],
            bookmarks: [bookmark(1, "A", folder: "Reading / Later"), bookmark(2, "B")])
        XCTAssertEqual(
            tree.folders.map(\.path), ["Dev", "Dev / Rust", "Reading", "Reading / Later", "Work"])
        XCTAssertEqual(tree.subfolders(of: "").map(\.name), ["Dev", "Reading", "Work"])
        XCTAssertEqual(tree.subfolders(of: "Dev").map(\.path), ["Dev / Rust"])
        XCTAssertEqual(tree.subfolders(of: "Work"), [])
    }

    func testFoldersSortIgnoringCaseAndKeepNamesApartFromSubfolders() {
        let tree = BookmarkTree(folderPaths: ["beta", "Alpha", "Dev / x", "Devices"], bookmarks: [])
        XCTAssertEqual(tree.folders.map(\.path), ["Alpha", "beta", "Dev", "Dev / x", "Devices"])
    }

    func testBookmarksOfAFolderKeepTheirOrder() {
        let all = [
            bookmark(3, "C", folder: "F"), bookmark(1, "A"), bookmark(2, "B", folder: "F"), bookmark(4, "D"),
        ]
        let tree = BookmarkTree(folderPaths: [], bookmarks: all)
        XCTAssertEqual(tree.bookmarks(in: "").map(\.id), [1, 4])
        XCTAssertEqual(tree.bookmarks(in: "F").map(\.id), [3, 2])
        XCTAssertEqual(tree.bookmarkCount(in: "F"), 2)
        XCTAssertEqual(tree.bookmarkCount(in: ""), 4, "the top level holds everything")
    }

    func testBookmarkCountCountsSubfolders() {
        let tree = BookmarkTree(
            folderPaths: [],
            bookmarks: [bookmark(1, "A", folder: "Dev"), bookmark(2, "B", folder: "Dev / Rust"), bookmark(3, "C", folder: "Devices")])
        XCTAssertEqual(tree.bookmarkCount(in: "Dev"), 2)
        XCTAssertEqual(tree.bookmarkCount(in: "Dev / Rust"), 1)
    }

    func testOpenAllTakesTheFolderThenItsSubfoldersAndOnlyWebPages() {
        let tree = BookmarkTree(
            folderPaths: [],
            bookmarks: [
                bookmark(1, "Sub", folder: "F / S"), bookmark(2, "Own", folder: "F"),
                bookmark(3, "File", folder: "F", url: "file:///tmp/x.html"),
                bookmark(4, "Other", folder: "G"),
            ])
        XCTAssertEqual(tree.openableBookmarks(in: "F").map(\.id), [2, 1])
        XCTAssertEqual(tree.openableBookmarks(in: "F / S").map(\.id), [1])
        XCTAssertEqual(tree.openableBookmarks(in: "Nope"), [])
    }

    func testAFolderCannotMoveIntoItsOwnSubtree() {
        let tree = BookmarkTree(folderPaths: ["A / B / C", "D"], bookmarks: [])
        XCTAssertFalse(tree.canMoveFolder("A", into: "A"), "into itself")
        XCTAssertFalse(tree.canMoveFolder("A", into: "A / B"), "into a child")
        XCTAssertFalse(tree.canMoveFolder("A", into: "A / B / C"), "into a grandchild")
        XCTAssertTrue(tree.canMoveFolder("A", into: "D"))
        XCTAssertTrue(tree.canMoveFolder("A / B", into: ""), "out to the top level")
        XCTAssertTrue(tree.canMoveFolder("A / B / C", into: "D"))
        XCTAssertFalse(tree.canMoveFolder("A", into: ""), "it is at the top level already")
        XCTAssertFalse(tree.canMoveFolder("A / B", into: "A"), "it is in A already")
        XCTAssertFalse(tree.canMoveFolder("", into: "D"), "Favourites is not a folder")
    }

    func testPickerOptionsLeaveOutTheMovedSubtree() {
        let tree = BookmarkTree(folderPaths: ["A / B", "Ab", "C"], bookmarks: [])
        XCTAssertEqual(tree.options().map(\.path), ["A", "A / B", "Ab", "C"])
        XCTAssertEqual(tree.options(excluding: "A").map(\.path), ["Ab", "C"])
        XCTAssertEqual(tree.options(excluding: "").map(\.path), ["A", "A / B", "Ab", "C"])
    }

    func testSearchMatchesEveryWordInTitleAddressOrFolder() {
        let tree = BookmarkTree(
            folderPaths: [],
            bookmarks: [
                bookmark(1, "Rust Book", folder: "Dev", url: "https://doc.rust-lang.org/book/"),
                bookmark(2, "Swift", folder: "Dev"), bookmark(3, "Recipes", folder: "Home"),
            ])
        XCTAssertEqual(tree.search("rust").map(\.id), [1])
        XCTAssertEqual(tree.search("DEV book").map(\.id), [1])
        XCTAssertEqual(tree.search("dev").map(\.id), [1, 2], "the folder counts")
        XCTAssertEqual(tree.search("  "), [])
        XCTAssertEqual(tree.search("nothing"), [])
    }

    func testMoveTargetFindsTheBookmarkTheyGoInFrontOf() {
        let ids: [Int64] = [10, 11, 12, 13]
        // Drag the first one between the third and fourth (SwiftUI's destination counts before the move).
        var target = BookmarkOrdering.target(ids: ids, source: IndexSet(integer: 0), destination: 3)
        XCTAssertEqual(target.moved, [10])
        XCTAssertEqual(target.before, 13)
        // To the end.
        target = BookmarkOrdering.target(ids: ids, source: IndexSet(integer: 0), destination: 4)
        XCTAssertEqual(target.before, nil)
        // The last one to the front.
        target = BookmarkOrdering.target(ids: ids, source: IndexSet(integer: 3), destination: 0)
        XCTAssertEqual(target.moved, [13])
        XCTAssertEqual(target.before, 10)
        // Dropped in front of itself or just after itself: it stays where it is.
        target = BookmarkOrdering.target(ids: ids, source: IndexSet(integer: 1), destination: 1)
        XCTAssertEqual(target.before, 12)
        target = BookmarkOrdering.target(ids: ids, source: IndexSet(integer: 1), destination: 2)
        XCTAssertEqual(target.before, 12)
        // Several at once keep their order; the anchor is the first one that stays.
        target = BookmarkOrdering.target(ids: ids, source: IndexSet([0, 2]), destination: 3)
        XCTAssertEqual(target.moved, [10, 12])
        XCTAssertEqual(target.before, 13)
        target = BookmarkOrdering.target(ids: ids, source: IndexSet([2, 3]), destination: 2)
        XCTAssertEqual(target.before, nil, "everything after the destination moves too: the end")
    }
}

/// History by day and the ranges of "Clear History".
final class HistoryGroupingTests: XCTestCase {
    private var calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 2 * 3600)!
        return calendar
    }()

    /// 2026-12-18 at the given local time (UTC+2).
    private func date(_ day: Int, _ hour: Int, _ minute: Int = 0) -> Date {
        calendar.date(from: DateComponents(year: 2026, month: 12, day: day, hour: hour, minute: minute))!
    }

    private func item(_ url: String, at: Date) -> HistoryItem {
        HistoryItem(url: url, title: url, visitCount: 1, lastVisit: at)
    }

    func testEntriesGroupByLocalDayNewestFirst() {
        let items = [
            item("https://a/", at: date(18, 9)), item("https://b/", at: date(18, 23, 30)),
            item("https://a/", at: date(17, 12)), item("https://c/", at: date(15, 1)),
        ]
        let sections = HistoryGrouping.sections(items, calendar: calendar)
        XCTAssertEqual(sections.map(\.day), [date(18, 0), date(17, 0), date(15, 0)])
        XCTAssertEqual(sections[0].entries.map(\.item.url), ["https://b/", "https://a/"])
        XCTAssertEqual(sections[1].entries.map(\.item.url), ["https://a/"])
        let ids = sections.flatMap(\.entries).map(\.id)
        XCTAssertEqual(Set(ids).count, ids.count, "a page on two days has two different row ids")
    }

    func testNoEntriesNoSections() {
        XCTAssertEqual(HistoryGrouping.sections([], calendar: calendar), [])
    }

    func testDayLabels() {
        let now = date(18, 10)
        XCTAssertEqual(HistoryGrouping.label(for: date(18, 0), now: now, calendar: calendar), .today)
        XCTAssertEqual(HistoryGrouping.label(for: date(17, 0), now: now, calendar: calendar), .yesterday)
        XCTAssertEqual(HistoryGrouping.label(for: date(16, 0), now: now, calendar: calendar), .date(date(16, 0)))
    }

    func testClearRanges() {
        let now = date(18, 10, 30)
        XCTAssertEqual(HistoryRange.lastHour.start(now: now, calendar: calendar), date(18, 9, 30))
        XCTAssertEqual(HistoryRange.today.start(now: now, calendar: calendar), date(18, 0))
        XCTAssertEqual(HistoryRange.todayAndYesterday.start(now: now, calendar: calendar), date(17, 0))
        XCTAssertNil(HistoryRange.allTime.start(now: now, calendar: calendar))
        // Shortly after midnight: the last hour reaches into yesterday, today does not.
        let early = date(18, 0, 20)
        XCTAssertEqual(HistoryRange.lastHour.start(now: early, calendar: calendar), date(17, 23, 20))
        XCTAssertEqual(HistoryRange.today.start(now: early, calendar: calendar), date(18, 0))
        XCTAssertEqual(HistoryRange.allCases.count, 4)
    }

    func testSiteHostDropsWwwKeepsPortAndIgnoresNonWebPages() {
        XCTAssertEqual(item("https://www.Example.com/a?b=1", at: Date()).siteHost, "example.com")
        XCTAssertEqual(item("http://localhost:8080/x", at: Date()).siteHost, "localhost:8080")
        XCTAssertNil(item("file:///tmp/a.html", at: Date()).siteHost)
        XCTAssertNil(item("not a url", at: Date()).siteHost)
    }
}

/// The wrappers over the core: folders, moving, import and export, history by day.
final class LibraryProfileTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-library-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func openProfile(_ name: String = "profile") throws -> AxionProfile {
        try AxionProfile(
            profileDirectory: directory.appendingPathComponent(name),
            configDirectory: directory.appendingPathComponent("\(name)-config"))
    }

    func testFoldersAreMadeRenamedMovedAndDeleted() throws {
        let profile = try openProfile()
        XCTAssertEqual(try profile.createBookmarkFolder(name: "Dev"), "Dev")
        XCTAssertEqual(try profile.createBookmarkFolder(parent: "Dev", name: "Rust"), "Dev / Rust")
        XCTAssertEqual(try profile.createBookmarkFolder(name: "Reading"), "Reading")
        XCTAssertEqual(try profile.bookmarkFolders(), ["Dev", "Dev / Rust", "Reading"])
        XCTAssertEqual(try profile.renameBookmarkFolder("Dev", to: "Code"), "Code")
        XCTAssertEqual(try profile.moveBookmarkFolder("Code", into: "Reading"), "Reading / Code")
        XCTAssertThrowsError(try profile.moveBookmarkFolder("Reading", into: "Reading / Code")) { error in
            XCTAssertTrue(error is CoreError, "the core refuses a move into the own subtree: \(error)")
        }
        XCTAssertEqual(try profile.bookmarkFolders(), ["Reading", "Reading / Code", "Reading / Code / Rust"])
        let id = try profile.addBookmark(url: "https://a.example/", title: "A", folder: "Reading / Code / Rust")
        XCTAssertEqual(try profile.deleteBookmarkFolder("Reading"), 1)
        XCTAssertFalse(try profile.bookmarks().contains { $0.id == id })
        XCTAssertEqual(try profile.bookmarkFolders(), [])
    }

    func testBookmarksMoveBetweenFoldersAndReorder() throws {
        let profile = try openProfile()
        let a = try profile.addBookmark(url: "https://a.example/", title: "A", folder: "")
        let b = try profile.addBookmark(url: "https://b.example/", title: "B", folder: "")
        let c = try profile.addBookmark(url: "https://c.example/", title: "C", folder: "")
        try profile.moveBookmark(id: c, toFolder: "", before: a)
        XCTAssertEqual(try profile.bookmarks().map(\.id), [c, a, b])
        try profile.moveBookmark(id: a, toFolder: "F")
        let all = try profile.bookmarks()
        XCTAssertEqual(all.first { $0.id == a }?.folderPath, "F")
        try profile.updateBookmark(id: b, title: "Bee", url: "https://bee.example/", folder: "F")
        let tree = BookmarkTree(folderPaths: try profile.bookmarkFolders(), bookmarks: try profile.bookmarks())
        XCTAssertEqual(tree.bookmarks(in: "F").map(\.title), ["Bee", "A"], "B was before A in the list")
        XCTAssertEqual(tree.bookmarks(in: "").map(\.id), [c])
        XCTAssertThrowsError(
            try profile.updateBookmark(id: b, title: "x", url: "https://a.example/", folder: ""), "the address is taken")
    }

    func testHtmlExportImportRoundTrip() throws {
        let source = try openProfile("source")
        try source.addBookmark(url: "https://top.example/?a=1&b=2", title: "Top & <Bar>", folder: "")
        try source.addBookmark(url: "https://deep.example/", title: "Deep", folder: "Dev / Rust")
        let html = try source.exportBookmarksHTML()
        XCTAssertTrue(html.hasPrefix("<!DOCTYPE NETSCAPE-Bookmark-file-1>"))
        let target = try openProfile("target")
        XCTAssertEqual(try target.importBookmarks(text: html), BookmarkImportResult(added: 2, existing: 0))
        let tree = BookmarkTree(folderPaths: try target.bookmarkFolders(), bookmarks: try target.bookmarks())
        XCTAssertEqual(tree.bookmarks(in: "Dev / Rust").map(\.title), ["Deep"])
        XCTAssertEqual(tree.bookmarks(in: "").map(\.title), ["Top & <Bar>"])
        XCTAssertEqual(try target.importBookmarks(text: html), BookmarkImportResult(added: 0, existing: 2))
        XCTAssertThrowsError(try target.importBookmarks(text: "hello"))
    }

    func testHistoryByDayDeleteAndClear() throws {
        let profile = try openProfile()
        let now = Date()
        // recordVisit stamps "now": one entry per page, all today.
        try profile.recordVisit(url: "https://a.example/", title: "A")
        try profile.recordVisit(url: "https://www.a.example/page", title: "A page")
        try profile.recordVisit(url: "https://b.example/", title: "B")
        var days = try profile.historyByDay()
        XCTAssertEqual(days.count, 3)
        XCTAssertTrue(days.allSatisfy { abs($0.lastVisit.timeIntervalSince(now)) < 60 })
        XCTAssertEqual(try profile.historyByDay(query: "page").map(\.url), ["https://www.a.example/page"])
        try profile.deleteHistory(url: "https://b.example/")
        XCTAssertEqual(try profile.deleteHistory(site: "a.example"), 2)
        days = try profile.historyByDay()
        XCTAssertEqual(days, [])
        try profile.recordVisit(url: "https://c.example/", title: "C")
        try profile.clearHistory(since: now.addingTimeInterval(-3600))
        XCTAssertEqual(try profile.recentHistory(limit: 10), [])
        try profile.recordVisit(url: "https://d.example/", title: "D")
        try profile.clearHistory(since: nil)
        XCTAssertEqual(try profile.recentHistory(limit: 10), [])
    }
}
