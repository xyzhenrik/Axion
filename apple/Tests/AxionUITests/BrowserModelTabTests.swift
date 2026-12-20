import AxionKit
import AxionUI
import Foundation
import Observation
import XCTest

/// A page host without an engine: it remembers what the model asked of it and reports the
/// states a test gives it.
@MainActor
private final class FakePageHost: PageHost {
    let view: PlatformView
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?
    /// Every `setMuted` call, in order.
    private(set) var mutedCalls: [Bool] = []

    init() {
        view = PlatformView()
    }

    func load(_ url: URL) {
        state.url = url
        onChange?(state, false)
    }

    /// How often the model asked the engine to go back or forward.
    private(set) var backCalls = 0
    private(set) var forwardCalls = 0

    func goBack() { backCalls += 1 }
    func goForward() { forwardCalls += 1 }
    func reload() {}
    func stopLoading() {}
    func scrollDown() {}

    func setMuted(_ muted: Bool) {
        mutedCalls.append(muted)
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

    /// The engine's own back/forward list changes (its first item has nothing before it).
    func setNavigation(back: Bool, forward: Bool) {
        state.canGoBack = back
        state.canGoForward = forward
        onChange?(state, false)
    }

    /// The page starts or stops playing audio.
    func playAudio(_ playing: Bool) {
        state.isPlayingAudio = playing
        onChange?(state, false)
    }

    /// A state from the engine that knows nothing of the tab's mute (a new page's first one).
    func publishUnmuted() {
        var next = state
        next.isMuted = false
        onChange?(next, false)
    }
}

/// Set when an observed value changed (`withObservationTracking` calls back from any thread).
private final class ObservationFlag: @unchecked Sendable {
    var value = false
}

/// The hosts a model made, in order (a tab's host is made when it first opens a page).
private final class HostLog {
    var hosts: [FakePageHost] = []
}

@MainActor
final class BrowserModelTabTests: XCTestCase {
    private var log = HostLog()

    private func makeModel() -> BrowserModel {
        let log = HostLog()
        self.log = log
        return BrowserModel(profile: nil, makeHost: {
            let host = FakePageHost()
            log.hosts.append(host)
            return host
        })
    }

    /// A model with the start page tab and three pages (four tabs in the normal set).
    private func modelWithFourTabs() -> BrowserModel {
        let model = makeModel()
        for address in ["https://a.example/", "https://b.example/", "https://c.example/"] {
            model.newTab(url: URL(string: address))
        }
        return model
    }

    private func tab(_ model: BrowserModel, _ id: UUID) -> BrowserTab? {
        model.tabs.first { $0.id == id }
    }

    // MARK: What the chrome observes

    func testTheSelectedTabFollowsOnlyItsOwnChanges() throws {
        let model = modelWithFourTabs()
        let ids = model.visibleTabs.map(\.id)
        XCTAssertEqual(model.selectedTab?.id, ids[3])
        let fired = ObservationFlag()
        withObservationTracking {
            _ = model.selectedTab
        } onChange: {
            fired.value = true
        }
        // Another tab's page changes: the chrome (which reads only `selectedTab`) is not told.
        log.hosts[0].playAudio(true)
        XCTAssertEqual(tab(model, ids[1])?.page.isPlayingAudio, true)
        XCTAssertFalse(fired.value)
        // The selected tab's own change is.
        log.hosts[2].setNavigation(back: true, forward: false)
        XCTAssertTrue(fired.value)
        XCTAssertEqual(model.selectedTab?.page.canGoBack, true)
        // Selecting another tab shows its values.
        model.select(ids[1])
        XCTAssertEqual(model.selectedTab?.id, ids[1])
        XCTAssertEqual(model.selectedTab?.page.isPlayingAudio, true)
        model.close(ids[1])
        XCTAssertEqual(model.selectedTab?.id, model.selectedTabID)
        XCTAssertNotNil(model.selectedTab)
    }

