import AxionUI
import CoreGraphics
import Foundation
import XCTest

// The Mac overview's grid (the desktop's numbers), the search over the sets and the frozen
// state while it leaves (pure values).

final class MacOverviewLogicTests: XCTestCase {
    private let grid = MacOverviewGrid()
    private let groupID = UUID()
    private let otherGroupID = UUID()

    private func entry(_ title: String, _ set: TabSet, address: String = "") -> MacOverviewEntry {
        MacOverviewEntry(id: UUID(), set: set, title: title, address: address)
    }

    private func groups() -> [(id: UUID, name: String)] {
        [(id: groupID, name: "Work"), (id: otherGroupID, name: "Fun")]
    }

    // MARK: Grid

    func testColumnsFollowTheWidthUpToFour() {
        XCTAssertEqual(grid.columns(width: 300), 1)
        XCTAssertEqual(grid.columns(width: 700), 2)
        XCTAssertEqual(grid.columns(width: 2000), 4)
    }

    func testCardWidthStaysWithinTheLimits() {
        XCTAssertLessThanOrEqual(grid.cardWidth(width: 3000), 360)
        XCTAssertGreaterThanOrEqual(grid.cardWidth(width: 900), 220)
    }

    func testTheGridIsCentred() {
        let width: CGFloat = 3000
        let count = CGFloat(grid.columns(width: width))
        let used = grid.cardWidth(width: width) * count + 22 * (count - 1)
        XCTAssertEqual(grid.side(width: width), ((width - used) / 2).rounded(.down))
    }

    func testThumbnailAspectFollowsThePageWithinTheTokens() {
        XCTAssertEqual(grid.aspect(page: CGSize(width: 1600, height: 1000)), 1.6, accuracy: 0.001)
        XCTAssertEqual(grid.aspect(page: CGSize(width: 500, height: 1000)), 1.0, accuracy: 0.001)
        XCTAssertEqual(grid.aspect(page: CGSize(width: 4000, height: 1000)), 2.2, accuracy: 0.001)
        XCTAssertEqual(grid.aspect(page: .zero), 1.6, accuracy: 0.001)
    }

    func testRowsAreCutToTheColumns() {
        let rows = grid.rows([1, 2, 3, 4, 5], width: 700)
        XCTAssertEqual(rows, [[1, 2], [3, 4], [5]])
        XCTAssertTrue(grid.rows([Int](), width: 700).isEmpty)
    }

    // MARK: Search

    func testNoQueryListsTheShownSetOnly() {
        let a = entry("Alpha", .normal)
        let b = entry("Beta", .group(groupID))
        let content = MacOverviewSearch.content(
            query: "", entries: [a, b], shownSet: .normal, groups: groups(), hidesPrivate: false)
        XCTAssertEqual(content.cards, [a.id])
        XCTAssertTrue(content.sections.isEmpty)
    }

    func testASearchAlsoListsTheOtherSetsUnderTheirNames() {
        let a = entry("Swift news", .normal)
        let b = entry("Swift docs", .group(groupID))
        let c = entry("Cooking", .group(otherGroupID))
        let content = MacOverviewSearch.content(
            query: "swift", entries: [a, b, c], shownSet: .group(otherGroupID), groups: groups(),
            hidesPrivate: false)
        XCTAssertTrue(content.cards.isEmpty)
        XCTAssertEqual(
            content.sections,
            [MacOverviewSection(set: .normal, tabs: [a.id]), MacOverviewSection(set: .group(groupID), tabs: [b.id])])
    }

    func testTheShownSetIsNotRepeatedAsASection() {
        let a = entry("Swift news", .normal)
        let content = MacOverviewSearch.content(
            query: "swift", entries: [a], shownSet: .normal, groups: groups(), hidesPrivate: false)
        XCTAssertEqual(content.cards, [a.id])
        XCTAssertTrue(content.sections.isEmpty)
    }

