import AxionKit
import AxionUI
import Foundation
import XCTest

/// A page host that can open windows, without an engine.
@MainActor
private final class OpeningHost: WindowOpeningHost {
    let view = PlatformView()
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?
    var onOpenWindow: ((URL, URL?) -> Void)?
    var onBlockedPopup: ((URL, URL?) -> Void)?
    private(set) var loaded: [URL] = []
    private(set) var reloads = 0

    func load(_ url: URL) {
        loaded.append(url)
        state.url = url
        onChange?(state, false)
    }

    func goBack() {}
    func goForward() {}
    func reload() { reloads += 1 }
    func stopLoading() {}
    func setMuted(_ muted: Bool) {}
    func scrollDown() {}
    var pageBackgroundColor: PlatformColor? { nil }
    func takeSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) { completion(nil) }
    func iconLinks(completion: @escaping @MainActor ([FaviconLink]) -> Void) { completion([]) }
}

@MainActor
final class WebsitePolicyTests: XCTestCase {
    private var directory: URL!
    private var hosts: [OpeningHost] = []

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-policy-tests-\(UUID().uuidString)", isDirectory: true)
        hosts = []
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private var configDirectory: URL { directory.appendingPathComponent("config") }

    private func makeModel(settings: [String: SchemaValue] = [:]) throws -> BrowserModel {
        let profile = try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"), configDirectory: configDirectory)
        if !settings.isEmpty {
            let store = try AxionSettings(configDirectory: configDirectory)
            for (key, value) in settings { try store.set(key, value) }
            try store.save()
        }
        let model = BrowserModel(profile: profile, makeHost: { [unowned self] in
            let host = OpeningHost()
            self.hosts.append(host)
            return host
        })
        model.appleSettingsChanged()
        return model
    }

    private let page = URL(string: "https://example.com/")!
    private let popup = URL(string: "https://example.com/popup")!

    func testALinkOpensInABackgroundTabByDefault() throws {
        let model = try makeModel()
        model.open(page)
        let first = try XCTUnwrap(model.selectedTabID)
        let opener = try XCTUnwrap(hosts.first)
        opener.onOpenWindow?(popup, page)
        XCTAssertEqual(model.tabs.count, 2)
        XCTAssertEqual(model.selectedTabID, first, "tabs.open_links_in_background keeps the page shown")
        XCTAssertEqual(model.tabs.last?.page.url, popup)
        XCTAssertEqual(hosts.count, 2)
        XCTAssertEqual(hosts.last?.loaded, [popup])
    }

    func testALinkOpensInTheForegroundWhenTheSettingIsOff() throws {
        let model = try makeModel(settings: ["tabs.open_links_in_background": .bool(false)])
        model.open(page)
        let first = try XCTUnwrap(model.selectedTabID)
        hosts.first?.onOpenWindow?(popup, page)
        XCTAssertEqual(model.tabs.count, 2)
        XCTAssertNotEqual(model.selectedTabID, first)
        XCTAssertEqual(model.selectedTab?.page.url, popup)
    }

    func testTheNewTabStaysInThePagesSet() throws {
        let model = try makeModel()
        model.show(.privateTabs)
        model.open(page)
        hosts.last?.onOpenWindow?(popup, page)
        XCTAssertEqual(model.members(of: .privateTabs).count, 2)
    }

    func testABlockedPopupIsOfferedAndOpenedOnRequest() throws {
        let model = try makeModel()
        model.open(page)
        hosts.first?.onBlockedPopup?(popup, page)
        XCTAssertEqual(model.blockedPopup?.site, "example.com")
        XCTAssertEqual(model.blockedPopup?.url, popup)
        model.openBlockedPopup()
        XCTAssertNil(model.blockedPopup)
        XCTAssertEqual(model.selectedTab?.page.url, popup)
        XCTAssertEqual(model.appleSettings.sites.overrides(for: "example.com")?.popups, nil)
    }

    func testAlwaysAllowRemembersTheSite() throws {
        let model = try makeModel()
        model.open(page)
        hosts.first?.onBlockedPopup?(popup, page)
        model.allowBlockedPopupsForSite()
        XCTAssertEqual(model.appleSettings.sites.overrides(for: "example.com")?.popups, .allow)
        XCTAssertEqual(model.appleSettings.policy(for: page).popups, .allow)
        XCTAssertNil(model.blockedPopup)
        XCTAssertEqual(model.selectedTab?.page.url, popup)
    }

    func testDismissingTheNoticeKeepsEverythingElse() throws {
        let model = try makeModel()
        model.open(page)
        hosts.first?.onBlockedPopup?(popup, page)
        model.dismissBlockedPopup()
        XCTAssertNil(model.blockedPopup)
        XCTAssertEqual(model.tabs.count, 1)
    }

