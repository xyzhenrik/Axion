import AxionKit
import AxionUI
import Foundation
import XCTest

// The address field's online suggestions (the search engine's suggest endpoint), the Top Hit and
// the "Switch to Tab" rows: endpoint choice, parsing of each engine's answer, what may be sent,
// debounce and cancel with a fake fetcher, the order and caps of the list, the private-tab rule.

private func hit(_ kind: HitKind, _ url: String) -> SearchResult {
    SearchResult(kind: kind, title: url, url: url, detail: "", score: 1)
}

private func openTab(_ n: Int) -> SuggestionPlan.OpenTab {
    SuggestionPlan.OpenTab(id: UUID(), title: "Tab \(n)", url: "https://tab\(n).example/")
}

final class SearchSuggestionParserTests: XCTestCase {
    private func parse(_ json: String) -> [String] {
        SearchSuggestionParser.parse(Data(json.utf8))
    }

    func testGoogleFirefoxClientAnswer() {
        let json = #"["rust",["rustdesk","rust game"],[],{"google:suggestsubtypes":[[512],[433]]}]"#
        XCTAssertEqual(parse(json), ["rustdesk", "rust game"])
    }

    func testDuckDuckGoListAnswer() {
        XCTAssertEqual(parse(#"["rust",["rustdesk","rust","rustyloot"]]"#), ["rustdesk", "rust", "rustyloot"])
    }

    func testDuckDuckGoDefaultAnswerWithPhrases() {
        XCTAssertEqual(parse(#"[{"phrase":"rust"},{"phrase":"rust lang"}]"#), ["rust", "rust lang"])
    }

    func testBraveStartpageAndEcosiaAnswersAreTheSameShape() {
        XCTAssertEqual(parse(#"["rust",["rust","rustdesk","rust book"]]"#), ["rust", "rustdesk", "rust book"])
        XCTAssertEqual(parse(#"["rust",["rust","rusty schwimmer"]]"#), ["rust", "rusty schwimmer"])
        XCTAssertEqual(parse(#"["rust",["rustdesk","rust grate"]]"#), ["rustdesk", "rust grate"])
    }

    func testBlanksAndRepeatsAreDroppedAndNonJSONGivesNothing() {
        XCTAssertEqual(parse(#"["a",[" ","Rust","rust","  go  "]]"#), ["Rust", "go"])
        XCTAssertEqual(parse("<html>no</html>"), [])
        XCTAssertEqual(parse("{}"), [])
        XCTAssertEqual(parse(#"["only the query"]"#), [])
        XCTAssertEqual(parse(#"["q",[1,2,null]]"#), [])
        XCTAssertEqual(parse(""), [])
    }
}

final class SearchSuggestEndpointTests: XCTestCase {
    private func endpoint(_ template: String) -> String? {
        SearchSuggestEndpoint.url(searchTemplate: template, query: "rust & go")?.absoluteString
    }

    func testTheEndpointFollowsTheCurrentEngine() {
        let google = "https://www.google.com/complete/search?client=firefox&q=rust%20%26%20go"
        XCTAssertEqual(endpoint("https://www.google.com/search?q={}"), google)
        XCTAssertEqual(endpoint("https://www.google.de/search?q={}"), google)
        XCTAssertEqual(
            endpoint("https://duckduckgo.com/?q={}"), "https://duckduckgo.com/ac/?type=list&q=rust%20%26%20go")
        XCTAssertEqual(
            endpoint("https://search.brave.com/search?q={}"),
            "https://search.brave.com/api/suggest?q=rust%20%26%20go")
        XCTAssertEqual(
            endpoint("https://www.startpage.com/sp/search?query={}"),
            "https://www.startpage.com/osuggestions?q=rust%20%26%20go")
        XCTAssertEqual(
            endpoint("https://www.ecosia.org/search?q={}"),
            "https://ac.ecosia.org/autocomplete?type=list&q=rust%20%26%20go")
    }

    func testACustomEngineHasNoEndpoint() {
        XCTAssertNil(endpoint("https://example.org/?q={}"))
        XCTAssertNil(endpoint(""))
        // A look-alike host is not the engine.
        XCTAssertNil(endpoint("https://notduckduckgo.com/?q={}"))
    }
}

final class SearchSuggestionPolicyTests: XCTestCase {
    func testPlainSearchTextIsSent() {
        XCTAssertEqual(SearchSuggestionPolicy.query(from: "  rust lang "), "rust lang")
        XCTAssertEqual(SearchSuggestionPolicy.query(from: "wetter krefeld"), "wetter krefeld")
    }

    func testAddressesAndCredentialsStayOnTheDevice() {
        let texts = [
            "", "   ", "example.org", "https://example.org/a?b=c", "localhost:8080", "192.168.0.1",
            "https://user:pass@example.org", "user:pass@example.org", "me@example.org", "@wiki rust",
            "about:blank", "file:///tmp/a.html", "a\nb",
        ]
        for text in texts {
            XCTAssertNil(SearchSuggestionPolicy.query(from: text), "\(text) is not sent")
        }
        XCTAssertNil(SearchSuggestionPolicy.query(from: String(repeating: "a b ", count: 40)), "too long")
    }

    func testPrivateTabsAndTheSwitchNeverAsk() {
        XCTAssertTrue(SearchSuggestionPolicy.allowed(enabled: true, isPrivateTab: false))
        XCTAssertFalse(SearchSuggestionPolicy.allowed(enabled: true, isPrivateTab: true))
        XCTAssertFalse(SearchSuggestionPolicy.allowed(enabled: false, isPrivateTab: false))
    }
}

/// Answers from a script and records what was asked.
private final class FakeSuggestionFetcher: SearchSuggestionFetching, @unchecked Sendable {
    private let lock = NSLock()
    private var asked: [URL] = []

    var urls: [URL] {
        lock.lock()
        defer { lock.unlock() }
        return asked
    }

    func suggestions(from url: URL) async throws -> [String] {
        record(url)
        return ["one", "two"]
    }

    private func record(_ url: URL) {
        lock.lock()
        asked.append(url)
        lock.unlock()
    }
}

private struct FailingFetcher: SearchSuggestionFetching {
    func suggestions(from url: URL) async throws -> [String] { throw URLError(.notConnectedToInternet) }
}

/// Records the waits and returns at once.
private final class FakeSleep: @unchecked Sendable {
    private let lock = NSLock()
    private var waits: [UInt64] = []

    var recorded: [UInt64] {
        lock.lock()
        defer { lock.unlock() }
        return waits
    }

    var sleep: SearchSuggester.Sleep {
        { [self] nanoseconds in
            record(nanoseconds)
            await Task.yield()
        }
    }

    private func record(_ nanoseconds: UInt64) {
        lock.lock()
        waits.append(nanoseconds)
        lock.unlock()
    }
}

@MainActor
final class SearchSuggesterTests: XCTestCase {
    private var results: [String] = []
    private var answers: [[String]] = []

    private func waitUntil(_ condition: () -> Bool) async {
        for _ in 0..<200 where !condition() {
            try? await Task.sleep(nanoseconds: 2_000_000)
        }
    }

    private func ask(_ suggester: SearchSuggester, _ query: String, debounce: Int = 150) {
        let url = URL(string: "https://engine.example/s?q=\(query)")!
        suggester.request(query: query, url: url, debounceMilliseconds: debounce) { [unowned self] asked, found in
            results.append(asked)
            answers.append(found)
        }
    }

    func testARequestWaitsTheDebounceTimeThenFetches() async {
        let fetcher = FakeSuggestionFetcher()
        let sleeper = FakeSleep()
        let suggester = SearchSuggester(fetcher: fetcher, sleep: sleeper.sleep)
        ask(suggester, "rust", debounce: 150)
        await waitUntil { !results.isEmpty }
        XCTAssertEqual(sleeper.recorded, [150_000_000])
        XCTAssertEqual(fetcher.urls.map(\.absoluteString), ["https://engine.example/s?q=rust"])
        XCTAssertEqual(results, ["rust"])
        XCTAssertEqual(answers.first, ["one", "two"])
    }

    func testANewKeystrokeCancelsTheOlderRequest() async {
        let fetcher = FakeSuggestionFetcher()
        let suggester = SearchSuggester(fetcher: fetcher, sleep: FakeSleep().sleep)
        ask(suggester, "r")
        ask(suggester, "ru")
        ask(suggester, "rus")
        await waitUntil { !results.isEmpty }
        // Let any stray task finish before counting.
        try? await Task.sleep(nanoseconds: 30_000_000)
        XCTAssertEqual(fetcher.urls.map(\.absoluteString), ["https://engine.example/s?q=rus"])
        XCTAssertEqual(results, ["rus"])
    }

    func testCancelDropsTheRequest() async {
        let fetcher = FakeSuggestionFetcher()
        let suggester = SearchSuggester(fetcher: fetcher, sleep: FakeSleep().sleep)
        ask(suggester, "rust")
        suggester.cancel()
        try? await Task.sleep(nanoseconds: 30_000_000)
        XCTAssertTrue(fetcher.urls.isEmpty)
        XCTAssertTrue(results.isEmpty)
    }

    func testAFailedFetchGivesNoResult() async {
        let suggester = SearchSuggester(fetcher: FailingFetcher(), sleep: FakeSleep().sleep)
        ask(suggester, "rust")
        try? await Task.sleep(nanoseconds: 30_000_000)
        XCTAssertTrue(results.isEmpty)
    }
}

/// The list's order and caps: Top Hit, searches, the engine's suggestions, then library and tabs.
final class SuggestionOrderTests: XCTestCase {
    func testTheFullOrder() {
        let hits = [
            hit(.bookmark, "https://rust-lang.org/"), hit(.bookmark, "https://doc.rust-lang.org/"),
            hit(.history, "https://users.rust-lang.org/"),
        ]
        let plan = SuggestionPlan.make(
            query: "rust", recents: ["rust game"], hits: hits, history: [], options: AddressBarOptions(),
            engine: ["rustdesk", "rust"], tabs: [openTab(1)])
        let expected: [SuggestionPlan.Kind] = [
            .topHit, .searchFor, .recentSearches, .searchSuggestions, .mixed,
        ]
        XCTAssertEqual(plan.sections.map(\.kind), expected)
        // The text itself is "search for it", not a suggestion again.
        XCTAssertEqual(plan.sections[3].rows, [.engineSuggestion("rustdesk")])
        // One combined section: the open tab first on equal scores, then bookmark, then history.
        XCTAssertEqual(plan.sections[4].rows.count, 3)
        XCTAssertEqual(plan.sections[4].rows[1], .site(hits[1]))
        XCTAssertEqual(plan.sections[4].rows[2], .site(hits[2]))
        if case .tab? = plan.sections[4].rows.first {} else { XCTFail("the open tab leads on a tie") }
    }

    func testTheInlineCompletionsEntryIsTheTopHit() {
        let first = hit(.history, "https://rust-lang.org/")
        let completed = hit(.bookmark, "https://rustdesk.com/")
        let plan = SuggestionPlan.make(
            query: "rust", recents: [], hits: [first, completed], history: [], options: AddressBarOptions(),
            topHit: completed)
        XCTAssertEqual(plan.sections.first?.kind, .topHit)
        XCTAssertEqual(plan.sections.first?.rows, [.site(completed)])
        // The first hit is listed below instead, and the top hit not twice.
        let listed = plan.sections.flatMap(\.rows)
        XCTAssertEqual(listed.filter { $0 == .site(completed) }.count, 1)
        XCTAssertTrue(listed.contains(.site(first)))
    }

    func testTheCompletionNamesItsSource() {
        let match = InlineCompletion.match(
            typed: "mangoc", candidates: ["https://mango.example/", "https://mangoclient.com/blog"])
        XCTAssertEqual(match?.index, 1)
        XCTAssertEqual(match?.address, "mangoclient.com")
        XCTAssertNil(InlineCompletion.match(typed: "zzz", candidates: ["https://mango.example/"]))
    }

    func testCaps() {
        var options = AddressBarOptions()
        options.suggestMixedMax = 3
        options.searchSuggestionsMax = 3
        let bookmarks = (1...5).map { hit(.bookmark, "https://b\($0).example/") }
        let tabs = (1...4).map { openTab($0) }
        let plan = SuggestionPlan.make(
            query: "x y", recents: [], hits: bookmarks, history: [], options: options,
            engine: ["x y 1", "x y 2", "x y 3", "x y 4", "x y 5"], tabs: tabs)
        func rows(_ kind: SuggestionPlan.Kind) -> Int { plan.sections.first { $0.kind == kind }?.rows.count ?? 0 }
        XCTAssertEqual(rows(.searchSuggestions), 3)
        // The first bookmark is the Top Hit; the combined section (4 bookmarks, 4 tabs) is capped.
        XCTAssertEqual(rows(.mixed), 3)
    }

    func testNoEngineRowsWithoutAnswers() {
        let plan = SuggestionPlan.make(
            query: "rust", recents: [], hits: [], history: [], options: AddressBarOptions(), engine: [])
        XCTAssertFalse(plan.sections.contains { $0.kind == .searchSuggestions })
    }

    func testAnEmptyFieldListsNeitherEngineRowsNorTabs() {
        let plan = SuggestionPlan.make(
            query: "", recents: ["a"], hits: [], history: [], options: AddressBarOptions(), engine: ["x"],
            tabs: [openTab(1)])
        XCTAssertEqual(plan.sections.map(\.kind), [.recentSearches])
    }

    func testRowIdsStayUnique() {
        let plan = SuggestionPlan.make(
            query: "a", recents: ["ab"], hits: [], history: [], options: AddressBarOptions(),
            engine: ["ab", "ac"], tabs: [openTab(1), openTab(2)])
        let ids = plan.sections.flatMap(\.rows).map(\.id)
        XCTAssertEqual(Set(ids).count, ids.count)
    }
}

/// A page host without an engine.
@MainActor
private final class SuggestHost: PageHost {
    let view: PlatformView
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?

    init() { view = PlatformView() }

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
    func takeSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) { completion(nil) }
    func iconLinks(completion: @escaping @MainActor ([FaviconLink]) -> Void) { completion([]) }
}

@MainActor
final class SuggestionModelTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-suggest-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func makeModel(fetcher: FakeSuggestionFetcher) throws -> BrowserModel {
        let profile = try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
        let model = BrowserModel(profile: profile, makeHost: { SuggestHost() })
        model.suggester.fetcher = fetcher
        model.suggester.sleep = FakeSleep().sleep
        return model
    }

    private func waitUntil(_ condition: () -> Bool) async {
        for _ in 0..<200 where !condition() {
            try? await Task.sleep(nanoseconds: 2_000_000)
        }
    }

    private func type(_ text: String, into model: BrowserModel) {
        model.isEditingAddress = true
        model.addressText = text
        model.addressEdited()
    }

    func testTypingListsTheEnginesSuggestions() async throws {
        let fetcher = FakeSuggestionFetcher()
        let model = try makeModel(fetcher: fetcher)
        type("rust", into: model)
        await waitUntil { !model.engineSuggestions.isEmpty }
        XCTAssertEqual(model.engineSuggestions, ["one", "two"])
        XCTAssertEqual(
            fetcher.urls.first?.absoluteString, "https://www.google.com/complete/search?client=firefox&q=rust")
        XCTAssertTrue(model.suggestionPlan.sections.contains { $0.kind == .searchSuggestions })
    }

    func testAPrivateTabNeverAsksAndListsNothing() async throws {
        let fetcher = FakeSuggestionFetcher()
        let model = try makeModel(fetcher: fetcher)
        model.newPrivateTab()
        type("rust", into: model)
        try? await Task.sleep(nanoseconds: 30_000_000)
        XCTAssertTrue(fetcher.urls.isEmpty)
        XCTAssertTrue(model.engineSuggestions.isEmpty)
        XCTAssertFalse(model.suggestionPlan.sections.contains { $0.kind == .searchSuggestions })
    }

    func testAddressesAreNeverSentAndOldSuggestionsGo() async throws {
        let fetcher = FakeSuggestionFetcher()
        let model = try makeModel(fetcher: fetcher)
        type("rust", into: model)
        await waitUntil { !model.engineSuggestions.isEmpty }
        type("example.org", into: model)
        XCTAssertTrue(model.engineSuggestions.isEmpty)
        try? await Task.sleep(nanoseconds: 30_000_000)
        XCTAssertEqual(fetcher.urls.count, 1, "only the search text was asked")
    }

    func testTheSwitchTurnsItOffAndACustomEngineHasNone() async throws {
        let fetcher = FakeSuggestionFetcher()
        let model = try makeModel(fetcher: fetcher)
        model.addressBar.searchSuggestions = false
        type("rust", into: model)
        model.addressBar.searchSuggestions = true
        model.searchTemplate = "https://example.org/?q={}"
        type("rust lang", into: model)
        try? await Task.sleep(nanoseconds: 30_000_000)
        XCTAssertTrue(fetcher.urls.isEmpty)
    }

    func testEndingTheEditingDropsTheSuggestions() async throws {
        let fetcher = FakeSuggestionFetcher()
        let model = try makeModel(fetcher: fetcher)
        type("rust", into: model)
        model.endEditing()
        try? await Task.sleep(nanoseconds: 30_000_000)
        XCTAssertTrue(model.engineSuggestions.isEmpty)
    }

    func testOpenTabsMatchAndSwitchToTabSelectsIt() throws {
        let model = try makeModel(fetcher: FakeSuggestionFetcher())
        model.newTab(url: URL(string: "https://docs.rs/serde")!)
        let docs = try XCTUnwrap(model.selectedTabID)
        model.newTab(url: URL(string: "https://example.org/")!)
        model.newTab()
        type("serde", into: model)
        let mixed = model.suggestionPlan.sections.first { $0.kind == .mixed }
        let tabRows = (mixed?.rows ?? []).filter { if case .tab = $0 { return true } else { return false } }
        XCTAssertEqual(tabRows.count, 1)
        if case .tab(let tab)? = tabRows.first {
            XCTAssertEqual(tab.id, docs)
            model.switchToTab(tab.id)
        } else {
            XCTFail("a matching open tab is a Switch to Tab row")
        }
        XCTAssertEqual(model.selectedTabID, docs)
        XCTAssertFalse(model.isEditingAddress)
    }

    func testPrivateAndNormalTabsAreNeverListedForEachOther() throws {
        let model = try makeModel(fetcher: FakeSuggestionFetcher())
        model.newTab(url: URL(string: "https://secret.example/page")!)
        model.newPrivateTab(url: URL(string: "https://private.example/page")!)
        model.newPrivateTab()
        // A private tab is shown: only the other private tab is offered.
        XCTAssertEqual(model.openTabMatches(for: "example").map(\.url), ["https://private.example/page"])
    }

    func testTypingThroughTheInlineCompletionKeepsItAndBackspaceDropsIt() throws {
        let model = try makeModel(fetcher: FakeSuggestionFetcher())
        try XCTUnwrap(model.profile).recordVisit(url: "https://aniworld.to/", title: "AniWorld")
        model.reloadLibrary()
        model.isEditingAddress = true
        model.addressText = "ani"
        model.addressEdited(allowCompletion: true)
        XCTAssertEqual(model.inlineCompletion, "aniworld.to")
        model.completionApplied(typed: "ani")
        // The next letter of the completion: it stays, in the typed spelling.
        model.addressText = "aniW"
        model.addressEdited(allowCompletion: true)
        XCTAssertEqual(model.inlineCompletion, "aniWorld.to")
        XCTAssertEqual(model.lastTypedText, "aniW")
        // Backspace on the completion: it goes, the typed text stays.
        model.completionRemoved()
        XCTAssertNil(model.inlineCompletion)
        XCTAssertNil(model.completedFrom)
        // Another letter: nothing completes it, nothing of the old completion is left.
        model.addressText = "aniWo"
        model.addressEdited(allowCompletion: true)
        XCTAssertEqual(model.inlineCompletion, "aniWorld.to")
        model.addressText = "aniWox"
        model.addressEdited(allowCompletion: true)
        XCTAssertNil(model.inlineCompletion)
        XCTAssertEqual(model.addressText, "aniWox")
    }

    func testTheTabsSwitchHidesTheSection() throws {
        let model = try makeModel(fetcher: FakeSuggestionFetcher())
        model.newTab(url: URL(string: "https://docs.rs/serde")!)
        model.newTab()
        model.addressBar.suggestTabs = false
        XCTAssertTrue(model.openTabMatches(for: "serde").isEmpty)
    }
}
