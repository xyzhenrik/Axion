import AxionKit
import Foundation
import XCTest

/// Page translation's pure parts: the offer rules, the page script's protocol and filter rules
/// (the desktop's `page.js` through the core), the batches and the per-tab state.
final class PageTranslationTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-translation-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func openSettings() throws -> AxionSettings {
        try AxionSettings(configDirectory: directory.appendingPathComponent("config"))
    }

    private func openProfile() throws -> AxionProfile {
        try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
    }

    private func input(
        _ language: String, host: String? = "example.com", target: String = "en",
        settings: TranslationSettings = TranslationSettings()
    ) -> PageTranslationPolicy.Input {
        PageTranslationPolicy.Input(pageLanguage: language, host: host, target: target, settings: settings)
    }

    // MARK: Languages

    func testRegionsAreDroppedAndChineseIsToldApart() {
        XCTAssertEqual(TranslationLanguages.code(of: "de-AT"), "de")
        XCTAssertEqual(TranslationLanguages.code(of: " EN_us "), "en")
        XCTAssertEqual(TranslationLanguages.code(of: "no"), "nb")
        XCTAssertEqual(TranslationLanguages.code(of: "zh-CN"), "zh")
        XCTAssertEqual(TranslationLanguages.code(of: "zh-TW"), "zht")
        XCTAssertNil(TranslationLanguages.code(of: ""))
        XCTAssertNil(TranslationLanguages.code(of: "x"))
    }

    func testTheFrameworkGetsTheScriptSubtagsOfChinese() {
        XCTAssertEqual(TranslationLanguages.systemIdentifier(of: "zh"), "zh-Hans")
        XCTAssertEqual(TranslationLanguages.systemIdentifier(of: "zht"), "zh-Hant")
        XCTAssertEqual(TranslationLanguages.systemIdentifier(of: "de"), "de")
        let pair = TranslationPair(source: "zht", target: "en")
        XCTAssertEqual(pair.sourceLanguage?.minimalIdentifier, Locale.Language(identifier: "zh-Hant").minimalIdentifier)
        XCTAssertNil(TranslationPair(source: nil, target: "en").sourceLanguage)
    }

    func testTheTargetIsTheSettingElseTheInterfaceLanguage() {
        XCTAssertEqual(PageTranslationPolicy.target(setting: "fr", interfaceLanguage: "de"), "fr")
        XCTAssertEqual(PageTranslationPolicy.target(setting: "", interfaceLanguage: "de"), "de")
        XCTAssertEqual(PageTranslationPolicy.target(setting: "", interfaceLanguage: "pt-BR"), "pt")
        XCTAssertEqual(PageTranslationPolicy.target(setting: "", interfaceLanguage: ""), "en")
    }

    // MARK: The offer

    func testAPageInAnotherLanguageIsOfferedFromThatLanguage() {
        XCTAssertEqual(PageTranslationPolicy.offeredSource(input("fr-CA")), "fr")
    }

    func testNothingIsOfferedForTheTargetLanguageOrAnUnknownOne() {
        XCTAssertNil(PageTranslationPolicy.offeredSource(input("en-GB")))
        XCTAssertNil(PageTranslationPolicy.offeredSource(input("")))
        XCTAssertNil(PageTranslationPolicy.offeredSource(input("de", target: "de")))
    }

    func testOffersCanBeSwitchedOffAndKnownLanguagesAreSkipped() {
        var settings = TranslationSettings()
        settings.offer = false
        XCTAssertNil(PageTranslationPolicy.offeredSource(input("fr", settings: settings)))
        settings.offer = true
        settings.knownLanguages = ["fr", "ES"]
        XCTAssertNil(PageTranslationPolicy.offeredSource(input("fr-FR", settings: settings)))
        XCTAssertNil(PageTranslationPolicy.offeredSource(input("es", settings: settings)))
        XCTAssertEqual(PageTranslationPolicy.offeredSource(input("de", settings: settings)), "de")
    }

    func testAnAlwaysLanguageIsTranslatedByItself() {
        var settings = TranslationSettings()
        settings.alwaysLanguages = ["fr", "DE"]
        let pair = PageTranslationPolicy.automaticPair(input("fr-CA", settings: settings), sitePair: nil)
        XCTAssertEqual(pair?.from, "fr")
        XCTAssertEqual(pair?.to, "en")
        XCTAssertEqual(PageTranslationPolicy.automaticPair(input("de", settings: settings), sitePair: nil)?.from, "de")
        // Another language, the target itself and an unknown language are left alone.
        XCTAssertNil(PageTranslationPolicy.automaticPair(input("es", settings: settings), sitePair: nil))
        XCTAssertNil(PageTranslationPolicy.automaticPair(input("en", settings: settings), sitePair: nil))
        XCTAssertNil(PageTranslationPolicy.automaticPair(input("", settings: settings), sitePair: nil))
    }

    func testNeverBeatsAlwaysAndNeedsNoOfferSetting() {
        var settings = TranslationSettings()
        settings.alwaysLanguages = ["fr"]
        settings.knownLanguages = ["fr"]
        XCTAssertNil(PageTranslationPolicy.automaticPair(input("fr", settings: settings), sitePair: nil))
        settings.knownLanguages = []
        settings.neverSites = ["example.com"]
        XCTAssertNil(PageTranslationPolicy.automaticPair(input("fr", settings: settings), sitePair: nil))
        settings.neverSites = []
        settings.offer = false
        XCTAssertNotNil(PageTranslationPolicy.automaticPair(input("fr", settings: settings), sitePair: nil))
        // No site (start page, files): nothing happens by itself.
        XCTAssertNil(PageTranslationPolicy.automaticPair(input("fr", host: nil, settings: settings), sitePair: nil))
    }

    func testASitePairWinsAndMustMatchLanguageAndTarget() {
        let settings = TranslationSettings()
        let site = (from: "fr", to: "en")
        XCTAssertEqual(PageTranslationPolicy.automaticPair(input("fr", settings: settings), sitePair: site)?.from, "fr")
        XCTAssertNil(PageTranslationPolicy.automaticPair(input("de", settings: settings), sitePair: site))
        XCTAssertNil(PageTranslationPolicy.automaticPair(input("fr", target: "es", settings: settings), sitePair: site))
    }

    func testALanguageListChangesByCodeNotByTag() {
        XCTAssertEqual(PageTranslationPolicy.languages(["de-AT", "fr"], toggling: "de", on: false), ["fr"])
        XCTAssertEqual(PageTranslationPolicy.languages(["fr"], toggling: "de", on: true), ["fr", "de"])
        XCTAssertEqual(PageTranslationPolicy.languages(["de"], toggling: "de", on: true), ["de"])
    }

    func testNeverSitesCoverTheirSubdomains() {
        var settings = TranslationSettings()
        settings.neverSites = ["example.com", " ", "News.Site"]
        XCTAssertNil(PageTranslationPolicy.offeredSource(input("de", host: "example.com", settings: settings)))
        XCTAssertNil(PageTranslationPolicy.offeredSource(input("de", host: "blog.example.com", settings: settings)))
        XCTAssertNil(PageTranslationPolicy.offeredSource(input("de", host: "news.site", settings: settings)))
        XCTAssertEqual(
            PageTranslationPolicy.offeredSource(input("de", host: "notexample.com", settings: settings)), "de")
        XCTAssertTrue(PageTranslationPolicy.siteListed(["example.com"], host: "EXAMPLE.com"))
        XCTAssertFalse(PageTranslationPolicy.siteListed([""], host: "example.com"))
    }

    func testAPageWithoutASiteGetsNoOffer() {
        XCTAssertNil(PageTranslationPolicy.offeredSource(input("de", host: nil)))
    }

    func testTheSitePairIsTwoDifferentCodes() {
        XCTAssertEqual(PageTranslationPolicy.parsePair("de>en")?.from, "de")
        XCTAssertEqual(PageTranslationPolicy.parsePair("de>en")?.to, "en")
        XCTAssertNil(PageTranslationPolicy.parsePair("de>de"))
        XCTAssertNil(PageTranslationPolicy.parsePair("de>"))
        XCTAssertNil(PageTranslationPolicy.parsePair("de"))
        XCTAssertEqual(PageTranslationPolicy.pairValue(from: "de", to: "en"), "de>en")
    }

    // MARK: Settings

    func testTheSettingsReadTheDesktopKeys() throws {
        let settings = try openSettings()
        XCTAssertEqual(TranslationSettings(values: settings.values()), TranslationSettings())
        try settings.set("translation.offer", .bool(false))
        try settings.set("translation.target_language", .string("fr"))
        try settings.set("translation.never_sites", .list([.string("a.example"), .string("b.example")]))
        try settings.set("translation.known_languages", .list([.string("es")]))
        let read = TranslationSettings(values: settings.values())
        XCTAssertFalse(read.offer)
        XCTAssertEqual(read.targetLanguage, "fr")
        XCTAssertEqual(read.neverSites, ["a.example", "b.example"])
        XCTAssertEqual(read.knownLanguages, ["es"])
        XCTAssertEqual(read.alwaysLanguages, [])
        XCTAssertEqual(read.barHideSeconds, 4)
        try settings.set("translation.always_languages", .list([.string("fr")]))
        try settings.set("translation.bar_hide_seconds", .int(0))
        let more = TranslationSettings(values: settings.values())
        XCTAssertEqual(more.alwaysLanguages, ["fr"])
        XCTAssertEqual(more.barHideSeconds, 0)
    }

    func testASitesAlwaysTranslateValueRoundTripsAndResetClearsIt() throws {
        let profile = try openProfile()
        XCTAssertNil(profile.translateAuto(host: "example.com"))
        try profile.setSiteValue(host: "example.com", key: SiteSettingKey.translateAuto, value: "de>en")
        XCTAssertEqual(profile.translateAuto(host: "example.com")?.from, "de")
        XCTAssertEqual(profile.translateAuto(host: "example.com")?.to, "en")
        XCTAssertNil(profile.translateAuto(host: "other.example"))
        try profile.resetSite(host: "example.com", origins: [])
        XCTAssertNil(profile.translateAuto(host: "example.com"))
    }

    // MARK: The page script

    func testThePageScriptIsTheDesktopsAndHasItsLimitsFilledIn() throws {
        let script = try openSettings().translatePageScript()
        XCTAssertFalse(script.contains("__AXION_"))
        XCTAssertTrue(script.contains("__axionTr"))
        XCTAssertTrue(script.contains("window.top !== window"), "top-level documents only")
    }

    func testTheScriptLeavesCodeFormsAndMarkedTextAlone() throws {
        let script = try openSettings().translatePageScript()
        for tag in ["CODE", "PRE", "TEXTAREA", "INPUT", "SELECT", "SCRIPT", "STYLE", "KBD", "IFRAME"] {
            XCTAssertTrue(script.contains("\"\(tag)\""), "\(tag) is skipped")
        }
        XCTAssertTrue(script.contains("isContentEditable"))
        XCTAssertTrue(script.contains("notranslate"))
        XCTAssertTrue(script.contains("MutationObserver"), "text that appears later")
    }

    func testTheStartScriptCarriesTheTargetAndTheSettingsLimits() throws {
        let settings = try openSettings()
        let start = settings.translateStartScript(target: "de")
        XCTAssertTrue(start.contains("\"target\":\"de\""))
        XCTAssertTrue(start.contains("\"observe\":true"))
        try settings.set("translation.translate_changes", .bool(false))
        XCTAssertTrue(settings.translateStartScript(target: "de").contains("\"observe\":false"))
    }

    func testTheScriptsForABatchCarryItsIdAndTexts() {
        let apply = TranslateScripts.apply(id: 7, texts: ["He said \"hi\"", "a\nb"])
        XCTAssertTrue(apply.contains("apply(7"))
        XCTAssertTrue(apply.contains("\\\"hi\\\""))
        XCTAssertTrue(TranslateScripts.fail(id: 7).contains("fail(7"))
        XCTAssertTrue(TranslateScripts.stop.contains("stop()"))
    }

    // MARK: Messages

    private let marker = "\u{1}axion:tr:"

    func testMessagesOfThePageParse() throws {
        let batch = try XCTUnwrap(
            TranslateMessage.parse(marker + #"{"t":"batch","id":4,"texts":["a","b"]}"#))
        XCTAssertEqual(batch.kind, .batch)
        XCTAssertEqual(batch.id, 4)
        XCTAssertEqual(batch.texts, ["a", "b"])
        let lang = try XCTUnwrap(TranslateMessage.parse(marker + #"{"t":"lang","lang":"de-AT","declared":true}"#))
        XCTAssertEqual(lang.kind, .lang)
        XCTAssertEqual(lang.language, "de-AT")
        XCTAssertTrue(lang.declared)
        let state = try XCTUnwrap(TranslateMessage.parse(marker + #"{"t":"state","active":true}"#))
        XCTAssertTrue(state.active)
        let progress = try XCTUnwrap(TranslateMessage.parse(marker + #"{"t":"progress","done":3,"total":9}"#))
        XCTAssertEqual(progress.done, 3)
        XCTAssertEqual(progress.total, 9)
    }

    func testOtherTextIsNoMessage() {
        XCTAssertNil(TranslateMessage.parse("hello"))
        XCTAssertNil(TranslateMessage.parse("\u{1}axion:reader:{}"))
        XCTAssertNil(TranslateMessage.parse(marker + "[]"))
    }

    // MARK: Batches

    func testAnswersInAnyOrderLandOnTheirTexts() {
        let sources = ["one", "two", "three"]
        let answers = [(id: "2", text: "drei"), (id: "0", text: "eins"), (id: "1", text: "zwei")]
        XCTAssertEqual(TranslationBatch.assemble(sources: sources, answers: answers), ["eins", "zwei", "drei"])
        XCTAssertTrue(TranslationBatch.isComplete(sources: sources, answers: answers))
    }

    func testAMissingAnswerKeepsTheOriginalText() {
        let result = TranslationBatch.assemble(
            sources: ["one", "two"], answers: [(id: "1", text: "zwei"), (id: "x", text: "?"), (id: "9", text: "?")])
        XCTAssertEqual(result, ["one", "zwei"])
        XCTAssertFalse(
            TranslationBatch.isComplete(sources: ["one", "two"], answers: [(id: "1", text: "zwei")]))
    }

    func testAnEmptyBatchStaysEmpty() {
        XCTAssertEqual(TranslationBatch.assemble(sources: [], answers: []), [])
        XCTAssertTrue(TranslationBatch.isComplete(sources: [], answers: []))
        XCTAssertEqual(TranslationBatch.identifier(at: 12), "12")
    }

    // MARK: A tab's state

    private func message(_ kind: TranslateMessage.Kind, language: String = "", active: Bool = false, done: UInt32 = 0, total: UInt32 = 0)
        -> TranslateMessage
    {
        TranslateMessage(kind: kind, language: language, done: done, total: total, active: active)
    }

    func testTheLanguageIsKeptAndAnOfferNeedsAnIdlePage() {
        var state = TranslationTabState().applying(message(.lang, language: "fr"))
        XCTAssertEqual(state.pageLanguage, "fr")
        state = state.offering("fr")
        XCTAssertEqual(state.offeredSource, "fr")
        XCTAssertTrue(state.showsBar)
        let working = TranslationTabState().beginning(TranslationPair(source: "fr", target: "en"))
        XCTAssertNil(working.offering("fr").offeredSource)
    }

    func testNotNowClosesTheOfferForThePage() {
        var state = TranslationTabState().offering("fr").closingBar()
        XCTAssertEqual(state.phase, .idle)
        XCTAssertFalse(state.showsBar)
        state = state.offering("fr")
        XCTAssertNil(state.offeredSource)
    }

    func testATranslationWorksThenFinishesWhenTheBatchesAreBack() {
        let pair = TranslationPair(source: "fr", target: "en")
        var state = TranslationTabState().offering("fr").beginning(pair)
        XCTAssertEqual(state.phase, .working)
        XCTAssertTrue(state.showsBar)
        state = state.applying(message(.progress, done: 0, total: 2))
        XCTAssertEqual(state.phase, .working)
        state = state.batchSucceeded().applying(message(.progress, done: 2, total: 2))
        XCTAssertEqual(state.phase, .translated)
        XCTAssertTrue(state.isTranslating)
    }

    func testTheOriginalComesBackAndTheOfferStaysClosed() {
        let pair = TranslationPair(source: "fr", target: "en")
        var state = TranslationTabState().beginning(pair).batchSucceeded()
        state = state.applying(message(.state, active: false))
        XCTAssertEqual(state.phase, .idle)
        XCTAssertNil(state.offering("fr").offeredSource)
    }

    func testTheLanguageAttributeOfATranslatedPageIsNotTakenForTheLanguage() {
        let pair = TranslationPair(source: "fr", target: "en")
        var state = TranslationTabState().applying(message(.lang, language: "fr")).beginning(pair)
        state = state.applying(message(.lang, language: "en"))
        XCTAssertEqual(state.pageLanguage, "fr")
    }

    func testAFailureBeforeAnyTranslationFailsTheWholeTranslation() {
        let pair = TranslationPair(source: "fr", target: "en")
        let failed = TranslationTabState().beginning(pair).batchFailed(.failed)
        XCTAssertEqual(failed.phase, .failed(.failed))
        XCTAssertTrue(failed.showsBar)
        // Once something was translated a later failure only counts.
        let later = TranslationTabState().beginning(pair).batchSucceeded().batchFailed(.failed)
        XCTAssertEqual(later.phase, .working)
        XCTAssertEqual(later.batchesFailed, 1)
    }

    func testClosingAFailureAndNavigatingStartOver() {
        let pair = TranslationPair(source: "fr", target: "en")
        let failed = TranslationTabState().beginning(pair).failing(.unsupported)
        XCTAssertEqual(failed.closingBar().phase, .idle)
        XCTAssertEqual(failed.applying(message(.navigated)), TranslationTabState())
    }

    func testTheTranslatedBarCanBeClosedWithoutLosingTheTranslation() {
        let pair = TranslationPair(source: "fr", target: "en")
        var state = TranslationTabState().beginning(pair).batchSucceeded()
        state = state.applying(message(.progress, done: 1, total: 1))
        XCTAssertTrue(state.showsBar)
        state = state.closingBar()
        XCTAssertEqual(state.phase, .translated)
        XCTAssertFalse(state.showsBar)
    }

    func testTheTranslatedBarFadesOutAfterTheConfiguredSeconds() {
        let pair = TranslationPair(source: "fr", target: "en")
        let working = TranslationTabState().beginning(pair)
        // Only a finished translation fades out: not the offer, the progress, a failure.
        XCTAssertNil(working.barHideDelay(seconds: 4))
        XCTAssertNil(TranslationTabState().offering("fr").barHideDelay(seconds: 4))
        XCTAssertNil(working.failing(.failed).barHideDelay(seconds: 4))
        let done = working.batchSucceeded().applying(message(.progress, done: 1, total: 1))
        XCTAssertEqual(done.phase, .translated)
        XCTAssertEqual(done.barHideDelay(seconds: 4), 4)
        XCTAssertEqual(done.barHideDelay(seconds: 10), 10)
        // 0 keeps the bar.
        XCTAssertNil(done.barHideDelay(seconds: 0))
        // Once hidden (by the timer or the close button) nothing is left to schedule.
        let hidden = done.hidingBar()
        XCTAssertNil(hidden.barHideDelay(seconds: 4))
        XCTAssertFalse(hidden.showsBar)
        XCTAssertTrue(hidden.isTranslating)
    }
}
