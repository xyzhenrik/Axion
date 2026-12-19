import AxionKit
import AxionUI
import Foundation
import XCTest

/// A page host with a translation script and no engine: it records the scripts it was asked to
/// run, and tests send the page script's messages through `onTranslateMessage`.
@MainActor
private final class TranslationFakeHost: PageTranslationHost {
    let view: PlatformView
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?
    var translatePageScript: String?
    var onTranslateMessage: ((TranslateMessage) -> Void)?
    private(set) var scripts: [String] = []

    init() {
        view = PlatformView()
    }

    func show(_ address: String) {
        state.url = URL(string: address)
    }

    func send(_ message: TranslateMessage) {
        onTranslateMessage?(message)
    }

    func runTranslateScript(_ script: String) { scripts.append(script) }

    func load(_ url: URL) {}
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
}

private struct FakeChecker: TranslationLanguageChecking {
    var answer: TranslationAvailability

    func status(from source: String?, to target: String) async -> TranslationAvailability { answer }
}

private final class FakeSiteStore: TranslationSiteStore {
    var pairs: [String: (from: String, to: String)] = [:]

    func autoPair(host: String) -> (from: String, to: String)? { pairs[host] }

    func setAutoPair(host: String, from: String?, to: String?) {
        if let from, let to {
            pairs[host] = (from: from, to: to)
        } else {
            pairs[host] = nil
        }
    }
}

@MainActor
final class PageTranslationControllerTests: XCTestCase {
    private var directory: URL!
    private var selection = TranslationSelection()
    private let tab = UUID()

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-translation-ui-\(UUID().uuidString)", isDirectory: true)
        selection = TranslationSelection(tab: tab, site: "example.com")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func makeController(
        answer: TranslationAvailability = .downloadable, sites: FakeSiteStore = FakeSiteStore(),
        sleep: @escaping @Sendable (TimeInterval) async -> Void = { _ in }
    ) throws -> (PageTranslationController, TranslationFakeHost, AxionSettings) {
        let settings = try AxionSettings(configDirectory: directory.appendingPathComponent("config"))
        let controller = PageTranslationController(
            settings: settings, sites: sites, checker: FakeChecker(answer: answer),
            sleep: sleep, selection: { [unowned self] in self.selection }, interfaceLanguage: { "en" })
        let host = TranslationFakeHost()
        host.show("https://www.example.com/page")
        controller.attach(host, tab: tab)
        return (controller, host, settings)
    }

    /// The offer is made after the checker answered: lets the controller's tasks run.
    private func settle() async {
        for _ in 0..<30 { await Task.yield() }
    }

    private func language(_ tag: String) -> TranslateMessage {
        TranslateMessage(kind: .lang, language: tag, declared: true)
    }

    // MARK: Offer

    func testAttachingGivesTheHostTheDesktopsScript() throws {
        let (_, host, _) = try makeController()
        XCTAssertEqual(host.translatePageScript?.contains("__axionTr"), true)
    }

    func testAPageInAnotherLanguageIsOffered() async throws {
        let (controller, host, _) = try makeController()
        host.send(language("fr"))
        await settle()
        XCTAssertEqual(controller.selectedState.offeredSource, "fr")
        XCTAssertTrue(controller.selectedState.showsBar)
        XCTAssertTrue(controller.canToggle)
    }

    func testAPageInTheTargetLanguageGetsNoOfferAndCannotBeTranslated() async throws {
        let (controller, host, _) = try makeController()
        host.send(language("en-GB"))
        await settle()
        XCTAssertNil(controller.selectedState.offeredSource)
        XCTAssertFalse(controller.canToggle)
    }

    func testNoOfferWhenTheSystemCannotTranslateTheLanguage() async throws {
        let (controller, host, _) = try makeController(answer: .unsupported)
        host.send(language("fr"))
        await settle()
        XCTAssertNil(controller.selectedState.offeredSource)
    }

    func testNoOfferWhenOffersAreOff() async throws {
        let (controller, host, settings) = try makeController()
        try settings.set("translation.offer", .bool(false))
        try settings.save()
        host.send(language("fr"))
        await settle()
        XCTAssertNil(controller.selectedState.offeredSource)
    }

    func testNeverForThisSiteIsRememberedInTheSettingsFile() async throws {
        let (controller, host, settings) = try makeController()
        host.send(language("fr"))
        await settle()
        controller.neverForSite()
        XCTAssertNil(controller.selectedState.offeredSource)
        XCTAssertFalse(controller.selectedState.showsBar)
        _ = try settings.reload()
        XCTAssertEqual(TranslationSettings(values: settings.values()).neverSites, ["example.com"])
        // A new page of the site is not offered again.
        host.send(TranslateMessage(kind: .navigated))
        host.send(language("de"))
        await settle()
        XCTAssertNil(controller.selectedState.offeredSource)
    }

