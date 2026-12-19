import AxionKit
import AxionUI
import Foundation
import XCTest

// The address field's logic: the suggestion list (recent searches, visited sites, hits), the
// settings it reads, the remembered searches in the profile, and voice search with a fake
// recogniser.

private func site(_ kind: HitKind, _ title: String, _ url: String) -> SearchResult {
    SearchResult(kind: kind, title: title, url: url, detail: "", score: 1)
}

private func visit(_ title: String, _ url: String) -> HistoryItem {
    HistoryItem(url: url, title: title, visitCount: 1, lastVisit: Date())
}

final class SuggestionPlanTests: XCTestCase {
    private let options = AddressBarOptions()

    func testEmptyFieldListsRecentSearchesThenRecentlyVisited() {
        let plan = SuggestionPlan.make(
            query: "  ", recents: ["rust", "swift"], hits: [],
            history: [visit("Example", "https://example.org/"), visit("Docs", "https://docs.rs/")],
            options: options)
        XCTAssertEqual(plan.sections.map(\.kind), [.recentSearches, .recentlyVisited])
        XCTAssertEqual(plan.sections[0].rows, [.recentSearch("rust"), .recentSearch("swift")])
        XCTAssertEqual(plan.sections[1].rows.count, 2)
        if case .site(let hit) = plan.sections[1].rows[0] {
            XCTAssertEqual(hit.url, "https://example.org/")
        } else {
            XCTFail("a visited site is a site row")
        }
    }

    func testRecentSearchesRespectTheSettingAndTheCap() {
        var off = options
        off.recentSearches = false
        let plan = SuggestionPlan.make(query: "", recents: ["a", "b"], hits: [], history: [], options: off)
        XCTAssertTrue(plan.isEmpty)

        var capped = options
        capped.recentSearchesMax = 1
        let one = SuggestionPlan.make(query: "", recents: ["a", "b"], hits: [], history: [], options: capped)
        XCTAssertEqual(one.sections.first?.rows, [.recentSearch("a")])
    }

    func testRecentlyVisitedIsLimitedToTheSectionSize() {
        var narrow = options
        narrow.suggestPerSection = 1
        let plan = SuggestionPlan.make(
            query: "", recents: [], hits: [],
            history: [visit("A", "https://a.example/"), visit("B", "https://b.example/")], options: narrow)
        XCTAssertEqual(plan.sections.first?.rows.count, 1)
    }

    func testTypedTextOffersSearchMatchingRecentsAndHits() {
        let hits = [
            site(.bookmark, "Rust docs", "https://doc.rust-lang.org/"),
            site(.bookmark, "Rust blog", "https://blog.rust-lang.org/"),
            site(.history, "Rust forum", "https://users.rust-lang.org/"),
        ]
        let plan = SuggestionPlan.make(
            query: "rust", recents: ["rust lang", "swift", "RUST"], hits: hits, history: [], options: options)
        XCTAssertEqual(plan.sections.map(\.kind), [.topHit, .searchFor, .recentSearches, .mixed])
        XCTAssertEqual(plan.sections[1].rows, [.search("rust")])
        // The exact repeat (any case) is not offered again; the unrelated one is dropped.
        XCTAssertEqual(plan.sections[2].rows, [.recentSearch("rust lang")])
        XCTAssertEqual(plan.sections[0].rows, [.site(hits[0])])
        // One combined section: the bookmark before the history row on equal scores.
        XCTAssertEqual(plan.sections[3].rows, [.site(hits[1]), .site(hits[2])])
    }

    func testAnAddressHasNoSearchRow() {
        let plan = SuggestionPlan.make(
            query: "example.org", recents: [], hits: [site(.history, "Example", "https://example.org/")],
            history: [], options: options)
        XCTAssertEqual(plan.sections.map(\.kind), [.topHit])
    }