    func testAGroupsNameMatchesItsTabs() {
        let b = entry("Docs", .group(groupID))
        let content = MacOverviewSearch.content(
            query: "work", entries: [b], shownSet: .normal, groups: groups(), hidesPrivate: false)
        XCTAssertEqual(content.sections, [MacOverviewSection(set: .group(groupID), tabs: [b.id])])
    }

    func testEveryWordMustMatchTitleOrAddress() {
        let a = entry("Swift news", .normal, address: "https://example.com/blog")
        let content = MacOverviewSearch.content(
            query: "swift blog", entries: [a], shownSet: .normal, groups: [], hidesPrivate: false)
        XCTAssertEqual(content.cards, [a.id])
        let none = MacOverviewSearch.content(
            query: "swift shop", entries: [a], shownSet: .normal, groups: [], hidesPrivate: false)
        XCTAssertTrue(none.isEmpty)
    }

    func testPrivateTabsAreNeverListedUnderAnotherSet() {
        let p = entry("Swift secret", .privateTabs)
        let n = entry("Swift", .normal)
        let content = MacOverviewSearch.content(
            query: "swift", entries: [p, n], shownSet: .group(groupID), groups: groups(), hidesPrivate: false)
        XCTAssertEqual(content.sections, [MacOverviewSection(set: .normal, tabs: [n.id])])
    }

    func testAPrivateSetSearchesItselfOnly() {
        let p = entry("Swift secret", .privateTabs)
        let n = entry("Swift", .normal)
        let content = MacOverviewSearch.content(
            query: "swift", entries: [p, n], shownSet: .privateTabs, groups: [], hidesPrivate: false)
        XCTAssertEqual(content.cards, [p.id])
        XCTAssertTrue(content.sections.isEmpty)
    }

    func testLockedPrivateTabsAreNeverShown() {
        let p = entry("Secret", .privateTabs)
        let content = MacOverviewSearch.content(
            query: "", entries: [p], shownSet: .privateTabs, groups: [], hidesPrivate: true)
        XCTAssertTrue(content.cards.isEmpty)
    }

    // MARK: Frozen state

    func testLeavingFreezesWhatWasShown() {
        var phase = MacOverviewPhase()
        XCTAssertFalse(phase.isShown)
        phase.open()
        XCTAssertTrue(phase.isShown)
        let a = UUID()
        let before = MacOverviewContent(cards: [a])
        phase.leave(freezing: before, focus: a, fromPlus: false)
        XCTAssertFalse(phase.isOpen)
        XCTAssertTrue(phase.isShown)
        XCTAssertTrue(phase.isLeaving)
        // The tabs changed meanwhile: the frozen content is still what is drawn.
        let live = MacOverviewContent(cards: [a, UUID()])
        XCTAssertEqual(phase.displayed(live: live).cards, [a])
        XCTAssertEqual(phase.displayed(live: live).focus, a)
    }

    func testSettlingEndsTheFrozenState() {
        var phase = MacOverviewPhase()
        phase.open()
        phase.leave(freezing: MacOverviewContent(), focus: nil, fromPlus: true)
        XCTAssertTrue(phase.frozen?.fromPlus == true)
        phase.settled()
        XCTAssertFalse(phase.isShown)
        let live = MacOverviewContent(cards: [UUID()])
        XCTAssertEqual(phase.displayed(live: live), live)
    }

    func testOnlyTheFirstLeaveFreezes() {
        var phase = MacOverviewPhase()
        phase.open()
        let first = UUID()
        phase.leave(freezing: MacOverviewContent(cards: [first]), focus: first, fromPlus: false)
        phase.leave(freezing: MacOverviewContent(cards: []), focus: nil, fromPlus: true)
        XCTAssertEqual(phase.frozen?.cards, [first])
        XCTAssertEqual(phase.frozen?.fromPlus, false)
    }

    func testOpeningAgainDropsTheFrozenState() {
        var phase = MacOverviewPhase()
        phase.open()
        phase.leave(freezing: MacOverviewContent(), focus: nil, fromPlus: false)
        phase.open()
        XCTAssertTrue(phase.isOpen)
        XCTAssertNil(phase.frozen)
    }
}
