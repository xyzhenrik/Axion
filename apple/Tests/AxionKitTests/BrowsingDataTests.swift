import AxionKit
import Foundation
import XCTest

final class ClearRangeTests: XCTestCase {
    private var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        return calendar
    }

    /// 2026-12-18 15:30:00 UTC
    private var now: Date {
        calendar.date(from: DateComponents(year: 2026, month: 12, day: 18, hour: 15, minute: 30))!
    }

    func testRelativeRanges() {
        XCTAssertEqual(ClearRange.lastHour.start(now: now, calendar: calendar), now.addingTimeInterval(-3600))
        XCTAssertEqual(ClearRange.lastDay.start(now: now, calendar: calendar), now.addingTimeInterval(-86400))
        XCTAssertEqual(ClearRange.lastWeek.start(now: now, calendar: calendar), now.addingTimeInterval(-604_800))
    }

    func testTodayStartsAtMidnightOfTheCalendar() throws {
        let start = try XCTUnwrap(ClearRange.today.start(now: now, calendar: calendar))
        XCTAssertEqual(start, calendar.startOfDay(for: now))
        XCTAssertEqual(now.timeIntervalSince(start), 15.5 * 3600, accuracy: 1)
    }

    func testAllTimeHasNoStartAndIsZeroSeconds() {
        XCTAssertNil(ClearRange.allTime.start(now: now, calendar: calendar))
        XCTAssertEqual(ClearRange.allTime.startSeconds(now: now, calendar: calendar), 0)
        XCTAssertEqual(
            ClearRange.lastHour.startSeconds(now: now, calendar: calendar),
            Int64(now.timeIntervalSince1970) - 3600)
    }

    func testRawValuesAreTheCoreConfigNames() {
        XCTAssertEqual(ClearRange.allCases.map(\.rawValue), ["last_hour", "last_day", "today", "last_week", "all_time"])
        XCTAssertEqual(ClearRange(rawValue: "last_week"), .lastWeek)
        XCTAssertNil(ClearRange(rawValue: "yesterday"))
    }
}

final class WebsiteDataTypeTests: XCTestCase {
    func testChoicesMapToWebKitTypes() {
        XCTAssertTrue(WebsiteDataTypeNames.types(for: []).isEmpty)
        XCTAssertTrue(WebsiteDataTypeNames.types(for: [.history, .downloads]).isEmpty)
        let site = WebsiteDataTypeNames.types(for: .cookiesAndSiteData)
        XCTAssertTrue(site.contains(WebsiteDataTypeNames.cookies))
        XCTAssertTrue(site.contains(WebsiteDataTypeNames.localStorage))
        XCTAssertTrue(site.contains(WebsiteDataTypeNames.indexedDB))
        XCTAssertFalse(site.contains(WebsiteDataTypeNames.diskCache))
        let cache = WebsiteDataTypeNames.types(for: .cache)
        XCTAssertEqual(cache, WebsiteDataTypeNames.cache)
        XCTAssertEqual(WebsiteDataTypeNames.types(for: .all), site.union(cache))
    }
}

final class WebsiteDataStoreIdentifierTests: XCTestCase {
    private func temporaryDirectory() throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("axion-store-id-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: url) }
        return url
    }

    func testTheSameProfileGetsTheSameIdentifierEveryTime() throws {
        let profile = try temporaryDirectory()
        let first = WebsiteDataStoreIdentifier.load(in: profile)
        XCTAssertEqual(WebsiteDataStoreIdentifier.load(in: profile), first)
        XCTAssertEqual(WebsiteDataStoreIdentifier.load(in: profile), first)
    }

    func testEveryAccountHasItsOwnIdentifier() throws {
        let one = WebsiteDataStoreIdentifier.load(in: try temporaryDirectory())
        let two = WebsiteDataStoreIdentifier.load(in: try temporaryDirectory())
        XCTAssertNotEqual(one, two)
    }

    func testTheIdentifierIsKeptInTheProfileFolder() throws {
        let profile = try temporaryDirectory()
        let id = WebsiteDataStoreIdentifier.load(in: profile)
        let text = try String(
            contentsOf: profile.appendingPathComponent(WebsiteDataStoreIdentifier.fileName), encoding: .utf8)
        XCTAssertEqual(UUID(uuidString: text), id)
    }

    func testAnExistingIdentifierIsRead() throws {
        let profile = try temporaryDirectory()
        let wanted = UUID()
        try ("\n" + wanted.uuidString + "\n").write(
            to: profile.appendingPathComponent(WebsiteDataStoreIdentifier.fileName), atomically: true,
            encoding: .utf8)
        XCTAssertEqual(WebsiteDataStoreIdentifier.load(in: profile), wanted)
    }