    func testAnAddressNoSiteMatchesCanStillBeOpened() {
        let plan = SuggestionPlan.make(
            query: "mangoclient.com", recents: [], hits: [], history: [], options: options)
        XCTAssertEqual(plan.sections.map(\.kind), [.topHit])
        XCTAssertEqual(plan.sections[0].rows, [.open("mangoclient.com")])
        // A plain search needs no such row.
        let search = SuggestionPlan.make(query: "mango", recents: [], hits: [], history: [], options: options)
        XCTAssertEqual(search.sections.map(\.kind), [.searchFor])
    }

    func testRowIdsAreUnique() {
        let plan = SuggestionPlan.make(
            query: "a", recents: ["ab"], hits: [site(.history, "A", "https://a.example/")], history: [],
            options: options)
        let ids = plan.sections.flatMap(\.rows).map(\.id)
        XCTAssertEqual(Set(ids).count, ids.count)
    }
}

final class AddressBarOptionsTests: XCTestCase {
    func testDefaultsMatchTheSchema() {
        let options = AddressBarOptions()
        XCTAssertTrue(options.recentSearches)
        XCTAssertEqual(options.recentSearchesMax, 25)
        XCTAssertTrue(options.voiceInput)
        XCTAssertEqual(options.phoneBarStyle, .compact)
        XCTAssertTrue(options.searchSuggestions)
        XCTAssertEqual(options.searchSuggestionsMax, 5)
        XCTAssertEqual(options.searchSuggestionsDebounceMs, 150)
        XCTAssertTrue(options.suggestTabs)
        XCTAssertEqual(options.suggestMixedMax, 5)
    }

    func testReadsTheKeys() {
        let values: [String: SchemaValue] = [
            "address.recent_searches": .bool(false),
            "address.recent_searches_max": .int(5),
            "address.suggest_per_section": .int(2),
            "address.suggest_mixed_max": .int(4),
            "address.voice_input": .bool(false),
            "address.search_suggestions": .bool(false),
            "address.search_suggestions_max": .int(2),
            "address.search_suggestions_debounce_ms": .int(300),
            "address.suggest_tabs": .bool(false),
            "address.voice_silence_seconds": .float(2.5),
            "address.voice_start_timeout_seconds": .int(9),
            "layout.phone_bar_style": .string("large"),
        ]
        let options = AddressBarOptions { values[$0] }
        XCTAssertFalse(options.recentSearches)
        XCTAssertEqual(options.recentSearchesMax, 5)
        XCTAssertEqual(options.suggestPerSection, 2)
        XCTAssertEqual(options.suggestMixedMax, 4)
        XCTAssertFalse(options.voiceInput)
        XCTAssertFalse(options.searchSuggestions)
        XCTAssertEqual(options.searchSuggestionsMax, 2)
        XCTAssertEqual(options.searchSuggestionsDebounceMs, 300)
        XCTAssertFalse(options.suggestTabs)
        XCTAssertEqual(options.voiceSilence, 2.5)
        XCTAssertEqual(options.voiceStartTimeout, 9)
        XCTAssertEqual(options.phoneBarStyle, .large)
    }

    func testMissingOrUnknownValuesKeepTheDefaults() {
        let options = AddressBarOptions { $0 == "layout.phone_bar_style" ? .string("huge") : nil }
        XCTAssertEqual(options, AddressBarOptions())
        XCTAssertEqual(PhoneBarStyle(setting: nil), .compact)
        XCTAssertEqual(PhoneBarStyle(setting: "large"), .large)
    }
}

final class SpeechLocaleTests: XCTestCase {
    private let supported = ["en-US", "en-GB", "de-DE", "de-AT", "pt-BR", "pt-PT"].map(Locale.init(identifier:))

    func testAnExactTagWins() {
        XCTAssertEqual(
            SpeechLocale.best(for: "pt-BR", supported: supported, current: Locale(identifier: "de_DE")).identifier(.bcp47),
            "pt-BR")
    }

