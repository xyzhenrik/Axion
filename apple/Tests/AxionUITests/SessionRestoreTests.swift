import AxionKit
import AxionUI
import Foundation
import XCTest

/// A page host without an engine for the session tests: it keeps a back/forward list of the
/// addresses it loaded and an "archive" that names its page, so restoring from WebKit's state
/// can be told apart from loading the address.
@MainActor
private final class SessionFakeHost: PageHost {
    let view: PlatformView
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?
    private(set) var loaded: [URL] = []
    private(set) var restoredArchives: [Data] = []

    init() {
        view = PlatformView()
    }

    func load(_ url: URL) {
        loaded.append(url)
        state.url = url
        state.title = "Title of " + (url.host ?? "")
        // Not `finished`: a finished load would fetch the site's icon over the network.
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

    func navigationHistory() -> PageHistory? {
        guard !loaded.isEmpty else { return nil }
        return PageHistory(
            entries: loaded.map { SessionHistoryEntry(url: $0.absoluteString, title: "Title of " + ($0.host ?? "")) },
            index: loaded.count - 1)
    }

    func archivedState() -> Data? {
        state.url.map { Data(("archive:" + $0.absoluteString).utf8) }
    }

    func restoreArchivedState(_ data: Data) -> Bool {
        guard let text = String(data: data, encoding: .utf8), text.hasPrefix("archive:"),
            let url = URL(string: String(text.dropFirst("archive:".count)))
        else { return false }
        restoredArchives.append(data)
        state.url = url
        onChange?(state, false)
        return true
    }
}

@MainActor
final class SessionRestoreTests: XCTestCase {
    private var directory: URL!
    private var hosts: [SessionFakeHost] = []

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-session-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func openProfile() throws -> AxionProfile {
        try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
    }

    /// A launch: the profile, the keeper (session read, restored when `restore`) and the window.
    private func launch(restore: Bool = true) throws -> (BrowserModel, SessionKeeper) {
        let profile = try openProfile()
        let archive = TabStateArchive(directory: directory.appendingPathComponent("tab-state"))
        let keeper = SessionKeeper(profile: profile, archive: archive)
        keeper.load(restore: restore)
        let model = BrowserModel(profile: profile, makeHost: { [unowned self] in
            let host = SessionFakeHost()
            self.hosts.append(host)
            return host
        })
        keeper.restore(into: model, mergingRest: true)
        keeper.register(model)
        return (model, keeper)
    }

    private func url(_ text: String) -> URL {
        URL(string: text)!
    }

    /// Tabs outside every group (one pinned), a group with two tabs, a private tab.
    private func fillFirstLaunch(_ model: BrowserModel) throws -> (pinned: UUID, groupID: UUID) {
        model.open(url("https://a.example/"))
        model.newTab(url: url("https://b.example/"))
        let pinned = try XCTUnwrap(model.selectedTabID)
        model.setPinned(pinned, true)
        model.newGroup(name: "Work")
        model.open(url("https://w1.example/"))
        model.newTab(url: url("https://w2.example/"))
        let groupID = try XCTUnwrap(model.groups.first?.id)
        model.newPrivateTab()
        model.open(url("https://secret.example/"))
        // The normal set's a.example is shown when the window closes.
        let a = try XCTUnwrap(model.members(of: .normal).first { $0.page.url == url("https://a.example/") })
        model.select(a.id)
        return (pinned, groupID)
    }

    func testTabsGroupsPinsAndSelectionComeBack() throws {
        do {
            let (model, keeper) = try launch()
            _ = try fillFirstLaunch(model)
            keeper.saveNow()
        }
        hosts = []
        let (model, _) = try launch()
        XCTAssertTrue(model.restoredSession)
        XCTAssertEqual(
            model.members(of: .normal).map(\.page.url), [url("https://b.example/"), url("https://a.example/")])
        XCTAssertEqual(model.members(of: .normal).map(\.isPinned), [true, false])
        let group = try XCTUnwrap(model.groups.first)
        XCTAssertEqual(model.groups.count, 1)
        XCTAssertEqual(group.name, "Work")
        XCTAssertEqual(
            model.members(of: .group(group.id)).map(\.page.url),
            [url("https://w1.example/"), url("https://w2.example/")])
        // Private tabs are never saved.
        XCTAssertTrue(model.members(of: .privateTabs).isEmpty)
        XCTAssertFalse(model.tabs.contains { $0.page.url == url("https://secret.example/") })
        // The selection is back and only the shown tab has loaded.
        XCTAssertEqual(model.selectedTab?.page.url, url("https://a.example/"))
        XCTAssertEqual(model.shownSet, .normal)
        XCTAssertEqual(hosts.count, 1)
        let unloaded = model.tabs.filter { model.isUnloaded($0.id) }.map(\.page.url)
        XCTAssertEqual(unloaded.count, 3)
        // Showing the group selects its tab selected last (w2) and loads it then.
        model.show(.group(group.id))
        XCTAssertEqual(model.selectedTab?.page.url, url("https://w2.example/"))
        XCTAssertEqual(hosts.count, 2)
    }