    func testWebsiteSettingsFollowThePage() throws {
        let model = try makeModel()
        XCTAssertNil(model.websiteSettingsSite, "the start page has no site")
        model.open(URL(string: "https://www.Example.com:8443/a")!)
        XCTAssertEqual(model.websiteSettingsSite, "example.com:8443")
        XCTAssertEqual(model.websiteSettingsOrigin, "https://www.example.com:8443", "the origin keeps the host as typed (lowercased); only the site key drops www")
    }

    func testChangingASitesChoiceIsStoredAndAppliedToItsPolicy() throws {
        let model = try makeModel()
        let controller = model.appleSettings
        XCTAssertTrue(controller.setChoice(SiteSettingKey.javascript, .block, site: "example.com"))
        XCTAssertFalse(controller.policy(for: page).javaScriptEnabled)
        XCTAssertTrue(controller.policy(for: URL(string: "https://other.org/")!).javaScriptEnabled)
        XCTAssertFalse(
            controller.setChoice(SiteSettingKey.popups, .allow, site: "example.com"),
            "a pop-up choice needs no reload of the page")
        controller.setZoom(percent: 150, site: "example.com")
        XCTAssertEqual(controller.policy(for: page).pageZoom, 1.5, accuracy: 0.001)
        controller.setContentMode(.desktop, site: "example.com")
        XCTAssertEqual(controller.policy(for: page).contentMode, .desktop)
        controller.setPermission(.camera, allowed: false, origin: "https://example.com")
        XCTAssertEqual(controller.policy(for: page).camera, .deny)
        controller.setChoice(SiteSettingKey.javascript, nil, site: "example.com")
        XCTAssertTrue(controller.policy(for: page).javaScriptEnabled)
        controller.reset(site: "example.com", origins: ["https://example.com"])
        XCTAssertNil(controller.overrides(for: page))
        XCTAssertEqual(controller.policy(for: page).camera, .ask)
    }

    func testTheSettingsReachThePolicyAfterAReload() throws {
        let model = try makeModel()
        XCTAssertTrue(model.appleSettings.settings.sendsGPC)
        let store = try AxionSettings(configDirectory: configDirectory)
        try store.set("security.send_gpc", .bool(false))
        try store.set("preferences.fonts.size", .int(32))
        try store.save()
        model.appleSettingsChanged()
        XCTAssertFalse(model.appleSettings.settings.sendsGPC)
        XCTAssertEqual(model.appleSettings.policy(for: nil).pageZoom, 2, accuracy: 1e-9)
    }

    func testTheKeywordOfAnEngineSearchesIt() throws {
        let model = try makeModel()
        let wiki = try XCTUnwrap(model.appleSettings.searchEngines.first { !$0.keyword.isEmpty && $0.url.hasSuffix("{}") })
        model.addressText = wiki.keyword + " rust"
        model.submitAddress()
        let opened = try XCTUnwrap(model.selectedTab?.page.url)
        XCTAssertTrue(opened.absoluteString.hasSuffix("rust"), opened.absoluteString)
        XCTAssertFalse(opened.absoluteString.contains(" "))
    }
}

final class SuggestionSourcesTests: XCTestCase {
    private let hits = [
        SearchResult(kind: .bookmark, title: "Marked", url: "https://marked.example/", detail: "", score: 9),
        SearchResult(kind: .history, title: "Visited", url: "https://visited.example/", detail: "", score: 5),
    ]
    private let history = [HistoryItem(url: "https://visited.example/", title: "Visited", visitCount: 2, lastVisit: Date())]

    private func kinds(_ options: AddressBarOptions, query: String) -> [SuggestionPlan.Kind] {
        SuggestionPlan.make(query: query, recents: [], hits: hits, history: history, options: options).sections.map(\.kind)
    }

    func testHistoryCanBeLeftOut() {
        var options = AddressBarOptions()
        options.suggestHistory = false
        XCTAssertEqual(kinds(options, query: "mar"), [.topHit, .searchFor])
        XCTAssertEqual(kinds(options, query: ""), [], "no recently visited sites either")
    }

    func testBookmarksCanBeLeftOut() {
        var options = AddressBarOptions()
        options.suggestBookmarks = false
        // The history hit becomes the first one.
        XCTAssertEqual(kinds(options, query: "vis"), [.topHit, .searchFor])
        XCTAssertEqual(kinds(options, query: ""), [.recentlyVisited])
    }

    func testBothOnKeepsEverything() {
        let options = AddressBarOptions()
        XCTAssertEqual(kinds(options, query: "x"), [.topHit, .searchFor, .history], "Safari order: the top hit first")
        XCTAssertEqual(kinds(options, query: ""), [.recentlyVisited])
    }

    func testTheOptionsAreReadFromTheSettings() {
        let options = AddressBarOptions(value: {
            ["address.suggest_history": .bool(false), "address.suggest_bookmarks": .bool(false)][$0]
        })
        XCTAssertFalse(options.suggestHistory)
        XCTAssertFalse(options.suggestBookmarks)
    }
}