    func testALanguageTakesTheSystemRegionWhenItHasOne() {
        let current = Locale(identifier: "en_GB")
        XCTAssertEqual(SpeechLocale.best(for: "en", supported: supported, current: current).identifier(.bcp47), "en-GB")
        let austrian = Locale(identifier: "de_AT")
        XCTAssertEqual(SpeechLocale.best(for: "de", supported: supported, current: austrian).identifier(.bcp47), "de-AT")
    }

    func testALanguageWithoutTheSystemRegionTakesTheFirstOfItsLanguage() {
        let current = Locale(identifier: "fr_FR")
        XCTAssertEqual(SpeechLocale.best(for: "de", supported: supported, current: current).identifier(.bcp47), "de-DE")
    }

    func testAnUnsupportedLanguageFallsBackToTheSystem() {
        let current = Locale(identifier: "fr_FR")
        XCTAssertEqual(SpeechLocale.best(for: "ja", supported: supported, current: current), current)
    }
}

@MainActor
private final class FakeRecognizer: SpeechRecognizing {
    var permission = VoicePermission.granted
    var startError: VoiceFailure?
    private(set) var startCount = 0
    private(set) var stopCount = 0
    private(set) var locales: [Locale] = []
    private var emit: (@MainActor @Sendable (VoiceEvent) -> Void)?

    func requestPermission() async -> VoicePermission { permission }

    func start(locale: Locale, emit: @escaping @MainActor @Sendable (VoiceEvent) -> Void) throws {
        if let startError { throw startError }
        startCount += 1
        locales.append(locale)
        self.emit = emit
    }

    func stop() {
        stopCount += 1
        emit = nil
    }

    /// The recogniser reports `event` (nothing happens once it was stopped).
    func say(_ event: VoiceEvent) {
        emit?(event)
    }
}

@MainActor
final class VoiceInputControllerTests: XCTestCase {
    private var recognizer = FakeRecognizer()
    private var controller: VoiceInputController!
    private var texts: [String] = []
    private var submitted: [String] = []

    override func setUp() async throws {
        recognizer = FakeRecognizer()
        texts = []
        submitted = []
        // A long silence: the tests end sessions themselves (`silenceElapsed()`).
        controller = VoiceInputController(
            recognizer: recognizer, locale: Locale(identifier: "de"), silence: 3600, startTimeout: 3600)
        controller.onText = { [unowned self] in texts.append($0) }
        controller.onSubmit = { [unowned self] in submitted.append($0) }
    }

    override func tearDown() async throws {
        controller.cancel()
    }

    private func waitUntil(_ condition: () -> Bool) async {
        for _ in 0..<200 where !condition() {
            try? await Task.sleep(nanoseconds: 2_000_000)
        }
    }

    private func startListening() async {
        controller.toggle()
        await waitUntil { controller.state == .listening }
        XCTAssertEqual(controller.state, .listening)
    }

    func testTapStartsListeningInTheGivenLanguage() async {
        await startListening()
        XCTAssertEqual(recognizer.startCount, 1)
        XCTAssertEqual(recognizer.locales.first?.identifier, "de")
        XCTAssertNil(controller.problem)
    }

    func testPartialResultsFillTheFieldAndASecondTapSubmits() async {
        await startListening()
        recognizer.say(.partial("rust"))
        recognizer.say(.partial("rust lang"))
        XCTAssertEqual(texts, ["rust", "rust lang"])
        XCTAssertEqual(controller.transcript, "rust lang")
        XCTAssertTrue(submitted.isEmpty)

        controller.toggle()
        XCTAssertEqual(controller.state, .idle)
        XCTAssertEqual(submitted, ["rust lang"])
        XCTAssertEqual(recognizer.stopCount, 1)
    }

    func testSilenceAfterWordsSubmits() async {
        await startListening()
        recognizer.say(.partial("hello world"))
        controller.silenceElapsed()
        XCTAssertEqual(controller.state, .idle)
        XCTAssertEqual(submitted, ["hello world"])
    }