    func testAnUnchangedAddressIsNotWrittenAgain() {
        let model = modelWithFourTabs()
        XCTAssertEqual(model.addressText, "https://c.example/")
        let fired = ObservationFlag()
        withObservationTracking {
            _ = model.addressText
        } onChange: {
            fired.value = true
        }
        // A state change of the shown page with the same address.
        log.hosts[2].setNavigation(back: true, forward: false)
        model.endEditing()
        XCTAssertFalse(fired.value)
        XCTAssertEqual(model.addressText, "https://c.example/")
    }

    func testTheIPadPanelStartsEditingWithTheShownAddress() {
        let model = modelWithFourTabs()
        model.addressText = "left over"
        model.beginAddressEditing()
        XCTAssertTrue(model.isEditingAddress)
        XCTAssertEqual(model.addressText, "https://c.example/")
        // Asking again while the panel is open keeps what was typed.
        model.addressText = "typed"
        model.beginAddressEditing()
        XCTAssertEqual(model.addressText, "typed")
        model.endEditing()
        XCTAssertFalse(model.isEditingAddress)
        XCTAssertEqual(model.addressText, "https://c.example/")
    }

    // MARK: Pin

    func testPinnedTabsComeFirstInTheirSet() {
        let model = modelWithFourTabs()
        let ids = model.visibleTabs.map(\.id)
        XCTAssertEqual(ids.count, 4)

        model.setPinned(ids[2], true)
        XCTAssertEqual(model.visibleTabs.map(\.id), [ids[2], ids[0], ids[1], ids[3]])
        // A second pinned tab goes to the end of the pinned ones.
        model.setPinned(ids[3], true)
        XCTAssertEqual(model.visibleTabs.map(\.id), [ids[2], ids[3], ids[0], ids[1]])
        XCTAssertEqual(model.visibleTabs.filter(\.isPinned).map(\.id), [ids[2], ids[3]])
        // Unpinning puts a tab right after the pinned ones.
        model.setPinned(ids[2], false)
        XCTAssertEqual(model.visibleTabs.map(\.id), [ids[3], ids[2], ids[0], ids[1]])
        // New tabs open after the pinned tabs.
        model.newTab()
        XCTAssertEqual(model.visibleTabs.first?.id, ids[3])
        XCTAssertEqual(model.visibleTabs.last?.isPinned, false)
    }

    func testTogglePinnedAndPinningTwiceChangesNothing() {
        let model = modelWithFourTabs()
        let ids = model.visibleTabs.map(\.id)
        model.togglePinned(ids[1])
        XCTAssertEqual(tab(model, ids[1])?.isPinned, true)
        model.setPinned(ids[1], true)
        XCTAssertEqual(model.visibleTabs.map(\.id), [ids[1], ids[0], ids[2], ids[3]])
        model.togglePinned(ids[1])
        XCTAssertEqual(tab(model, ids[1])?.isPinned, false)
        XCTAssertEqual(model.visibleTabs.map(\.id), [ids[1], ids[0], ids[2], ids[3]])
    }

    func testPinningStaysInsideTheTabsSet() throws {
        let model = makeModel()
        model.newGroup(name: "Work")
        model.newTab(url: URL(string: "https://work.example/"))
        let groupID = try XCTUnwrap(model.groups.first?.id)
        let groupTabs = model.members(of: .group(groupID)).map(\.id)
        model.show(.normal)
        model.newTab(url: URL(string: "https://home.example/"))
        let normal = model.members(of: .normal).map(\.id)
        XCTAssertEqual(normal.count, 2)

        model.setPinned(normal[1], true)
        XCTAssertEqual(model.members(of: .normal).map(\.id), [normal[1], normal[0]])
        XCTAssertEqual(model.members(of: .group(groupID)).map(\.id), groupTabs)
        // Pinning a group's last tab leaves it in its group.
        model.setPinned(groupTabs[1], true)
        XCTAssertEqual(model.members(of: .group(groupID)).map(\.id), [groupTabs[1], groupTabs[0]])
        XCTAssertEqual(model.members(of: .normal).map(\.id), [normal[1], normal[0]])
    }

    func testPrivateTabsCannotBePinned() {
        let model = makeModel()
        model.newPrivateTab()
        guard let id = model.selectedTabID else { return XCTFail("no private tab") }
        XCTAssertEqual(tab(model, id)?.canPin, false)
        model.setPinned(id, true)
        XCTAssertEqual(tab(model, id)?.isPinned, false)
    }