    func testWebKitStateRestoresTheShownTabAndIdsSurvive() throws {
        var firstIDs: [UUID] = []
        do {
            let (model, keeper) = try launch()
            model.open(url("https://a.example/"))
            model.newTab(url: url("https://b.example/"))
            firstIDs = model.tabs.map(\.id)
            keeper.saveNow()
        }
        hosts = []
        let (model, _) = try launch()
        // The tabs kept their ids (the archive is keyed by them) ...
        XCTAssertEqual(model.tabs.map(\.id), firstIDs)
        // ... and the shown one came back from its archived state, not by loading its address.
        let host = try XCTUnwrap(hosts.first)
        XCTAssertEqual(host.restoredArchives.count, 1)
        XCTAssertTrue(host.loaded.isEmpty)
        XCTAssertEqual(model.selectedTab?.page.url, url("https://b.example/"))
    }

    func testTheStartPageBehindATabComesBack() throws {
        var firstIDs: [UUID] = []
        do {
            let (model, keeper) = try launch()
            // Opened from the start page: Back would return there.
            model.open(url("https://a.example/"))
            model.newTab(url: url("https://b.example/"))
            model.select(model.tabs[0].id)
            firstIDs = model.tabs.map(\.id)
            keeper.saveNow()
            // Only the start page state changes: the marks are saved on their own.
            model.goBack()
            keeper.saveNow()
        }
        hosts = []
        let (model, _) = try launch()
        XCTAssertEqual(model.tabs.map(\.id), firstIDs)
        let a = try XCTUnwrap(model.tabs.first)
        XCTAssertTrue(a.startsAtHome)
        XCTAssertTrue(a.showsHome)
        XCTAssertTrue(a.isStartPage)
        XCTAssertEqual(a.page.url, url("https://a.example/"))
        XCTAssertEqual(model.addressText, "")
        XCTAssertFalse(model.canGoBack)
        XCTAssertTrue(model.canGoForward)
        // A tab made for an address has no start page behind it.
        let b = try XCTUnwrap(model.tabs.last)
        XCTAssertFalse(b.startsAtHome)
        // Forward shows the page that restored behind the start page.
        model.goForward()
        XCTAssertEqual(model.selectedTab?.isStartPage, false)
        XCTAssertEqual(model.selectedTab?.page.url, url("https://a.example/"))
        XCTAssertTrue(model.canGoBack)
    }

    func testTheStoredHistoryIsKeptForTabsThatHaveNotLoaded() throws {
        do {
            let (model, keeper) = try launch()
            model.open(url("https://one.example/"))
            model.open(url("https://two.example/"))
            model.newTab(url: url("https://other.example/"))
            keeper.saveNow()
        }
        do {
            // The second launch never shows the first tab, then saves again.
            hosts = []
            let (_, keeper) = try launch()
            keeper.saveNow()
        }
        let saved = try XCTUnwrap(try openProfile().loadSession().first)
        let first = try XCTUnwrap(saved.tabs.first)
        XCTAssertEqual(first.url, "https://two.example/")
        XCTAssertEqual(first.history.map(\.url), ["https://one.example/", "https://two.example/"])
        XCTAssertEqual(first.historyIndex, 1)
    }

    func testWithoutRestoreTheFirstSaveReplacesTheSession() throws {
        do {
            let (model, keeper) = try launch()
            model.open(url("https://old.example/"))
            keeper.saveNow()
        }
        hosts = []
        let (model, keeper) = try launch(restore: false)
        XCTAssertFalse(model.restoredSession)
        XCTAssertEqual(model.tabs.count, 1)
        XCTAssertTrue(model.selectedTab?.isStartPage == true)
        model.open(url("https://new.example/"))
        keeper.saveNow()
        let saved = try openProfile().loadSession()
        XCTAssertEqual(saved.flatMap(\.tabs).map(\.url), ["https://new.example/"])
    }

    func testOtherWindowsAreMergedIntoOneWindow() throws {
        let profile = try openProfile()
        XCTAssertEqual(try profile.loadSession(), [])
        let first = SessionWindowState(
            tabs: [SessionTabState(url: "https://first.example/", title: "First", isSelectedInSet: true)],
            activeIndex: 0)
        let second = SessionWindowState(
            tabs: [
                SessionTabState(url: "https://second.example/", title: "Second", isSelectedInSet: true),
                SessionTabState(url: "https://g.example/", title: "G", groupID: 1, isSelectedInSet: true),
            ],
            activeIndex: 0, groups: [SessionGroupState(id: 1, name: "Reading", color: "purple", position: 0)])
        XCTAssertTrue(try profile.saveSession([first, second]))
        let (model, _) = try launch()
        XCTAssertEqual(
            model.members(of: .normal).map(\.page.url), [url("https://first.example/"), url("https://second.example/")])
        XCTAssertEqual(model.groups.map(\.name), ["Reading"])
        XCTAssertEqual(model.groups.first?.color, .purple)
        XCTAssertEqual(model.selectedTab?.page.url, url("https://first.example/"))
    }
}