    func testSilenceBeforeAnyWordEndsWithoutASearch() async {
        await startListening()
        controller.silenceElapsed()
        XCTAssertEqual(controller.state, .idle)
        XCTAssertTrue(submitted.isEmpty)
        XCTAssertNil(controller.problem)
    }

    func testAFinalResultSubmitsAtOnce() async {
        await startListening()
        recognizer.say(.final("swift ui"))
        XCTAssertEqual(texts, ["swift ui"])
        XCTAssertEqual(submitted, ["swift ui"])
        XCTAssertEqual(controller.state, .idle)
    }

    func testAnErrorAfterWordsSubmitsThemAndBeforeWordsIsQuiet() async {
        await startListening()
        recognizer.say(.partial("some words"))
        recognizer.say(.failed(.recognition))
        XCTAssertEqual(submitted, ["some words"])

        await startListening()
        recognizer.say(.failed(.recognition))
        XCTAssertEqual(controller.state, .idle)
        XCTAssertEqual(submitted, ["some words"])
        XCTAssertNil(controller.problem)
    }

    func testEventsOfAnEndedSessionAreIgnored() async {
        await startListening()
        controller.toggle()
        recognizer.say(.partial("late"))
        XCTAssertTrue(texts.isEmpty)
        XCTAssertTrue(submitted.isEmpty)
    }

    func testDeniedPermissionsAreReported() async {
        recognizer.permission = .microphoneDenied
        controller.toggle()
        await waitUntil { controller.problem != nil }
        XCTAssertEqual(controller.problem, .microphoneDenied)
        XCTAssertEqual(controller.state, .idle)
        XCTAssertEqual(recognizer.startCount, 0)

        controller.problem = nil
        recognizer.permission = .speechDenied
        controller.toggle()
        await waitUntil { controller.problem != nil }
        XCTAssertEqual(controller.problem, .speechDenied)

        controller.problem = nil
        recognizer.permission = .restricted
        controller.toggle()
        await waitUntil { controller.problem != nil }
        XCTAssertEqual(controller.problem, .unavailable)
    }

    func testAStartThatFailsIsReported() async {
        recognizer.startError = .unavailable
        controller.toggle()
        await waitUntil { controller.problem != nil }
        XCTAssertEqual(controller.problem, .unavailable)
        XCTAssertEqual(controller.state, .idle)
    }

    func testCancelStopsWithoutASearch() async {
        await startListening()
        recognizer.say(.partial("never mind"))
        controller.cancel()
        XCTAssertEqual(controller.state, .idle)
        XCTAssertTrue(submitted.isEmpty)
    }
}

/// A page host without an engine (a search opens a page).
@MainActor
private final class QuietPageHost: PageHost {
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
final class RecentSearchModelTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-address-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func makeModel() throws -> BrowserModel {
        let profile = try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
        return BrowserModel(profile: profile, makeHost: { QuietPageHost() })
    }

    func testASubmittedSearchIsRemembered() throws {
        let model = try makeModel()
        model.addressText = "rust lang"
        model.submitAddress()
        model.addressText = "swift"
        model.submitAddress()
        XCTAssertEqual(model.recentSearches, ["swift", "rust lang"])
        // They are read from the profile again.
        model.loadRecentSearches()
        XCTAssertEqual(model.recentSearches, ["swift", "rust lang"])
    }

    func testAnAddressIsNotASearch() throws {
        let model = try makeModel()
        model.addressText = "example.org"
        model.submitAddress()
        XCTAssertEqual(model.recentSearches, [])
    }

    func testAPrivateTabRemembersNothing() throws {
        let model = try makeModel()
        model.newPrivateTab()
        model.addressText = "secret"
        model.submitAddress()
        XCTAssertEqual(model.recentSearches, [])
    }

    func testSwitchedOffRemembersNothing() throws {
        let model = try makeModel()
        model.addressBar.recentSearches = false
        model.addressText = "rust"
        model.submitAddress()
        XCTAssertEqual(model.recentSearches, [])
    }

