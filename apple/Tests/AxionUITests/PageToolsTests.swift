import AxionKit
import AxionUI
import Foundation
import XCTest

/// A page host with page tools and no engine: it records what the tools asked of it.
@MainActor
private final class ToolsHost: PageToolsHost {
    let view: PlatformView
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?
    var onReaderMessage: ((ReaderMessage) -> Void)?
    /// `(text, backwards, caseSensitive)` of every find.
    private(set) var finds: [(String, Bool, Bool)] = []
    private(set) var clearedFinds = 0
    private(set) var printed = 0
    private(set) var readerScripts: [String] = []
    var matches = true
    var matchCount = 5
    var zoom = 100.0
    private(set) var zoomOverrides: [Double?] = []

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
    func setMuted(_ muted: Bool) {}
    var pageBackgroundColor: PlatformColor? { nil }

    func takeSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) {
        completion(nil)
    }

    func iconLinks(completion: @escaping @MainActor ([FaviconLink]) -> Void) {
        completion([])
    }

    func find(_ text: String, backwards: Bool, caseSensitive: Bool, completion: @escaping @MainActor (Bool) -> Void) {
        finds.append((text, backwards, caseSensitive))
        completion(matches)
    }

    func countMatches(of text: String, caseSensitive: Bool, completion: @escaping @MainActor (Int) -> Void) {
        completion(matchCount)
    }

    func clearFind() { clearedFinds += 1 }
    func printPage() { printed += 1 }

    func capturePage(fullPage: Bool, completion: @escaping @MainActor (PageCapture?) -> Void) {
        completion(nil)
    }

    var zoomPercent: Double { zoom }

    func setZoomPercent(_ percent: Double?) {
        zoomOverrides.append(percent)
        if let percent { zoom = percent }
    }

    func runReaderScript(_ script: String) { readerScripts.append(script) }
}

private final class ToolsHostLog {
    var hosts: [ToolsHost] = []
}

final class ZoomStepsTests: XCTestCase {
    func testZoomInAndOutStepThroughThePresets() {
        XCTAssertEqual(ZoomSteps.zoomedIn(from: 100), 110)
        XCTAssertEqual(ZoomSteps.zoomedIn(from: 110), 125)
        XCTAssertEqual(ZoomSteps.zoomedOut(from: 100), 90)
        XCTAssertEqual(ZoomSteps.zoomedOut(from: 25.4), 25)
    }

    func testAnOddZoomSnapsToTheNextPreset() {
        // A site stored as 120 % (a level of the desktop's 1.2 steps) is between two presets.
        XCTAssertEqual(ZoomSteps.zoomedIn(from: 120), 125)
        XCTAssertEqual(ZoomSteps.zoomedOut(from: 120), 110)
    }

    func testTheEndsStop() {
        XCTAssertEqual(ZoomSteps.zoomedIn(from: 500), 500)
        XCTAssertEqual(ZoomSteps.zoomedOut(from: 25), 25)
        XCTAssertFalse(ZoomSteps.canZoomIn(from: 500))
        XCTAssertFalse(ZoomSteps.canZoomOut(from: 25))
        XCTAssertTrue(ZoomSteps.canZoomIn(from: 400) && ZoomSteps.canZoomOut(from: 26))
    }

    func testTheLabelRoundsToWholePercent() {
        XCTAssertEqual(ZoomSteps.label(100), "100%")
        XCTAssertEqual(ZoomSteps.label(119.7), "120%")
    }
}

final class FindProgressTests: XCTestCase {
    func testTheFirstAnswerShowsTheFirstMatch() {
        var progress = FindProgress()
        progress.begin("cat")
        XCTAssertNil(progress.label(joiner: "of"))
        progress.answered(found: true, total: 4)
        XCTAssertEqual(progress.label(joiner: "of"), "1 of 4")
    }

