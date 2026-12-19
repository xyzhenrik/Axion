import AxionKit
import XCTest

// The pure rules of "Import from Another Browser": what is preselected, what runs, the totals.

final class BrowserImportRulesTests: XCTestCase {
    private func source(
        _ id: String, bookmarks: Bool = true, history: Bool = true, primary: Bool = false,
        blocked: Bool = false, bookmarkCount: Int? = nil, historyCount: Int? = nil
    ) -> ImportSource {
        ImportSource(
            id: id, browser: id, hasBookmarks: bookmarks, hasHistory: history, bookmarkCount: bookmarkCount,
            historyCount: historyCount, isPrimary: primary, needsFullDiskAccess: blocked)
    }

    func testTheLabelJoinsBrowserAndProfile() {
        XCTAssertEqual(ImportSource(id: "a", browser: "Google Chrome", profile: "Default").label, "Google Chrome · Default")
        XCTAssertEqual(ImportSource(id: "b", browser: "Safari").label, "Safari")
    }

    func testThePrimarySourceIsPreselectedUnlessMacOSBlocksIt() {
        let list = [source("a"), source("b", primary: true)]
        XCTAssertEqual(ImportSelection.defaults(list), ["b"])
        XCTAssertEqual(ImportSelection.defaults([source("s", primary: true, blocked: true)]), [])
        XCTAssertEqual(ImportSelection.defaults([]), [])
    }

    func testAProfileGivesOnlyWhatItHas() {
        let noHistory = source("a", history: false)
        XCTAssertEqual(ImportSelection.items(of: noHistory, wanted: .all), [.bookmarks])
        XCTAssertEqual(ImportSelection.items(of: noHistory, wanted: .history), [])
        XCTAssertEqual(ImportSelection.items(of: source("b"), wanted: .all), .all)
    }

    func testRunsFollowTheSourceOrderAndSkipEmptyOnes() {
        let list = [source("a"), source("b", bookmarks: false, history: false), source("c", history: false)]
        let runs = ImportSelection.runs(sources: list, selected: ["c", "b", "a"], wanted: .all)
        XCTAssertEqual(runs.map(\.source.id), ["a", "c"])
        XCTAssertEqual(runs.map(\.items), [.all, .bookmarks])
        XCTAssertTrue(ImportSelection.runs(sources: list, selected: [], wanted: .all).isEmpty)
        // Nothing wanted: nothing to run.
        XCTAssertTrue(ImportSelection.runs(sources: list, selected: ["a"], wanted: []).isEmpty)
    }

    func testTotalsCountOnlyChosenKindsAndKnownCounts() {
        let list = [
            source("a", bookmarkCount: 10, historyCount: 100), source("b", bookmarkCount: 5),
            source("s", blocked: true),
        ]
        XCTAssertEqual(ImportSelection.total(sources: list, selected: ["a", "b"], wanted: .all, of: .bookmarks), 15)
        XCTAssertEqual(ImportSelection.total(sources: list, selected: ["a", "b"], wanted: .all, of: .history), 100)
        XCTAssertNil(ImportSelection.total(sources: list, selected: ["s"], wanted: .all, of: .bookmarks))
        XCTAssertNil(ImportSelection.total(sources: list, selected: ["a"], wanted: .bookmarks, of: .history))
    }

    func testCountsAddUp() {
        var total = ImportCounts(bookmarksAdded: 2, historyAdded: 10, warnings: ["x"])
        total.merge(ImportCounts(bookmarksAdded: 1, bookmarksExisting: 4, readingAdded: 3, needsFullDiskAccess: true))
        XCTAssertEqual(total.bookmarksAdded, 3)
        XCTAssertEqual(total.addedTotal, 16)
        XCTAssertEqual(total.existingTotal, 4)
        XCTAssertEqual(total.warnings, ["x"])
        XCTAssertTrue(total.needsFullDiskAccess)
    }
}