    func testClearAllForgetsEverything() throws {
        let model = try makeModel()
        model.addressText = "rust"
        model.submitAddress()
        XCTAssertEqual(model.recentSearches, ["rust"])
        model.clearRecentSearches()
        XCTAssertEqual(model.recentSearches, [])
        model.loadRecentSearches()
        XCTAssertEqual(model.recentSearches, [])
    }

    func testTheSuggestionsSurfaceShowsWhileEditingEvenWithNothingToList() throws {
        let model = try makeModel()
        XCTAssertFalse(model.showsSuggestionsSurface)
        model.isEditingAddress = true
        // A fresh profile: no recents, no history, so the popover list has nothing to show,
        // but the iPhone's surface still covers the page.
        XCTAssertTrue(model.suggestionPlan.isEmpty)
        XCTAssertFalse(model.showsSuggestions)
        XCTAssertTrue(model.showsSuggestionsSurface)
        model.endEditing()
        XCTAssertFalse(model.showsSuggestionsSurface)
    }

    func testAStartPageKeepsItsWallpaperSeedPerTab() throws {
        let model = try makeModel()
        let first = try XCTUnwrap(model.selectedTabID)
        let seed = model.wallpaperSeed(of: first)
        for _ in 0..<20 { XCTAssertEqual(model.wallpaperSeed(of: first), seed) }
        model.newTab()
        let second = try XCTUnwrap(model.selectedTabID)
        XCTAssertNotEqual(first, second)
        // The first tab still has its own.
        XCTAssertEqual(model.wallpaperSeed(of: first), seed)
    }

    func testTheFocusedFieldListsRecentsAndTypingNarrowsThem() throws {
        let model = try makeModel()
        model.addressText = "rust lang"
        model.submitAddress()
        // The field gets focus showing the page's address: that is not a query.
        model.isEditingAddress = true
        model.syncAddress()
        XCTAssertEqual(model.suggestionPlan.sections.first?.kind, .recentSearches)
        XCTAssertTrue(model.showsSuggestions)

        model.addressText = "ru"
        model.addressEdited()
        let kinds = model.suggestionPlan.sections.map(\.kind)
        XCTAssertEqual(kinds.first, .searchFor)
        XCTAssertTrue(kinds.contains(.recentSearches))

        model.endEditing()
        XCTAssertFalse(model.showsSuggestions)
    }

    func testAPrivateTabListsNoRecentSearches() throws {
        let model = try makeModel()
        model.addressText = "rust"
        model.submitAddress()
        model.newPrivateTab()
        model.isEditingAddress = true
        XCTAssertFalse(model.suggestionPlan.sections.contains { $0.kind == .recentSearches })
    }

    func testUseInFieldPutsTheSearchIntoTheField() throws {
        let model = try makeModel()
        model.useInField("rust lang")
        XCTAssertEqual(model.addressText, "rust lang")
        XCTAssertTrue(model.isEditingAddress)
        XCTAssertTrue(model.addressTyped)
    }
}

// One row per site in the suggestion list.
final class SiteCollapseTests: XCTestCase {
    private func hit(_ url: String, _ title: String = "") -> SearchResult {
        SearchResult(kind: .history, title: title, url: url, detail: "", score: 1)
    }

    private func urls(_ section: SuggestionPlan.Section?) -> [String]? {
        section?.rows.compactMap { row -> String? in
            if case .site(let hit) = row { return hit.url }
            return nil
        }
    }

    func testPagesOfOneSiteBecomeOneRowAtTheMostRecentOnesPlace() {
        let rows = SuggestionPlan.collapsingSites([
            hit("https://other.example/a"),
            hit("https://mangoclient.com/blog/post", "Post"),
            hit("https://www.mangoclient.com/download", "Download"),
            hit("https://docs.rs/serde"),
        ])
        XCTAssertEqual(
            rows.map(\.url), ["https://other.example/a", "https://mangoclient.com/blog/post", "https://docs.rs/serde"])
    }