    func testNotNowKeepsTheOfferAwayForThePageButNotForTheNextOne() async throws {
        let (controller, host, _) = try makeController()
        host.send(language("fr"))
        await settle()
        controller.closeBar()
        host.send(language("fr"))
        await settle()
        XCTAssertNil(controller.selectedState.offeredSource)
        host.send(TranslateMessage(kind: .navigated))
        host.send(language("fr"))
        await settle()
        XCTAssertEqual(controller.selectedState.offeredSource, "fr")
    }

    // MARK: Translating

    func testTranslateStartsThePageScriptWithTheTargetLanguage() async throws {
        let (controller, host, _) = try makeController()
        host.send(language("fr"))
        await settle()
        controller.translate()
        await settle()
        XCTAssertEqual(controller.selectedState.phase, .working)
        XCTAssertEqual(controller.selectedState.pair, TranslationPair(source: "fr", target: "en"))
        XCTAssertTrue(host.scripts.contains { $0.contains("\"target\":\"en\"") && $0.contains("start") })
    }

    func testABatchOpensTheSessionAndShowOriginalClosesIt() async throws {
        let (controller, host, _) = try makeController()
        host.send(language("fr"))
        await settle()
        controller.translate()
        await settle()
        XCTAssertNil(controller.configuration)
        host.send(TranslateMessage(kind: .batch, id: 1, texts: ["Bonjour"]))
        XCTAssertNotNil(controller.configuration)
        controller.showOriginal()
        XCTAssertNil(controller.configuration)
        XCTAssertEqual(controller.selectedState.phase, .idle)
        XCTAssertTrue(host.scripts.contains { $0.contains("stop()") })
    }

    func testABatchOfAPageThatIsNotTranslatingIsIgnored() throws {
        let (controller, host, _) = try makeController()
        host.send(TranslateMessage(kind: .batch, id: 1, texts: ["Bonjour"]))
        XCTAssertNil(controller.configuration)
    }

    func testTheToggleTranslatesThenRestores() async throws {
        let (controller, host, _) = try makeController()
        host.send(language("de"))
        await settle()
        controller.toggle()
        await settle()
        XCTAssertTrue(controller.isTranslated)
        controller.toggle()
        XCTAssertFalse(controller.isTranslated)
    }

    func testAnUnsupportedPairShowsAFailureAndNothingStarts() async throws {
        let (controller, host, _) = try makeController(answer: .unsupported)
        host.send(language("fr"))
        await settle()
        controller.translate()
        await settle()
        XCTAssertEqual(controller.selectedState.phase, .failed(.unsupported))
        XCTAssertFalse(host.scripts.contains { $0.contains("start") })
    }

    func testANewDocumentEndsTheTranslation() async throws {
        let (controller, host, _) = try makeController()
        host.send(language("fr"))
        await settle()
        controller.translate()
        await settle()
        host.send(TranslateMessage(kind: .batch, id: 1, texts: ["Bonjour"]))
        host.send(TranslateMessage(kind: .navigated))
        XCTAssertEqual(controller.selectedState, TranslationTabState())
        XCTAssertNil(controller.configuration)
    }

    // MARK: Always translate on this site

    func testASiteSetToAlwaysTranslateStartsByItselfWhenTheLanguageDataIsThere() async throws {
        let sites = FakeSiteStore()
        sites.pairs["example.com"] = (from: "fr", to: "en")
        let (controller, host, _) = try makeController(answer: .installed, sites: sites)
        host.send(language("fr"))
        await settle()
        XCTAssertEqual(controller.selectedState.phase, .working)
        XCTAssertTrue(controller.isAlwaysForSite)
    }

    func testASiteSetToAlwaysTranslateOffersWhenTheLanguageDataIsNotThereYet() async throws {
        let sites = FakeSiteStore()
        sites.pairs["example.com"] = (from: "fr", to: "en")
        let (controller, host, _) = try makeController(answer: .downloadable, sites: sites)
        host.send(language("fr"))
        await settle()
        XCTAssertEqual(controller.selectedState.offeredSource, "fr")
    }

    func testTheAlwaysChoiceIsStoredForTheSiteAndForgottenAgain() async throws {
        let sites = FakeSiteStore()
        let (controller, host, _) = try makeController(sites: sites)
        host.send(language("fr"))
        await settle()
        controller.toggleAlwaysForSite()
        await settle()
        XCTAssertEqual(sites.pairs["example.com"]?.from, "fr")
        XCTAssertEqual(sites.pairs["example.com"]?.to, "en")
        XCTAssertTrue(controller.selectedState.isTranslating)
        controller.toggleAlwaysForSite()
        XCTAssertNil(sites.pairs["example.com"])
    }

