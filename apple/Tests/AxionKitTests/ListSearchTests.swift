import AxionKit
import Foundation
import XCTest

final class ListFilterTests: XCTestCase {
    func testEmptyQueryKeepsEverything() {
        XCTAssertEqual(ListFilter.filter(["a", "b"], query: "  ", fields: { [$0] }), ["a", "b"])
        XCTAssertFalse(ListFilter.isSearching(" \n"))
    }

    func testCaseAndDiacriticsAreIgnored() {
        XCTAssertTrue(ListFilter.matches("CAFE", in: ["Café Müller"]))
        XCTAssertTrue(ListFilter.matches("muller", in: ["Café Müller"]))
        XCTAssertFalse(ListFilter.matches("tea", in: ["Café Müller"]))
    }

    func testEveryWordMustMatchSomeField() {
        let fields = ["Rust Book", "https://doc.rust-lang.org/book"]
        XCTAssertTrue(ListFilter.matches("book rust-lang", in: fields))
        XCTAssertFalse(ListFilter.matches("book python", in: fields))
    }

    func testRowsMatchTitleAndAddress() {
        let item = ReadingListItem(
            id: 1, url: "https://www.example.org/article", title: "Swift Concurrency", addedAt: Date(), readAt: nil,
            preview: nil)
        XCTAssertTrue(ListFilter.matches("concurrency", in: item.searchFields))
        XCTAssertTrue(ListFilter.matches("example.org", in: item.searchFields))
        XCTAssertFalse(ListFilter.matches("kotlin", in: item.searchFields))
        let history = HistoryItem(url: "https://a.example/two", title: "Zwei", visitCount: 1, lastVisit: Date())
        XCTAssertTrue(ListFilter.matches("a.example zwei", in: history.searchFields))
    }

    func testWebsiteDataAndSiteListsUseTheSameRule() {
        let sites = [
            WebsiteDataSite(name: "example.com", types: []), WebsiteDataSite(name: "Bücher.de", types: []),
        ]
        XCTAssertEqual(WebsiteDataSite.filter(sites, search: "bucher").map(\.name), ["Bücher.de"])
        var overrides = SiteOverrides()
        overrides.javascript = .block
        let table = SiteSettingsTable(sites: ["b.example": overrides, "a.test": overrides])
        XCTAssertEqual(table.configuredHosts(), ["a.test", "b.example"])
        XCTAssertEqual(table.configuredHosts(matching: "EXAMPLE"), ["b.example"])
    }
}

final class HistoryDayExpansionTests: XCTestCase {
    private var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        return calendar
    }

    func testOnlyTodayIsOpenAtFirst() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let today = calendar.startOfDay(for: now)
        let yesterday = calendar.date(byAdding: .day, value: -1, to: today)!
        let expansion = HistoryDayExpansion()
        XCTAssertTrue(expansion.isExpanded(today, searching: false, now: now, calendar: calendar))
        XCTAssertFalse(expansion.isExpanded(yesterday, searching: false, now: now, calendar: calendar))
    }

    func testTogglingOpensAnOlderDayAndClosesToday() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let today = calendar.startOfDay(for: now)
        let older = calendar.date(byAdding: .day, value: -5, to: today)!
        var expansion = HistoryDayExpansion()
        expansion.set(true, day: older, searching: false, now: now, calendar: calendar)
        expansion.set(false, day: today, searching: false, now: now, calendar: calendar)
        XCTAssertTrue(expansion.isExpanded(older, searching: false, now: now, calendar: calendar))
        XCTAssertFalse(expansion.isExpanded(today, searching: false, now: now, calendar: calendar))
        // Back to the default: nothing is remembered.
        expansion.set(false, day: older, searching: false, now: now, calendar: calendar)
        expansion.set(true, day: today, searching: false, now: now, calendar: calendar)
        XCTAssertEqual(expansion, HistoryDayExpansion())
    }

    func testSearchingOpensEveryDayAndIgnoresToggles() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let older = calendar.date(byAdding: .day, value: -9, to: calendar.startOfDay(for: now))!
        var expansion = HistoryDayExpansion()
        XCTAssertTrue(expansion.isExpanded(older, searching: true, now: now, calendar: calendar))
        expansion.set(false, day: older, searching: true, now: now, calendar: calendar)
        XCTAssertEqual(expansion, HistoryDayExpansion())
        XCTAssertFalse(expansion.isExpanded(older, searching: false, now: now, calendar: calendar))
    }
}

final class PrivateLockStateTests: XCTestCase {
    private let on = PrivateLockSettings(enabled: true, afterMinutes: 0)
    private let start = Date(timeIntervalSince1970: 1_000)

    func testStartsLockedAndUnlocks() {
        var state = PrivateLockState()
        XCTAssertTrue(state.isCovering(settings: on))
        XCTAssertTrue(state.offersUnlock(settings: on))
        state.unlock()
        XCTAssertFalse(state.isCovering(settings: on))
    }

    func testNothingIsCoveredWhenTheSettingIsOff() {
        var state = PrivateLockState()
        let off = PrivateLockSettings(enabled: false)
        XCTAssertFalse(state.isCovering(settings: off))
        state.phaseChanged(to: .inactive, now: start, settings: off)
        XCTAssertFalse(state.isCovering(settings: off))
    }

    func testEnteringThePrivateSetLocksAgain() {
        var state = PrivateLockState()
        state.unlock()
        state.enterPrivateSet()
        XCTAssertTrue(state.isCovering(settings: on))
    }

    func testInactiveCoversForTheAppSwitcherWithoutLocking() {
        var state = PrivateLockState()
        state.unlock()
        state.phaseChanged(to: .inactive, now: start, settings: on)
        XCTAssertTrue(state.isCovering(settings: on))
        XCTAssertFalse(state.offersUnlock(settings: on))
        state.phaseChanged(to: .active, now: start.addingTimeInterval(1), settings: on)
        XCTAssertFalse(state.isCovering(settings: on))
    }

    func testReturningFromTheBackgroundLocksImmediatelyByDefault() {
        var state = PrivateLockState()
        state.unlock()
        state.phaseChanged(to: .inactive, now: start, settings: on)
        state.phaseChanged(to: .background, now: start, settings: on)
        state.phaseChanged(to: .active, now: start.addingTimeInterval(2), settings: on)
        XCTAssertTrue(state.isCovering(settings: on))
        XCTAssertTrue(state.offersUnlock(settings: on))
    }

    func testTheGracePeriodKeepsAShortAbsenceUnlocked() {
        let settings = PrivateLockSettings(enabled: true, afterMinutes: 5)
        var state = PrivateLockState()
        state.unlock()
        state.phaseChanged(to: .background, now: start, settings: settings)
        state.phaseChanged(to: .active, now: start.addingTimeInterval(4 * 60), settings: settings)
        XCTAssertFalse(state.isCovering(settings: settings))
        state.phaseChanged(to: .background, now: start.addingTimeInterval(500), settings: settings)
        state.phaseChanged(to: .active, now: start.addingTimeInterval(500 + 5 * 60), settings: settings)
        XCTAssertTrue(state.isCovering(settings: settings))
    }

    func testTheSystemPromptMakingTheAppInactiveDoesNotRelock() {
        var state = PrivateLockState()
        // The Face ID sheet: active -> inactive -> unlock -> active.
        state.phaseChanged(to: .inactive, now: start, settings: on)
        state.unlock()
        state.phaseChanged(to: .active, now: start.addingTimeInterval(3), settings: on)
        XCTAssertFalse(state.isCovering(settings: on))
    }
}