    func testTheFrontPageWinsWhenItWasVisited() {
        let rows = SuggestionPlan.collapsingSites([
            hit("https://mangoclient.com/whatever", "Deep"),
            hit("https://mangoclient.com/", "Home"),
            hit("https://mangoclient.com/other", "Other"),
        ])
        XCTAssertEqual(rows.count, 1)
        XCTAssertEqual(rows[0].url, "https://mangoclient.com/")
        XCTAssertEqual(rows[0].title, "Home")
    }

    func testSiteKeysAndLabels() {
        XCTAssertEqual(SiteKey.key(of: "https://www.Example.org:443/x"), "example.org")
        XCTAssertEqual(SiteKey.key(of: "http://example.org/x"), "example.org")
        XCTAssertEqual(SiteKey.key(of: "http://localhost:8080/x"), "localhost:8080")
        XCTAssertNotEqual(SiteKey.key(of: "http://localhost:8080/"), SiteKey.key(of: "http://localhost:3000/"))
        XCTAssertNil(SiteKey.key(of: "file:///tmp/a.html"))
        XCTAssertNil(SiteKey.key(of: "axion://home/"))
        XCTAssertEqual(SiteKey.label(of: "https://www.mangoclient.com/blog"), "mangoclient.com")
        XCTAssertEqual(SiteKey.label(of: "file:///tmp/a.html"), "file:///tmp/a.html")
        XCTAssertTrue(SiteKey.isFrontPage("https://a.example"))
        XCTAssertTrue(SiteKey.isFrontPage("https://a.example/"))
        XCTAssertFalse(SiteKey.isFrontPage("https://a.example/?q=1"))
        XCTAssertFalse(SiteKey.isFrontPage("https://a.example/x"))
    }

    func testAddressesWithoutAHostAreNeverMerged() {
        let rows = SuggestionPlan.collapsingSites([hit("file:///a.html"), hit("file:///b.html"), hit("file:///a.html")])
        XCTAssertEqual(rows.map(\.url), ["file:///a.html", "file:///b.html"])
    }

    func testRecentlyVisitedListsEachSiteOnceAndFillsTheSectionAfterwards() {
        var options = AddressBarOptions()
        options.suggestPerSection = 2
        let history = [
            visit("A", "https://mangoclient.com/a"),
            visit("B", "https://mangoclient.com/b"),
            visit("Docs", "https://docs.rs/"),
        ]
        let plan = SuggestionPlan.make(query: "", recents: [], hits: [], history: history, options: options)
        XCTAssertEqual(
            urls(plan.sections.first { $0.kind == .recentlyVisited }),
            ["https://mangoclient.com/a", "https://docs.rs/"])
    }

    func testTypedHistoryHitsCollapseAndSkipTheTopHitsSite() {
        let hits = [
            SearchResult(kind: .history, title: "Mango", url: "https://mangoclient.com/", detail: "", score: 9),
            hit("https://mangoclient.com/blog"),
            hit("https://mangoclient.com/download"),
            hit("https://mango.example/x"),
            hit("https://mango.example/y"),
        ]
        let plan = SuggestionPlan.make(
            query: "mango", recents: [], hits: hits, history: [], options: AddressBarOptions())
        XCTAssertEqual(plan.sections.map(\.kind), [.topHit, .searchFor, .mixed])
        XCTAssertEqual(urls(plan.sections.last), ["https://mango.example/x"])
    }

    func testRecentSearchesAreNotCollapsed() {
        let plan = SuggestionPlan.make(
            query: "", recents: ["mangoclient.com", "mangoclient.com blog"], hits: [], history: [],
            options: AddressBarOptions())
        XCTAssertEqual(plan.sections.first?.rows.count, 2)
    }
}

// When the iPhone's bottom bar shrinks and expands.
final class BarScrollTests: XCTestCase {
    private let options = BarScrollOptions()

