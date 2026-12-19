import AxionKit
import AxionUI
import Foundation
import XCTest

/// A page host without an engine, for the tab menu tests: it reports the address it was told
/// to load and nothing else.
@MainActor
private final class MenuTestHost: PageHost {
    let view: PlatformView
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?
    private(set) var reloads = 0

    init() {
        view = PlatformView()
    }

    func load(_ url: URL) {
        state.url = url
        onChange?(state, false)
    }

    func goBack() {}
    func goForward() {}
    func reload() { reloads += 1 }
    func stopLoading() {}
    func scrollDown() {}

    func setMuted(_ muted: Bool) {
        state.isMuted = muted
        onChange?(state, false)
    }

    var pageBackgroundColor: PlatformColor? { nil }

    func takeSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) {
        completion(nil)
    }

    func iconLinks(completion: @escaping @MainActor ([FaviconLink]) -> Void) {
        completion([])
    }
}

/// Which rows a tab's menu has (`TabMenuPlan`), without a model.
final class TabMenuPlanTests: XCTestCase {
    private func web(_ address: String, set: TabSet = .normal, pinned: Bool = false) -> BrowserTab {
        var page = PageState()
        page.url = URL(string: address)
        return BrowserTab(page: page, tabSet: set, isPinned: pinned)
    }

    func testAStartPageTabHasNoReloadDuplicateOrLink() {
        let start = BrowserTab()
        let plan = TabMenuPlan.make(tab: start, tabs: [start], groups: [], hasProfile: true)
        XCTAssertFalse(plan.hasPage)
        XCTAssertNil(plan.link)
        XCTAssertFalse(plan.canAddToReadingList)
        XCTAssertFalse(plan.hasOthers)
        XCTAssertFalse(plan.hasRight)
    }

    func testAWebPageHasLinkReadingListReloadAndDuplicate() {
        let page = web("https://a.example/")
        let plan = TabMenuPlan.make(tab: page, tabs: [page], groups: [], hasProfile: true)
        XCTAssertTrue(plan.hasPage)
        XCTAssertEqual(plan.link?.absoluteString, "https://a.example/")
        XCTAssertTrue(plan.canAddToReadingList)
        // Without a profile nothing can be saved.
        XCTAssertFalse(TabMenuPlan.make(tab: page, tabs: [page], groups: [], hasProfile: false).canAddToReadingList)
    }

    func testOnlyWebAddressesCanBeCopiedOrShared() {
        let file = web("file:///tmp/a.html")
        let plan = TabMenuPlan.make(tab: file, tabs: [file], groups: [], hasProfile: true)
        XCTAssertTrue(plan.hasPage)
        XCTAssertNil(plan.link)
    }

    func testCloseOthersAndRightCountOnlyUnpinnedTabsOfTheSameSet() {
        let a = web("https://a.example/")
        let b = web("https://b.example/")
        let pinned = web("https://p.example/", pinned: true)
        let privateTab = web("https://x.example/", set: .privateTabs)
        let c = web("https://c.example/")
        let tabs = [a, pinned, b, privateTab, c]
        XCTAssertEqual(TabMenuPlan.others(of: a.id, in: tabs), [b.id, c.id])
        XCTAssertEqual(TabMenuPlan.right(of: a.id, in: tabs), [b.id, c.id])
        XCTAssertEqual(TabMenuPlan.right(of: b.id, in: tabs), [c.id])
        XCTAssertEqual(TabMenuPlan.right(of: c.id, in: tabs), [])
        let last = TabMenuPlan.make(tab: c, tabs: tabs, groups: [], hasProfile: false)
        XCTAssertTrue(last.hasOthers)
        XCTAssertFalse(last.hasRight)
        // A private tab alone in its set has no others.
        XCTAssertFalse(TabMenuPlan.make(tab: privateTab, tabs: tabs, groups: [], hasProfile: false).hasOthers)
    }