    func testStartPageKeepsPinAndMute() {
        let model = modelWithFourTabs()
        let ids = model.visibleTabs.map(\.id)
        model.select(ids[2])
        model.setPinned(ids[2], true)
        model.toggleMute(ids[2])
        model.showStartPage()
        XCTAssertEqual(tab(model, ids[2])?.isStartPage, true)
        XCTAssertEqual(tab(model, ids[2])?.isPinned, true)
        XCTAssertEqual(tab(model, ids[2])?.page.isMuted, true)
        XCTAssertEqual(model.visibleTabs.first?.id, ids[2])
    }

    // MARK: Mute

    func testMuteToggleReachesTheHostAndOutlivesItsStates() throws {
        let model = makeModel()
        model.open(try XCTUnwrap(URL(string: "https://music.example/")))
        let id = try XCTUnwrap(model.selectedTabID)
        let host = try XCTUnwrap(log.hosts.last)

        model.toggleMute(id)
        XCTAssertEqual(tab(model, id)?.page.isMuted, true)
        XCTAssertEqual(host.mutedCalls, [true])
        // The engine's next state does not unmute the tab.
        host.publishUnmuted()
        XCTAssertEqual(tab(model, id)?.page.isMuted, true)

        model.toggleMute(id)
        XCTAssertEqual(tab(model, id)?.page.isMuted, false)
        XCTAssertEqual(host.mutedCalls, [true, false])
        // Setting the same state again does not ask the host.
        model.setMuted(id, false)
        XCTAssertEqual(host.mutedCalls, [true, false])
    }

    func testMuteBeforeThePageLoadsReachesTheNewHost() throws {
        let model = makeModel()
        let id = try XCTUnwrap(model.selectedTabID)
        XCTAssertTrue(log.hosts.isEmpty, "the start page has no host")
        model.setMuted(id, true)
        model.open(try XCTUnwrap(URL(string: "https://video.example/")))
        let host = try XCTUnwrap(log.hosts.last)
        XCTAssertEqual(host.mutedCalls, [true])
        XCTAssertEqual(tab(model, id)?.page.isMuted, true)
    }

    func testSpeakerShowsWhilePlayingOrMuted() throws {
        let model = makeModel()
        model.open(try XCTUnwrap(URL(string: "https://radio.example/")))
        let id = try XCTUnwrap(model.selectedTabID)
        let host = try XCTUnwrap(log.hosts.last)
        XCTAssertEqual(tab(model, id)?.showsSpeaker, false)

        host.playAudio(true)
        XCTAssertEqual(tab(model, id)?.page.isPlayingAudio, true)
        XCTAssertEqual(tab(model, id)?.showsSpeaker, true)
        host.playAudio(false)
        XCTAssertEqual(tab(model, id)?.showsSpeaker, false)
        // A muted tab keeps its (crossed out) speaker, as on the desktop.
        model.toggleMute(id)
        XCTAssertEqual(tab(model, id)?.showsSpeaker, true)
    }

    // MARK: --demo-audio

    func testDemoAudioMarksTabTwoAndPinsTabThree() throws {
        let model = modelWithFourTabs()
        let ids = model.visibleTabs.map(\.id)
        model.applyDemoAudio()
        XCTAssertEqual(tab(model, ids[1])?.page.isPlayingAudio, true)
        XCTAssertEqual(tab(model, ids[2])?.isPinned, true)
        XCTAssertEqual(model.visibleTabs.map(\.id), [ids[2], ids[0], ids[1], ids[3]])
        // The mark outlives the page's own states.
        let host = try XCTUnwrap(log.hosts.first)
        host.playAudio(false)
        XCTAssertEqual(tab(model, ids[1])?.page.isPlayingAudio, true)
    }
}

/// The Reading List through the model (the Quick Access panel's and the menus' actions) on a
/// real profile in a directory of its own.
@MainActor
final class BrowserModelReadingListTests: XCTestCase {
    private var log = HostLog()