    func testNextAndPreviousWrapAround() {
        var progress = FindProgress()
        progress.begin("cat")
        progress.answered(found: true, total: 3)
        progress.step(backwards: false, found: true)
        progress.step(backwards: false, found: true)
        XCTAssertEqual(progress.current, 3)
        progress.step(backwards: false, found: true)
        XCTAssertEqual(progress.current, 1)
        progress.step(backwards: true, found: true)
        XCTAssertEqual(progress.current, 3)
    }

    func testNotFoundHasNoCount() {
        var progress = FindProgress()
        progress.begin("zzz")
        progress.answered(found: false, total: 0)
        XCTAssertFalse(progress.found)
        XCTAssertNil(progress.label(joiner: "of"))
        progress.step(backwards: false, found: false)
        XCTAssertEqual(progress.current, 0)
    }

    func testAMatchTheScriptDidNotCountStillShowsOne() {
        var progress = FindProgress()
        progress.begin("x")
        progress.answered(found: true, total: 0)
        XCTAssertEqual(progress.total, 1)
    }
}

final class ScreenshotNamingTests: XCTestCase {
    private let utc = TimeZone(identifier: "UTC") ?? .current

    func testThePictureIsAPNGNamedAfterTheSiteAndTheTime() {
        let date = Date(timeIntervalSince1970: 1_797_599_002)
        let name = ScreenshotNaming.fileName(host: "example.com", date: date, fullPage: false, timeZone: utc)
        XCTAssertEqual(name, "Axion Screenshot example.com 2026-12-18 at 13.03.22.png")
    }

    func testTheWholePageIsAPDFAndASlashIsDropped() {
        let date = Date(timeIntervalSince1970: 0)
        let name = ScreenshotNaming.fileName(host: "a/b:c.org", date: date, fullPage: true, timeZone: utc)
        XCTAssertEqual(name, "Axion Screenshot abc.org 1970-01-01 at 00.00.00.pdf")
    }

    func testWithoutASiteTheNameHasNoGap() {
        let date = Date(timeIntervalSince1970: 0)
        XCTAssertEqual(
            ScreenshotNaming.fileName(host: nil, date: date, fullPage: false, timeZone: utc),
            "Axion Screenshot 1970-01-01 at 00.00.00.png")
    }
}

final class ReaderPageStateTests: XCTestCase {
    func testACheckSetsBothFlags() {
        let state = ReaderPageState().applying(ReaderMessage(isProbe: true, readable: true, active: false))
        XCTAssertEqual(state, ReaderPageState(readable: true, active: false))
        XCTAssertTrue(state.isEnabled)
        XCTAssertFalse(ReaderPageState().isEnabled)
    }

    func testOpeningAndClosingKeepsThePageReadable() {
        let readable = ReaderPageState(readable: true, active: false)
        let open = readable.applying(ReaderMessage(isProbe: false, readable: false, active: true))
        XCTAssertEqual(open, ReaderPageState(readable: true, active: true))
        let closed = open.applying(ReaderMessage(isProbe: false, readable: false, active: false))
        XCTAssertEqual(closed, ReaderPageState(readable: true, active: false))
    }

    func testAnOpenArticleIsReadableEvenIfTheCheckSaidNo() {
        let state = ReaderPageState().applying(ReaderMessage(isProbe: true, readable: false, active: true))
        XCTAssertTrue(state.readable && state.active)
    }
}

final class TabGroupsCapsuleTests: XCTestCase {
    func testTheShownGroupGivesItsNameAndColour() {
        let group = TabGroup(name: "Work", color: .green)
        let capsule = TabGroupsCapsule.make(shownSet: .group(group.id), groups: [group], untitled: "Untitled")
        XCTAssertEqual(capsule.title, "Work")
        XCTAssertEqual(capsule.color, .green)
        XCTAssertEqual(capsule.groupID, group.id)
    }

    func testAnUntitledGroupUsesTheFallbackName() {
        let group = TabGroup(name: "", color: .blue)
        let capsule = TabGroupsCapsule.make(shownSet: .group(group.id), groups: [group], untitled: "Untitled Group")
        XCTAssertEqual(capsule.title, "Untitled Group")
    }