    private func feed(_ tracker: inout BarScrollTracker, _ offsets: [CGFloat]) {
        for offset in offsets { tracker.update(offset: offset, options: options) }
    }

    func testScrollingDownFarEnoughMinimizes() {
        var tracker = BarScrollTracker()
        feed(&tracker, [40, 44, 60])
        XCTAssertFalse(tracker.isMinimized, "less than the distance below the top zone's end")
        feed(&tracker, [70])
        XCTAssertTrue(tracker.isMinimized)
    }

    func testSmallJitterDoesNotFlicker() {
        var tracker = BarScrollTracker()
        feed(&tracker, [50, 120])
        XCTAssertTrue(tracker.isMinimized)
        feed(&tracker, [112, 118, 110, 125, 114])
        XCTAssertTrue(tracker.isMinimized, "less than the restore distance back up")
    }

    func testScrollingUpExpandsAndTheTopAlwaysDoes() {
        var tracker = BarScrollTracker()
        feed(&tracker, [50, 300])
        XCTAssertTrue(tracker.isMinimized)
        XCTAssertTrue(tracker.update(offset: 280, options: options))
        XCTAssertFalse(tracker.isMinimized)

        feed(&tracker, [300, 600])
        XCTAssertTrue(tracker.isMinimized)
        tracker.update(offset: 20, options: options)
        XCTAssertFalse(tracker.isMinimized, "the top zone")
    }

    func testRubberBandingAboveTheTopIsTheTop() {
        var tracker = BarScrollTracker()
        feed(&tracker, [50, 300])
        tracker.update(offset: -40, options: options)
        XCTAssertFalse(tracker.isMinimized)
    }

    func testExpandingFromOutsideRestartsTheCountFromHere() {
        var tracker = BarScrollTracker()
        feed(&tracker, [50, 300])
        XCTAssertTrue(tracker.isMinimized)
        tracker.expand()
        XCTAssertFalse(tracker.isMinimized)
        // Down a little: not yet. Down far enough: minimizes again (it must not stay stuck).
        feed(&tracker, [310])
        XCTAssertFalse(tracker.isMinimized)
        feed(&tracker, [340])
        XCTAssertTrue(tracker.isMinimized)
    }

    func testResetStartsOver() {
        var tracker = BarScrollTracker()
        feed(&tracker, [50, 300])
        tracker.reset()
        XCTAssertFalse(tracker.isMinimized)
        feed(&tracker, [30, 44, 60])
        XCTAssertFalse(tracker.isMinimized)
    }

    func testTheKeysAreRead() {
        let values: [String: SchemaValue] = [
            "layout.phone_bar_minimize_distance": .float(40),
            "layout.phone_bar_restore_distance": .int(8),
            "layout.phone_bar_top_zone": .float(10),
        ]
        let read = BarScrollOptions { values[$0] }
        XCTAssertEqual(read.minimizeDistance, 40)
        XCTAssertEqual(read.restoreDistance, 8)
        XCTAssertEqual(read.topZone, 10)
        XCTAssertEqual(BarScrollOptions { _ in nil }, BarScrollOptions())
        XCTAssertEqual(AddressBarOptions { values[$0] }.barScroll, read)
    }
}

// The bar's scroll state on the model: a tap and a new tab bring the bar back.
@MainActor
final class BarsMinimizedModelTests: XCTestCase {
    func testScrollingMinimizesAndANewTabExpands() {
        let model = BrowserModel(profile: nil, makeHost: { QuietPageHost() })
        model.newTab()
        model.pageScrolled(to: 50)
        model.pageScrolled(to: 300)
        XCTAssertTrue(model.barsMinimized)
        model.newTab()
        XCTAssertFalse(model.barsMinimized)
    }