    private func makeModel() -> BrowserModel {
        let log = HostLog()
        self.log = log
        return BrowserModel(profile: nil, makeHost: {
            let host = FakePageHost()
            log.hosts.append(host)
            return host
        })
    }

    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-ui-reading-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    func testAddOpenMarkAndClear() throws {
        let profile = try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
        let model = BrowserModel(profile: profile, makeHost: { FakePageHost() })
        // The start page cannot be saved.
        XCTAssertFalse(model.canAddSelectedToReadingList)

        model.newTab(url: URL(string: "https://a.example/page"))
        XCTAssertTrue(model.canAddSelectedToReadingList)
        model.addSelectedToReadingList()
        model.addToReadingList(try XCTUnwrap(URL(string: "https://b.example/")), title: "B")
        model.addToReadingList(try XCTUnwrap(URL(string: "file:///tmp/x.html")), title: "no")
        XCTAssertEqual(model.readingList.map(\.url), ["https://b.example/", "https://a.example/page"])

        let b = try XCTUnwrap(model.readingList.first)
        model.openReadingItem(b)
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, "https://b.example/")
        XCTAssertTrue(model.readingList.first(where: { $0.id == b.id })?.isRead == true)
        model.setRead(b, false)
        XCTAssertFalse(model.readingList.contains(where: \.isRead))
        model.setRead(b, true)
        model.clearReadReadingItems()
        XCTAssertEqual(model.readingList.map(\.url), ["https://a.example/page"])
        let a = try XCTUnwrap(model.readingList.first)
        model.removeReadingItem(a)
        XCTAssertTrue(model.readingList.isEmpty)
        XCTAssertNil(model.errorMessage)
    }

    // MARK: Tab search and bar swipe

    /// A model with the start page tab and three pages (four tabs in the normal set).
    private func modelWithFourTabs() -> BrowserModel {
        let model = BrowserModel(profile: nil, makeHost: { FakePageHost() })
        for address in ["https://a.example/", "https://b.example/", "https://c.example/"] {
            model.newTab(url: URL(string: address))
        }
        return model
    }

    func testTabSearchMatchesTitleAndAddress() {
        let model = modelWithFourTabs()
        XCTAssertEqual(model.visibleTabs(matching: "").count, 4)
        XCTAssertEqual(model.visibleTabs(matching: "  ").count, 4)
        XCTAssertEqual(model.visibleTabs(matching: "B.EXAMPLE").compactMap(\.page.url?.host), ["b.example"])
        XCTAssertTrue(model.visibleTabs(matching: "nothing like this").isEmpty)

        let tabs = [
            BrowserTab(page: PageState(url: URL(string: "https://x.example/"), title: "Café Menü")),
            BrowserTab(page: PageState(url: URL(string: "https://y.example/"), title: "Other")),
        ]
        XCTAssertEqual(BrowserModel.filter(tabs, matching: "cafe menu").count, 1)
        XCTAssertEqual(BrowserModel.filter(tabs, matching: "example other").count, 1)
    }

    func testNeighbourTabDoesNotWrap() {
        let model = modelWithFourTabs()
        let ids = model.visibleTabs.map(\.id)
        model.select(ids[0])
        XCTAssertFalse(model.selectNeighbourTab(step: -1))
        XCTAssertEqual(model.selectedTabID, ids[0])
        XCTAssertTrue(model.selectNeighbourTab(step: 1))
        XCTAssertEqual(model.selectedTabID, ids[1])
        model.select(ids[3])
        XCTAssertFalse(model.selectNeighbourTab(step: 1))
        XCTAssertTrue(model.selectNeighbourTab(step: -1))
        XCTAssertEqual(model.selectedTabID, ids[2])
    }

