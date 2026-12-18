import AxionKit
import Foundation
import XCTest

/// The sidebar's Quick Access rows (`sidebar.quick_access`) and what its edit mode does to them.
final class SidebarLayoutTests: XCTestCase {
    func testTheStandardLayoutHasEveryRowInTheCoresOrder() throws {
        XCTAssertEqual(SidebarLayout.standard.shown.count, 7)
        XCTAssertTrue(SidebarLayout.standard.hidden.isEmpty)
        // The core's default for the key is the same list.
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("axion-sidebar-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let settings = try AxionSettings(configDirectory: directory)
        XCTAssertEqual(SidebarLayout(values: settings.values()), .standard)
    }

    func testUnknownIdsAndRepeatsAreDropped() {
        let layout = SidebarLayout(values: [
            SidebarLayout.key: .list([.string("history"), .string("nope"), .string("history"), .string("bookmarks")])
        ])
        XCTAssertEqual(layout.shown, [.history, .bookmarks])
        XCTAssertEqual(layout.hidden.count, 5)
    }

    func testAMissingKeyMeansEveryRowButAnEmptyListMeansNone() {
        XCTAssertEqual(SidebarLayout(values: [:]), .standard)
        XCTAssertTrue(SidebarLayout(values: [SidebarLayout.key: .list([])]).shown.isEmpty)
    }

    func testRemoveAddAndMove() {
        var layout = SidebarLayout.standard
        layout.remove(.history)
        XCTAssertFalse(layout.shown.contains(.history))
        XCTAssertEqual(layout.hidden, [.history])
        layout.add(.history)
        XCTAssertEqual(layout.shown.last, .history)
        layout.add(.history)
        XCTAssertEqual(layout.shown.filter { $0 == .history }.count, 1)
        layout.move(.settings, to: .bookmarks)
        XCTAssertEqual(layout.shown.first, .settings)
        let before = layout
        layout.move(.settings, to: .settings)
        XCTAssertEqual(layout, before)
    }

    func testShiftStopsAtTheEnds() {
        var layout = SidebarLayout(shown: [.bookmarks, .history, .settings])
        layout.shift(.bookmarks, by: -1)
        XCTAssertEqual(layout.shown, [.bookmarks, .history, .settings])
        layout.shift(.bookmarks, by: 1)
        XCTAssertEqual(layout.shown, [.history, .bookmarks, .settings])
        layout.shift(.settings, by: 1)
        XCTAssertEqual(layout.shown.last, .settings)
    }

    func testTheValueRoundTrips() {
        let layout = SidebarLayout(shown: [.readingList, .downloads])
        XCTAssertEqual(SidebarLayout(values: [SidebarLayout.key: layout.value]), layout)
    }
}