    func testNoGroupShownMeansPlainButton() {
        let group = TabGroup(name: "Work", color: .green)
        XCTAssertNil(TabGroupsCapsule.make(shownSet: .normal, groups: [group], untitled: "x").title)
        XCTAssertNil(TabGroupsCapsule.make(shownSet: .privateTabs, groups: [group], untitled: "x").groupID)
        // A group that is gone (stale set): none.
        XCTAssertNil(TabGroupsCapsule.make(shownSet: .group(UUID()), groups: [group], untitled: "x").title)
    }
}

@MainActor
final class PageToolsModelTests: XCTestCase {
    private var log = ToolsHostLog()

    private func makeModel() -> BrowserModel {
        let log = ToolsHostLog()
        self.log = log
        return BrowserModel(
            profile: nil,
            makeHost: {
                let host = ToolsHost()
                log.hosts.append(host)
                return host
            })
    }

    private func modelOnAPage() throws -> (BrowserModel, ToolsHost) {
        let model = makeModel()
        model.open(try XCTUnwrap(URL(string: "https://example.com/a")))
        let host = try XCTUnwrap(log.hosts.last)
        return (model, host)
    }

    func testTheStartPageHasNoTools() {
        let model = makeModel()
        XCTAssertFalse(model.tools.hasPage)
        model.tools.beginFind()
        XCTAssertFalse(model.tools.showsFindBar)
        XCTAssertFalse(model.tools.canZoomIn)
        XCTAssertFalse(model.tools.canToggleReader)
    }

    func testFindNextStepsAndCountsAround() throws {
        let (model, host) = try modelOnAPage()
        model.tools.beginFind()
        XCTAssertTrue(model.tools.showsFindBar)
        model.tools.findText = "cat"
        model.tools.findNext()
        XCTAssertEqual(host.finds.last?.0, "cat")
        XCTAssertEqual(host.finds.last?.1, false)
        model.tools.findNext(backwards: true)
        XCTAssertEqual(host.finds.last?.1, true)
        XCTAssertTrue(model.tools.find.found)
    }

    func testANextWithoutTextDoesNotSearch() throws {
        let (model, host) = try modelOnAPage()
        model.tools.findNext()
        XCTAssertTrue(host.finds.isEmpty)
    }

    func testClosingTheFindBarClearsTheSelection() throws {
        let (model, host) = try modelOnAPage()
        model.tools.beginFind()
        model.tools.closeFind()
        XCTAssertFalse(model.tools.showsFindBar)
        XCTAssertEqual(host.clearedFinds, 1)
    }

    func testPrintGoesToThePage() throws {
        let (model, host) = try modelOnAPage()
        model.tools.printPage()
        XCTAssertEqual(host.printed, 1)
    }

    func testZoomWithoutAProfileStaysWithTheTab() throws {
        let (model, host) = try modelOnAPage()
        XCTAssertTrue(model.tools.canZoomIn && model.tools.canZoomOut)
        model.tools.zoomIn()
        // The site remembers the zoom (the default setting), so the tab's own zoom is cleared.
        XCTAssertEqual(model.tools.notice, "110%")
        XCTAssertEqual(host.zoomOverrides.count, 1)
    }

    func testReaderStateFollowsThePagesMessages() throws {
        let (model, host) = try modelOnAPage()
        XCTAssertFalse(model.tools.canToggleReader)
        host.onReaderMessage?(ReaderMessage(isProbe: true, readable: true, active: false))
        XCTAssertTrue(model.tools.canToggleReader)
        host.onReaderMessage?(ReaderMessage(isProbe: false, readable: false, active: true))
        XCTAssertTrue(model.tools.readerState.active)
        model.tools.toggleReader()
        XCTAssertEqual(host.readerScripts, [ReaderScripts.exit])
    }

    func testAClosedTabForgetsItsReaderState() throws {
        let (model, host) = try modelOnAPage()
        host.onReaderMessage?(ReaderMessage(isProbe: true, readable: true, active: false))
        let id = try XCTUnwrap(model.selectedTabID)
        model.close(id)
        XCTAssertNil(model.tools.readerStates[id])
    }
}