    func testBarSwipeDecision() {
        XCTAssertEqual(BarSwipe.decide(translation: CGSize(width: 90, height: 5), velocityX: 0), .previousTab)
        XCTAssertEqual(BarSwipe.decide(translation: CGSize(width: -90, height: 5), velocityX: 0), .nextTab)
        // A flick is enough.
        XCTAssertEqual(BarSwipe.decide(translation: CGSize(width: -30, height: 2), velocityX: -900), .nextTab)
        // Too short and slow, or mostly vertical.
        XCTAssertNil(BarSwipe.decide(translation: CGSize(width: 30, height: 0), velocityX: 100))
        XCTAssertNil(BarSwipe.decide(translation: CGSize(width: 80, height: 70), velocityX: 0))
        XCTAssertEqual(BarSwipe.previousTab.step, -1)
        XCTAssertEqual(BarSwipe.nextTab.step, 1)
    }

    func testMotionFollowsReduceMotion() {
        for motion in AxionMotion.allCases {
            XCTAssertGreaterThan(motion.spec.duration, 0)
            XCTAssertGreaterThanOrEqual(motion.spec.bounce, 0)
        }
        XCTAssertEqual(AxionMotion.overview.spec.duration, 0.30)
        XCTAssertEqual(AxionMotion.overview.animation(reduceMotion: true), .easeInOut(duration: AxionMotion.reducedFade))
    }

    // MARK: Back to the start page

    private func address(_ text: String) -> URL { URL(string: text)! }

    func testBackFromTheFirstPageReturnsToTheStartPageAndForwardComesBack() throws {
        let model = makeModel()
        XCTAssertFalse(model.canGoBack)
        model.open(address("https://a.example/"))
        let host = try XCTUnwrap(log.hosts.first)
        host.setNavigation(back: false, forward: false)
        // The first page has nothing before it in WebKit, but the start page.
        XCTAssertTrue(model.canGoBack)
        XCTAssertFalse(model.canGoForward)
        XCTAssertTrue(model.canSwipeBackToHome)

        model.goBack()
        XCTAssertEqual(host.backCalls, 0)
        XCTAssertEqual(model.selectedTab?.showsHome, true)
        XCTAssertEqual(model.selectedTab?.isStartPage, true)
        XCTAssertEqual(model.addressText, "")
        XCTAssertFalse(model.canGoBack)
        XCTAssertTrue(model.canGoForward)
        XCTAssertFalse(model.canSwipeBackToHome)
        XCTAssertEqual(model.selectedTab?.displayTitle(Localizer(language: "en")), "Start Page")
        // The page stays loaded behind the start page.
        XCTAssertEqual(log.hosts.count, 1)
        XCTAssertEqual(model.selectedTab?.page.url, address("https://a.example/"))

        model.goForward()
        XCTAssertEqual(host.forwardCalls, 0)
        XCTAssertEqual(model.selectedTab?.showsHome, false)
        XCTAssertEqual(model.selectedTab?.isStartPage, false)
        XCTAssertEqual(model.addressText, "https://a.example/")
        XCTAssertTrue(model.canGoBack)
        XCTAssertFalse(model.canGoForward)
    }

    func testBackWalksWebKitsListBeforeItReturnsToTheStartPage() throws {
        let model = makeModel()
        model.open(address("https://a.example/"))
        let host = try XCTUnwrap(log.hosts.first)
        host.setNavigation(back: true, forward: false)
        XCTAssertFalse(model.canSwipeBackToHome)
        model.goBack()
        XCTAssertEqual(host.backCalls, 1)
        XCTAssertEqual(model.selectedTab?.showsHome, false)
        // Back at WebKit's first item: now the start page is next.
        host.setNavigation(back: false, forward: true)
        XCTAssertTrue(model.canGoBack)
        XCTAssertTrue(model.canGoForward)
        model.goBack()
        XCTAssertEqual(host.backCalls, 1)
        XCTAssertEqual(model.selectedTab?.showsHome, true)
        // Forward from the start page shows the page; the engine's forward list stays for later.
        model.goForward()
        XCTAssertEqual(host.forwardCalls, 0)
        XCTAssertTrue(model.canGoForward)
        model.goForward()
        XCTAssertEqual(host.forwardCalls, 1)
    }

    func testTabsMadeForAnAddressHaveNoStartPageBehindThem() throws {
        let model = makeModel()
        model.newTab(url: address("https://a.example/"))
        XCTAssertEqual(model.selectedTab?.startsAtHome, false)
        XCTAssertFalse(model.canGoBack)
        model.goBack()
        XCTAssertEqual(model.selectedTab?.showsHome, false)
        // Navigating on in a tab that was not opened from the start page changes nothing.
        model.open(address("https://b.example/"))
        XCTAssertEqual(model.selectedTab?.startsAtHome, false)
    }