    func testADamagedFileIsReplacedWithANewIdentifier() throws {
        let profile = try temporaryDirectory()
        let file = profile.appendingPathComponent(WebsiteDataStoreIdentifier.fileName)
        try "not an identifier".write(to: file, atomically: true, encoding: .utf8)
        let id = WebsiteDataStoreIdentifier.load(in: profile)
        XCTAssertEqual(WebsiteDataStoreIdentifier.load(in: profile), id)
        XCTAssertEqual(UUID(uuidString: try String(contentsOf: file, encoding: .utf8)), id)
    }

    func testAMissingProfileFolderIsCreated() throws {
        let profile = try temporaryDirectory().appendingPathComponent("nested/profile")
        let id = WebsiteDataStoreIdentifier.load(in: profile)
        XCTAssertEqual(WebsiteDataStoreIdentifier.load(in: profile), id)
    }
}

final class WebsiteDataSiteTests: XCTestCase {
    func testRecordsOfTheSameSiteAreMergedAndSorted() {
        let sites = WebsiteDataSite.merge([
            (name: "zeta.org", types: ["cookies"]),
            (name: "Alpha.com", types: ["cookies"]),
            (name: "zeta.org", types: ["localStorage"]),
            (name: "", types: ["cookies"]),
        ])
        XCTAssertEqual(sites.map(\.name), ["Alpha.com", "zeta.org"])
        XCTAssertEqual(sites[1].types, ["cookies", "localStorage"])
    }

    func testFilterIgnoresCaseAndEmptySearchKeepsAll() {
        let sites = WebsiteDataSite.merge([
            (name: "example.com", types: []), (name: "Swift.org", types: []),
        ])
        XCTAssertEqual(WebsiteDataSite.filter(sites, search: "  ").count, 2)
        XCTAssertEqual(WebsiteDataSite.filter(sites, search: "SWIFT").map(\.name), ["Swift.org"])
        XCTAssertTrue(WebsiteDataSite.filter(sites, search: "nothing").isEmpty)
    }
}

final class PageDialogQueueTests: XCTestCase {
    private func alert(_ text: String = "hi") -> PageDialogRequest {
        PageDialogRequest(kind: .alert, message: text, host: "example.com")
    }

    func testDialogsAreShownOneAfterTheOther() {
        var queue = PageDialogQueue()
        let first = alert("1")
        let second = alert("2")
        XCTAssertTrue(queue.enqueue(first))
        XCTAssertTrue(queue.enqueue(second))
        XCTAssertEqual(queue.current, first)
        XCTAssertEqual(queue.finishCurrent(), first)
        XCTAssertEqual(queue.current, second)
        XCTAssertEqual(queue.finishCurrent(), second)
        XCTAssertNil(queue.current)
        XCTAssertNil(queue.finishCurrent())
    }

    func testSuppressionIsOfferedFromTheThirdDialogOn() {
        var queue = PageDialogQueue()
        for number in 1...4 { queue.enqueue(alert("\(number)")) }
        // First and second: no option.
        XCTAssertFalse(queue.offersSuppression)
        queue.finishCurrent()
        XCTAssertFalse(queue.offersSuppression)
        queue.finishCurrent()
        // The third one has it, and the fourth.
        XCTAssertTrue(queue.offersSuppression)
        queue.finishCurrent()
        XCTAssertTrue(queue.offersSuppression)
    }

    func testDialogsOneByOneCountToo() {
        var queue = PageDialogQueue()
        for _ in 1...2 {
            queue.enqueue(alert())
            queue.finishCurrent()
        }
        queue.enqueue(alert())
        XCTAssertTrue(queue.offersSuppression)
    }

    func testSuppressingDropsAllAndRefusesNewOnes() {
        var queue = PageDialogQueue()
        let shown = alert("1")
        let waiting = alert("2")
        queue.enqueue(shown)
        queue.enqueue(waiting)
        XCTAssertEqual(queue.suppress().map(\.id), [shown.id, waiting.id])
        XCTAssertNil(queue.current)
        XCTAssertTrue(queue.isSuppressed)
        XCTAssertFalse(queue.enqueue(alert("3")))
        XCTAssertNil(queue.current)
    }

    func testPermissionQuestionsAreNeverBlockedAndHaveNoSuppression() {
        var queue = PageDialogQueue()
        queue.enqueue(alert())
        _ = queue.suppress()
        let question = PageDialogRequest(kind: .permission, message: "motion", host: "example.com")
        XCTAssertTrue(queue.enqueue(question))
        XCTAssertEqual(queue.current, question)
        XCTAssertFalse(queue.offersSuppression)
    }

    func testANavigationStartsOver() {
        var queue = PageDialogQueue()
        for _ in 1...3 { queue.enqueue(alert()) }
        _ = queue.suppress()
        queue.enqueue(alert())  // refused
        XCTAssertEqual(queue.reset().count, 0)
        XCTAssertFalse(queue.isSuppressed)
        XCTAssertEqual(queue.shownCount, 0)
        XCTAssertTrue(queue.enqueue(alert()))
        XCTAssertFalse(queue.offersSuppression)
        XCTAssertEqual(queue.reset().count, 1)
    }
}