    func testGroupChoicesMarkTheCurrentGroupAndSkipPrivateAndPinnedTabs() {
        let group = TabGroup(name: "Work", color: .blue)
        let other = TabGroup(name: "Fun", color: .red)
        let inGroup = web("https://a.example/", set: .group(group.id))
        let plan = TabMenuPlan.make(tab: inGroup, tabs: [inGroup], groups: [group, other], hasProfile: false)
        XCTAssertTrue(plan.canGroup)
        XCTAssertTrue(plan.inGroup)
        XCTAssertEqual(plan.groups.map(\.name), ["Work", "Fun"])
        XCTAssertEqual(plan.groups.map(\.isCurrent), [true, false])

        let pinned = web("https://p.example/", pinned: true)
        let pinnedPlan = TabMenuPlan.make(tab: pinned, tabs: [pinned], groups: [group], hasProfile: false)
        XCTAssertFalse(pinnedPlan.canGroup)
        XCTAssertTrue(pinnedPlan.groups.isEmpty)
        XCTAssertTrue(pinnedPlan.canPin)

        let privateTab = web("https://x.example/", set: .privateTabs)
        let privatePlan = TabMenuPlan.make(tab: privateTab, tabs: [privateTab], groups: [group], hasProfile: false)
        XCTAssertFalse(privatePlan.canGroup)
        XCTAssertFalse(privatePlan.canPin)
    }

    func testTheAddressMenuNeedsTextToPasteAndAWebPageToCopy() {
        let page = URL(string: "https://a.example/")
        XCTAssertTrue(AddressMenuPlan.make(pasteboardText: "swift", pageURL: page).canPaste)
        XCTAssertFalse(AddressMenuPlan.make(pasteboardText: "  \n", pageURL: page).canPaste)
        XCTAssertFalse(AddressMenuPlan.make(pasteboardText: nil, pageURL: page).canPaste)
        // Without reading the pasteboard (no paste prompt): only whether it holds text.
        XCTAssertTrue(AddressMenuPlan.make(hasPasteboardText: true, pageURL: page).canPaste)
        XCTAssertFalse(AddressMenuPlan.make(hasPasteboardText: false, pageURL: page).canPaste)
        XCTAssertEqual(AddressMenuPlan.make(pasteboardText: nil, pageURL: page).link, page)
        XCTAssertNil(AddressMenuPlan.make(pasteboardText: nil, pageURL: nil).link)
        XCTAssertNil(AddressMenuPlan.make(pasteboardText: nil, pageURL: URL(string: "about:blank")).link)
    }

    func testASavedAddressOffersPrivateOpeningOnlyForWebAddresses() {
        XCTAssertTrue(LinkMenuPlan.make(address: "https://a.example/x").canOpenPrivately)
        XCTAssertFalse(LinkMenuPlan.make(address: "file:///tmp/a").canOpenPrivately)
        XCTAssertFalse(LinkMenuPlan.make(address: "").canOpenPrivately)
    }
}

/// The model actions behind the tab and group menus.
@MainActor
final class TabMenuActionTests: XCTestCase {
    private func makeModel() -> BrowserModel {
        BrowserModel(profile: nil, makeHost: { MenuTestHost() })
    }

    /// The start page tab and three pages (four tabs in the normal set).
    private func modelWithPages() -> BrowserModel {
        let model = makeModel()
        for address in ["https://a.example/", "https://b.example/", "https://c.example/"] {
            model.newTab(url: URL(string: address))
        }
        return model
    }

    func testDuplicateOpensTheSameAddressRightAfterTheTab() throws {
        let model = modelWithPages()
        let ids = model.visibleTabs.map(\.id)
        model.duplicateTab(ids[2])
        let after = model.visibleTabs
        XCTAssertEqual(after.count, 5)
        XCTAssertEqual(after[3].page.url, after[2].page.url)
        XCTAssertEqual(model.selectedTabID, after[3].id)
        // The start page has nothing to duplicate.
        model.duplicateTab(ids[0])
        XCTAssertEqual(model.visibleTabs.count, 5)
    }

    func testCloseOthersKeepsPinnedTabsAndSelectsTheTab() {
        let model = modelWithPages()
        let ids = model.visibleTabs.map(\.id)
        model.setPinned(ids[3], true)
        model.closeOtherTabs(ids[1])
        XCTAssertEqual(Set(model.visibleTabs.map(\.id)), [ids[3], ids[1]])
        XCTAssertEqual(model.selectedTabID, ids[1])
    }