    func testOpeningASiteFromTheStartPageAgainStartsANewHistory() throws {
        let model = makeModel()
        model.open(address("https://a.example/"))
        model.goBack()
        XCTAssertEqual(model.selectedTab?.showsHome, true)
        // A tile or the address field on the start page: the old page and its forward list go.
        model.open(address("https://b.example/"))
        XCTAssertEqual(model.selectedTab?.showsHome, false)
        XCTAssertEqual(model.selectedTab?.startsAtHome, true)
        XCTAssertEqual(model.selectedTab?.page.url, address("https://b.example/"))
        XCTAssertEqual(log.hosts.count, 2)
        XCTAssertFalse(model.canGoForward)
        XCTAssertTrue(model.canGoBack)
        model.goBack()
        XCTAssertEqual(model.selectedTab?.showsHome, true)
        model.goForward()
        XCTAssertEqual(model.selectedTab?.page.url, address("https://b.example/"))
    }

    func testTheStartPageStateBelongsToItsTab() throws {
        let model = makeModel()
        model.open(address("https://a.example/"))
        let first = try XCTUnwrap(model.selectedTabID)
        model.goBack()
        model.newTab()
        XCTAssertFalse(model.canGoBack)
        XCTAssertFalse(model.canGoForward)
        model.select(first)
        XCTAssertEqual(model.selectedTab?.showsHome, true)
        XCTAssertTrue(model.canGoForward)
        // Back does nothing on the start page itself.
        model.goBack()
        XCTAssertEqual(model.selectedTab?.showsHome, true)
        // "Start Page" in the menu replaces the tab with a fresh one.
        model.showStartPage()
        XCTAssertEqual(model.selectedTab?.startsAtHome, false)
        XCTAssertEqual(model.selectedTab?.showsHome, false)
        XCTAssertNil(model.selectedTab?.page.url)
        XCTAssertFalse(model.canGoForward)
    }

    func testAnimationRequestsFollowTheNavigationAndClearOnTabSwitch() throws {
        let model = makeModel()
        model.open(address("https://a.example/"))
        let first = try XCTUnwrap(model.selectedTabID)
        model.goBack()
        XCTAssertTrue(model.homeSwitchAnimated)
        model.newTab()
        XCTAssertFalse(model.homeSwitchAnimated)
        model.select(first)
        model.homeSwipeOffset = 80
        model.leaveHome(animated: false)
        XCTAssertFalse(model.homeSwitchAnimated)
        model.goHome()
        XCTAssertFalse(model.homeSwitchAnimated)
    }

    func testHomeMarksListTheTabsThatBeganOnTheStartPage() throws {
        let model = makeModel()
        model.open(address("https://a.example/"))
        let first = try XCTUnwrap(model.selectedTabID)
        model.newTab(url: address("https://b.example/"))
        model.goBack()
        XCTAssertEqual(model.homeMarks(), [first: HomeMark(startsAtHome: true, showsHome: false)])
        model.select(first)
        model.goBack()
        XCTAssertEqual(model.homeMarks(), [first: HomeMark(startsAtHome: true, showsHome: true)])
    }

    func testTheEdgeSwipeCommitsByDistanceOrSpeed() {
        XCTAssertTrue(HomeSwipe.commits(translation: 140, velocityX: 0, width: 390))
        XCTAssertFalse(HomeSwipe.commits(translation: 60, velocityX: 100, width: 390))
        XCTAssertTrue(HomeSwipe.commits(translation: 60, velocityX: 900, width: 390))
        // A flick that barely moved, or one to the left, does not count.
        XCTAssertFalse(HomeSwipe.commits(translation: 5, velocityX: 900, width: 390))
        XCTAssertFalse(HomeSwipe.commits(translation: -200, velocityX: -900, width: 390))
    }
}