    func testATapExpandsAndTheNextScrollMinimizesAgain() {
        let model = BrowserModel(profile: nil, makeHost: { QuietPageHost() })
        model.newTab()
        model.pageScrolled(to: 50)
        model.pageScrolled(to: 300)
        model.expandBars()
        XCTAssertFalse(model.barsMinimized)
        model.pageScrolled(to: 360)
        XCTAssertTrue(model.barsMinimized)
    }
}

final class WallpaperSeedsTests: XCTestCase {
    func testASeedIsMadeOnceAndKept() {
        var seeds = WallpaperSeeds()
        let tab = UUID()
        var made = 0
        let first = seeds.seed(for: tab) {
            made += 1
            return 42
        }
        let again = seeds.seed(for: tab) {
            made += 1
            return 7
        }
        XCTAssertEqual(first, 42)
        XCTAssertEqual(again, 42)
        XCTAssertEqual(made, 1)
    }

    func testEachTabAndAForgottenTabGetTheirOwn() {
        var seeds = WallpaperSeeds()
        let a = UUID()
        let b = UUID()
        XCTAssertEqual(seeds.seed(for: a) { 1 }, 1)
        XCTAssertEqual(seeds.seed(for: b) { 2 }, 2)
        seeds.forget(a)
        XCTAssertEqual(seeds.seed(for: a) { 3 }, 3)
        XCTAssertEqual(seeds.seed(for: b) { 9 }, 2)
    }
}

final class AccentChoiceTests: XCTestCase {
    func testReadsHexColours() throws {
        let orange = try XCTUnwrap(AccentChoice.components(hex: "#FF8D28"))
        XCTAssertEqual(orange.red, 1, accuracy: 0.001)
        XCTAssertEqual(orange.green, Double(0x8D) / 255, accuracy: 0.001)
        XCTAssertEqual(orange.blue, Double(0x28) / 255, accuracy: 0.001)
        // The alpha part of #RRGGBBAA is not part of the tint.
        XCTAssertEqual(try XCTUnwrap(AccentChoice.components(hex: "#0088FF80")).blue, 1, accuracy: 0.001)
    }

    func testAnythingElseKeepsTheSystemTint() {
        XCTAssertNil(AccentChoice.components(hex: nil))
        XCTAssertNil(AccentChoice.components(hex: "blue"))
        XCTAssertNil(AccentChoice.components(hex: "#12345"))
        XCTAssertNil(AccentChoice.color(hex: "#GGGGGG"))
    }
}

final class AddressLabelPlacementTests: XCTestCase {
    func testALabelWithRoomStaysCentred() {
        let place = AddressLabelPlacement.make(fieldWidth: 300, labelWidth: 100, leading: 40, trailing: 70)
        XCTAssertEqual(place.x, 100)
        XCTAssertEqual(place.width, 100)
    }

    func testALabelThatWouldTouchTheRightButtonsMovesLeftByTheOverlapOnly() {
        // Centred it would span 60...240, the buttons start at 230: 10 points aside.
        let place = AddressLabelPlacement.make(fieldWidth: 300, labelWidth: 180, leading: 40, trailing: 70)
        XCTAssertEqual(place.x, 50)
        XCTAssertEqual(place.width, 180)
        XCTAssertEqual(place.x + place.width, 230)
    }

    func testALabelThatWouldTouchTheLockMovesRight() {
        let place = AddressLabelPlacement.make(fieldWidth: 300, labelWidth: 230, leading: 70, trailing: 20)
        XCTAssertEqual(place.x, 70)
        XCTAssertEqual(place.width, 210)
    }

    func testALabelWiderThanTheRoomIsNarrowed() {
        let place = AddressLabelPlacement.make(fieldWidth: 200, labelWidth: 500, leading: 40, trailing: 70)
        XCTAssertEqual(place.x, 40)
        XCTAssertEqual(place.width, 90)
    }

    func testNoRoomAtAllGivesAnEmptyLabel() {
        let place = AddressLabelPlacement.make(fieldWidth: 50, labelWidth: 100, leading: 40, trailing: 70)
        XCTAssertEqual(place.width, 0)
    }
}