    func testCloseTabsToTheRightClosesOnlyTheOnesAfterIt() {
        let model = modelWithPages()
        let ids = model.visibleTabs.map(\.id)
        model.closeTabsToTheRight(ids[1])
        XCTAssertEqual(model.visibleTabs.map(\.id), [ids[0], ids[1]])
        XCTAssertEqual(model.selectedTabID, ids[1])
    }

    func testAddToNewGroupMovesTheTabAndShowsTheGroup() {
        let model = modelWithPages()
        let ids = model.visibleTabs.map(\.id)
        model.moveTabToNewGroup(ids[2])
        XCTAssertEqual(model.groups.count, 1)
        let group = model.groups[0]
        XCTAssertEqual(model.members(of: .group(group.id)).map(\.id), [ids[2]])
        XCTAssertEqual(model.shownSet, .group(group.id))
        XCTAssertEqual(model.selectedTabID, ids[2])
        XCTAssertEqual(model.members(of: .normal).count, 3)
    }

    func testMovingTheLastTabOutOfAGroupRemovesTheGroup() {
        let model = modelWithPages()
        let ids = model.visibleTabs.map(\.id)
        model.moveTabToNewGroup(ids[2])
        model.moveTab(ids[2], toGroup: nil)
        XCTAssertTrue(model.groups.isEmpty)
        XCTAssertEqual(model.shownSet, .normal)
        XCTAssertEqual(model.members(of: .normal).count, 4)
    }

    func testMovingAnotherTabBetweenGroupsLeavesTheShownSetAlone() {
        let model = modelWithPages()
        let ids = model.visibleTabs.map(\.id)
        model.moveTabToNewGroup(ids[2])
        let first = model.groups[0].id
        model.show(.normal)
        // The selected tab is ids[3]; ids[1] moves while another tab stays shown.
        model.moveTab(ids[1], toGroup: first)
        XCTAssertEqual(model.members(of: .group(first)).count, 2)
        XCTAssertEqual(model.shownSet, .normal)
    }

    func testPinnedAndPrivateTabsCannotJoinAGroup() {
        let model = modelWithPages()
        let ids = model.visibleTabs.map(\.id)
        model.setPinned(ids[1], true)
        model.moveTabToNewGroup(ids[1])
        XCTAssertTrue(model.groups.isEmpty)
        model.newPrivateTab(url: URL(string: "https://x.example/")!)
        let privateID = model.selectedTabID!
        model.moveTabToNewGroup(privateID)
        XCTAssertTrue(model.groups.isEmpty)
        XCTAssertEqual(model.selectedTab?.tabSet, .privateTabs)
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, "https://x.example/")
    }

    func testRenameAndRecolourAGroup() {
        let model = modelWithPages()
        model.moveTabToNewGroup(model.visibleTabs[1].id)
        let id = model.groups[0].id
        model.renameGroup(id, to: "  Work  ")
        XCTAssertEqual(model.groups[0].name, "Work")
        model.setGroupColor(id, .pink)
        XCTAssertEqual(model.groups[0].color, .pink)
    }

    func testUngroupReturnsTheTabsToTheUngroupedSet() {
        let model = modelWithPages()
        let ids = model.visibleTabs.map(\.id)
        model.moveTabToNewGroup(ids[1])
        let id = model.groups[0].id
        model.moveTab(ids[2], toGroup: id)
        model.ungroup(id)
        XCTAssertTrue(model.groups.isEmpty)
        XCTAssertEqual(model.members(of: .normal).count, 4)
        XCTAssertEqual(model.shownSet, .normal)
    }

    func testCloseGroupClosesItsTabsAndTheGroup() {
        let model = modelWithPages()
        let ids = model.visibleTabs.map(\.id)
        model.moveTabToNewGroup(ids[1])
        let id = model.groups[0].id
        model.moveTab(ids[2], toGroup: id)
        model.closeGroup(id)
        XCTAssertTrue(model.groups.isEmpty)
        XCTAssertEqual(model.tabs.count, 2)
        XCTAssertEqual(model.shownSet, .normal)
    }
}