/// The Mac's tab overview: opening, choosing a card, New Tab, and the segment titles.
@MainActor
final class MacTabOverviewTests: XCTestCase {
    private func makeOverviewModel() -> BrowserModel {
        BrowserModel(profile: nil, makeHost: { FakePageHost() })
    }

    func testTheOverviewOpensOnceAndTurnsThumbnailsOn() {
        let model = makeOverviewModel()
        XCTAssertFalse(model.showsTabOverview)
        XCTAssertFalse(model.capturesThumbnails)
        model.toggleTabOverview()
        XCTAssertTrue(model.showsTabOverview)
        XCTAssertTrue(model.capturesThumbnails)
        model.openTabOverview()
        XCTAssertTrue(model.showsTabOverview)
        model.toggleTabOverview()
        XCTAssertFalse(model.showsTabOverview)
    }

    func testChoosingACardShowsItsTabAndLeavesTheOverview() {
        let model = makeOverviewModel()
        model.newTab(url: URL(string: "https://a.example/"))
        model.newTab(url: URL(string: "https://b.example/"))
        let first = model.visibleTabs[0].id
        model.openTabOverview()
        model.chooseFromOverview(first)
        XCTAssertEqual(model.selectedTabID, first)
        XCTAssertFalse(model.showsTabOverview)
    }

    func testNewTabFromTheOverviewAddsATabAndLeaves() {
        let model = makeOverviewModel()
        let before = model.visibleTabs.count
        model.openTabOverview()
        model.newTabFromOverview()
        XCTAssertEqual(model.visibleTabs.count, before + 1)
        XCTAssertFalse(model.showsTabOverview)
    }

    func testLeavingKeepsShowingTheFrozenGridUntilItSettles() {
        let model = makeOverviewModel()
        model.newTab(url: URL(string: "https://a.example/"))
        model.newTab(url: URL(string: "https://b.example/"))
        let first = model.visibleTabs[0].id
        let before = model.visibleTabs.map(\.id)
        model.openTabOverview()
        XCTAssertTrue(model.overviewPhase.isOpen)
        model.chooseFromOverview(first)
        XCTAssertTrue(model.overviewPhase.isLeaving)
        XCTAssertEqual(model.overviewDisplayed.cards, before)
        XCTAssertEqual(model.overviewDisplayed.focus, first)
        model.overviewSettled()
        XCTAssertFalse(model.overviewPhase.isShown)
    }

    func testNewTabFromTheOverviewGrowsOutOfThePlusButton() {
        let model = makeOverviewModel()
        let before = model.visibleTabs.map(\.id)
        model.openTabOverview()
        model.newTabFromOverview()
        // The frozen grid does not gain the new tab's card; the page grows out of "+".
        XCTAssertEqual(model.overviewDisplayed.cards, before)
        XCTAssertTrue(model.overviewDisplayed.fromPlus)
        XCTAssertEqual(model.overviewDisplayed.focus, model.selectedTabID)
    }

    func testTheSearchTextResetsWhenTheOverviewOpens() {
        let model = makeOverviewModel()
        model.openTabOverview()
        model.overviewQuery = "swift"
        model.closeTabOverview()
        model.overviewSettled()
        model.openTabOverview()
        XCTAssertEqual(model.overviewQuery, "")
    }

    func testSegmentTitles() {
        let group = TabGroup(name: "Work", color: .blue)
        let unnamed = TabGroup(name: "", color: .red)
        let identity: (String) -> String = { $0 }
        XCTAssertEqual(OverviewTitles.title(of: .normal, normalCount: 1, groups: [], t: identity), "1 Tab")
        XCTAssertEqual(OverviewTitles.title(of: .normal, normalCount: 4, groups: [], t: identity), "4 Tabs")
        XCTAssertEqual(OverviewTitles.title(of: .privateTabs, normalCount: 4, groups: [], t: identity), "Private")
        XCTAssertEqual(OverviewTitles.title(of: .group(group.id), normalCount: 0, groups: [group], t: identity), "Work")
        XCTAssertEqual(
            OverviewTitles.title(of: .group(unnamed.id), normalCount: 0, groups: [unnamed], t: identity),
            "Untitled Group")
    }
}
