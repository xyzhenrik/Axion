import AxionKit
import AxionUI
import Foundation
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

    func goBack() {}
    func goForward() {}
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
        return BrowserModel(profile: nil) {
            let host = FakePageHost()
            log.hosts.append(host)
            return host
        }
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
        let model = BrowserModel(profile: profile) { FakePageHost() }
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
        let model = BrowserModel(profile: nil) { FakePageHost() }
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
}
