import AxionKit
import AxionUI
import Foundation
import XCTest

/// A page host without an engine that also has the page UI (dialogs, close, new tabs).
@MainActor
private final class UIFakeHost: PageUIHost {
    let view = PlatformView()
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?
    let dialogs = PageDialogCenter()
    var onCloseRequest: (() -> Void)?
    var onOpenInNewTab: ((URL, _ background: Bool) -> Void)?
    let isPrivate: Bool
    private(set) var tornDown = false
    private(set) var loaded: [URL] = []

    init(isPrivate: Bool) {
        self.isPrivate = isPrivate
    }

    func load(_ url: URL) {
        loaded.append(url)
        state.url = url
    }
    func goBack() {}
    func goForward() {}
    func reload() {}
    func stopLoading() {}
    func setMuted(_ muted: Bool) {}
    func scrollDown() {}
    var pageBackgroundColor: PlatformColor? { nil }
    func takeSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) { completion(nil) }
    func iconLinks(completion: @escaping @MainActor ([FaviconLink]) -> Void) { completion([]) }
    func tearDown() {
        tornDown = true
        dialogs.cancelAll()
    }
}

private final class UIHostLog {
    var normal: [UIFakeHost] = []
    var privateHosts: [UIFakeHost] = []
}

@MainActor
final class PrivateHostTests: XCTestCase {
    private func makeModel(_ log: UIHostLog) -> BrowserModel {
        BrowserModel(
            profile: nil,
            makeHost: {
                let host = UIFakeHost(isPrivate: false)
                log.normal.append(host)
                return host
            },
            makePrivateHost: {
                let host = UIFakeHost(isPrivate: true)
                log.privateHosts.append(host)
                return host
            })
    }

    private let page = URL(string: "https://example.com/")!

    func testPrivateTabsGetTheirOwnHostsAndNormalTabsTheirs() {
        let log = UIHostLog()
        let model = makeModel(log)
        model.open(page)
        model.newPrivateTab()
        model.open(page)
        XCTAssertEqual(log.normal.count, 1)
        XCTAssertEqual(log.privateHosts.count, 1)
    }

    func testClosingATabAnswersItsOpenDialogs() {
        let log = UIHostLog()
        let model = makeModel(log)
        model.open(page)
        let host = log.normal[0]
        var answer: PageDialogAnswer?
        host.dialogs.present(kind: .confirm, message: "sure?", host: "example.com") { answer = $0 }
        model.closeSelectedTab()
        XCTAssertTrue(host.tornDown)
        XCTAssertEqual(answer, .cancel)
    }

    func testThePageClosingItselfClosesItsTab() {
        let log = UIHostLog()
        let model = makeModel(log)
        model.open(page)
        model.newTab(url: URL(string: "https://example.org/")!)
        XCTAssertEqual(model.tabs.count, 2)
        // The second tab's page calls window.close().
        log.normal[1].onCloseRequest?()
        XCTAssertEqual(model.tabs.count, 1)
    }

    func testLinksOpenInNewTabsShownOrInTheBackground() {
        let log = UIHostLog()
        let model = makeModel(log)
        model.open(page)
        let first = model.selectedTabID
        let link = URL(string: "https://example.org/a")!
        log.normal[0].onOpenInNewTab?(link, true)
        XCTAssertEqual(model.tabs.count, 2)
        XCTAssertEqual(model.selectedTabID, first)
        XCTAssertEqual(log.normal.count, 2)
        XCTAssertEqual(log.normal[1].loaded, [link])
        log.normal[0].onOpenInNewTab?(link, false)
        XCTAssertEqual(model.tabs.count, 3)
        XCTAssertNotEqual(model.selectedTabID, first)
    }

    func testTheLastPrivateTabEndsThePrivateSession() {
        let log = UIHostLog()
        let model = makeModel(log)
        let session = model.websiteData.privateSessionStore
        model.newPrivateTab()
        model.open(page)
        model.newPrivateTab()
        model.closeSelectedTab()
        // One private tab is left: the session goes on.
        XCTAssertTrue(model.websiteData.privateSessionStore === session)
        model.closeSelectedTab()
        XCTAssertFalse(model.websiteData.privateSessionStore === session)
    }
}