    // MARK: Always translate a language

    private func storedLists(_ settings: AxionSettings) throws -> TranslationSettings {
        _ = try settings.reload()
        return TranslationSettings(values: settings.values())
    }

    func testALanguageSetToAlwaysTranslatesByItselfWhenTheLanguageDataIsThere() async throws {
        let (controller, host, settings) = try makeController(answer: .installed)
        try settings.set("translation.always_languages", .list([.string("fr")]))
        try settings.save()
        host.send(language("fr-CA"))
        await settle()
        XCTAssertEqual(controller.selectedState.phase, .working)
        XCTAssertEqual(controller.selectedState.pair, TranslationPair(source: "fr", target: "en"))
        // Another language is only offered (or, as here with data installed, left to the offer).
        host.send(TranslateMessage(kind: .navigated))
        host.send(language("de"))
        await settle()
        XCTAssertEqual(controller.selectedState.offeredSource, "de")
    }

    func testALanguageSetToAlwaysIsOfferedWhenTheLanguageDataIsNotThereYet() async throws {
        let (controller, host, settings) = try makeController(answer: .downloadable)
        try settings.set("translation.always_languages", .list([.string("fr")]))
        try settings.save()
        host.send(language("fr"))
        await settle()
        XCTAssertEqual(controller.selectedState.offeredSource, "fr")
    }

    func testNeverForASiteBeatsAnAlwaysLanguage() async throws {
        let (controller, host, settings) = try makeController(answer: .installed)
        try settings.set("translation.always_languages", .list([.string("fr")]))
        try settings.set("translation.never_sites", .list([.string("example.com")]))
        try settings.save()
        host.send(language("fr"))
        await settle()
        XCTAssertEqual(controller.selectedState.phase, .idle)
    }

    func testTheAlwaysLanguageChoiceIsStoredTranslatesAndIsForgottenAgain() async throws {
        let (controller, host, settings) = try makeController()
        host.send(language("fr"))
        await settle()
        XCTAssertTrue(controller.canChooseLanguage)
        controller.toggleAlwaysForLanguage()
        await settle()
        XCTAssertTrue(controller.isAlwaysForLanguage)
        XCTAssertTrue(controller.selectedState.isTranslating)
        XCTAssertEqual(try storedLists(settings).alwaysLanguages, ["fr"])
        controller.toggleAlwaysForLanguage()
        XCTAssertFalse(controller.isAlwaysForLanguage)
        XCTAssertEqual(try storedLists(settings).alwaysLanguages, [])
    }

    func testNeverForALanguageReplacesAlwaysAndClosesTheOffer() async throws {
        let (controller, host, settings) = try makeController()
        try settings.set("translation.always_languages", .list([.string("fr")]))
        try settings.save()
        host.send(language("fr"))
        await settle()
        controller.toggleNeverForLanguage()
        XCTAssertTrue(controller.isNeverForLanguage)
        XCTAssertFalse(controller.isAlwaysForLanguage)
        XCTAssertFalse(controller.selectedState.showsBar)
        let stored = try storedLists(settings)
        XCTAssertEqual(stored.knownLanguages, ["fr"])
        XCTAssertEqual(stored.alwaysLanguages, [])
        // The next French page is not offered.
        host.send(TranslateMessage(kind: .navigated))
        host.send(language("fr"))
        await settle()
        XCTAssertNil(controller.selectedState.offeredSource)
    }

    func testNoLanguageChoiceForAPageInTheTargetLanguageOrOfUnknownLanguage() async throws {
        let (controller, host, _) = try makeController()
        XCTAssertFalse(controller.canChooseLanguage)
        host.send(language("en"))
        await settle()
        XCTAssertFalse(controller.canChooseLanguage)
    }

    func testTheTargetCanBeChangedAndAShownTranslationGoesBack() async throws {
        let (controller, host, settings) = try makeController()
        host.send(language("fr"))
        await settle()
        controller.translate()
        await settle()
        controller.setTarget("de")
        XCTAssertEqual(controller.targetCode(), "de")
        XCTAssertEqual(try storedLists(settings).targetLanguage, "de")
        XCTAssertEqual(controller.selectedState.phase, .idle)
        XCTAssertTrue(host.scripts.contains { $0.contains("stop()") })
    }

    // MARK: The translated bar fades out

    func testTheTranslatedBarHidesItselfAfterTheConfiguredTime() async throws {
        let (controller, host, _) = try makeController()
        host.send(language("fr"))
        await settle()
        controller.translate()
        await settle()
        // A page without text of its own is translated at once.
        host.send(TranslateMessage(kind: .progress, done: 0, total: 0))
        await settle()
        XCTAssertEqual(controller.selectedState.phase, .translated)
        XCTAssertFalse(controller.selectedState.showsBar)
        XCTAssertTrue(controller.isTranslated)
    }

    func testTheTranslatedBarStaysWhenTheTimeIsZero() async throws {
        let (controller, host, settings) = try makeController()
        try settings.set("translation.bar_hide_seconds", .int(0))
        try settings.save()
        host.send(language("fr"))
        await settle()
        controller.translate()
        await settle()
        host.send(TranslateMessage(kind: .progress, done: 0, total: 0))
        await settle()
        XCTAssertEqual(controller.selectedState.phase, .translated)
        XCTAssertTrue(controller.selectedState.showsBar)
    }

    func testTheOfferBarNeverHidesItself() async throws {
        let (controller, host, _) = try makeController()
        host.send(language("fr"))
        await settle()
        XCTAssertEqual(controller.selectedState.offeredSource, "fr")
        XCTAssertTrue(controller.selectedState.showsBar)
    }

    // MARK: Tabs

    func testNothingCanBeTranslatedWithoutAPage() throws {
        let (controller, _, _) = try makeController()
        selection = TranslationSelection()
        XCTAssertFalse(controller.hasPage)
        XCTAssertFalse(controller.canToggle)
        XCTAssertEqual(controller.selectedState, TranslationTabState())
    }

    func testAClosedTabIsForgotten() async throws {
        let (controller, host, _) = try makeController()
        host.send(language("fr"))
        await settle()
        controller.forget(tab: tab)
        XCTAssertNil(controller.states[tab])
    }
}

/// The queue the session's loop takes its batches from.
@MainActor
final class TranslationBatchQueueTests: XCTestCase {
    private let frToEn = TranslationPair(source: "fr", target: "en")
    private let deToEn = TranslationPair(source: "de", target: "en")

    private func request(_ id: UInt32, _ pair: TranslationPair, tab: UUID = UUID()) -> TranslationBatchRequest {
        TranslationBatchRequest(tab: tab, batch: id, texts: ["t\(id)"], pair: pair)
    }

    func testBatchesOfThePairComeInOrder() async {
        let queue = TranslationBatchQueue()
        queue.push(request(1, frToEn))
        queue.push(request(2, frToEn))
        let first = await queue.next(for: frToEn)
        let second = await queue.next(for: frToEn)
        XCTAssertEqual(first, .request(request(1, frToEn, tab: first.tabForTests)))
        XCTAssertEqual(second.batchForTests, 2)
        XCTAssertTrue(queue.isEmpty)
    }

    func testAnotherPairsBatchesWaitUntilNothingIsLeftForTheCurrentOne() async {
        let queue = TranslationBatchQueue()
        queue.push(request(1, deToEn))
        queue.push(request(2, frToEn))
        let first = await queue.next(for: frToEn)
        XCTAssertEqual(first.batchForTests, 2)
        let second = await queue.next(for: frToEn)
        XCTAssertEqual(second, .other(deToEn))
        XCTAssertEqual(queue.firstPair, deToEn)
    }

    func testAWaitingLoopWakesWhenABatchArrives() async {
        let queue = TranslationBatchQueue()
        let waiting = Task { await queue.next(for: frToEn) }
        await Task.yield()
        queue.push(request(5, frToEn))
        let result = await waiting.value
        XCTAssertEqual(result.batchForTests, 5)
    }

    func testACancelledLoopStopsWaiting() async {
        let queue = TranslationBatchQueue()
        let waiting = Task { await queue.next(for: frToEn) }
        await Task.yield()
        waiting.cancel()
        let result = await waiting.value
        XCTAssertEqual(result, .cancelled)
    }

    func testABatchPutBackComesFirst() async {
        let queue = TranslationBatchQueue()
        queue.push(request(2, frToEn))
        queue.pushFront(request(1, frToEn))
        let first = await queue.next(for: frToEn)
        XCTAssertEqual(first.batchForTests, 1)
    }

    func testATabsBatchesCanBeDropped() {
        let queue = TranslationBatchQueue()
        let gone = UUID()
        queue.push(request(1, frToEn, tab: gone))
        queue.push(request(2, frToEn))
        queue.removeAll(tab: gone)
        XCTAssertEqual(queue.count, 1)
    }
}

extension TranslationBatchQueue.Next {
    fileprivate var batchForTests: UInt32? {
        if case .request(let request) = self { return request.batch }
        return nil
    }

    fileprivate var tabForTests: UUID {
        if case .request(let request) = self { return request.tab }
        return UUID()
    }
}
