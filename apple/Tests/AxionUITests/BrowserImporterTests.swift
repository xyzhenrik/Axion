import AxionKit
import AxionUI
import XCTest

/// An importer backend without the core: fixed sources, fixed counts, chosen failures.
private struct FakeImportBackend: ImportBackend {
    struct Failure: Error, LocalizedError {
        var errorDescription: String? { "broken" }
    }

    let sources: [ImportSource]
    let counts: [String: ImportCounts]
    let failing: Set<String>

    func scan() -> [ImportSource] { sources }

    func importSource(_ source: ImportSource, items: ImportItems) throws -> ImportCounts {
        if failing.contains(source.id) { throw Failure() }
        return counts[source.id] ?? ImportCounts()
    }
}

@MainActor
final class BrowserImporterTests: XCTestCase {
    private func listed(_ id: String, primary: Bool = false) -> ImportSource {
        ImportSource(id: id, browser: id, isPrimary: primary)
    }

    private func makeImporter(
        sources: [ImportSource], counts: [String: ImportCounts] = [:], failing: Set<String> = [],
        onImported: @escaping @MainActor () -> Void = {}
    ) -> BrowserImporter {
        let backend = FakeImportBackend(sources: sources, counts: counts, failing: failing)
        return BrowserImporter(backend: backend, onImported: onImported)
    }

    func testScanListsTheBrowsersAndPreselectsThePrimary() async {
        let importer = makeImporter(sources: [listed("a"), listed("b", primary: true)])
        XCTAssertEqual(importer.phase, .idle)
        await importer.scan()
        XCTAssertEqual(importer.phase, .ready)
        XCTAssertEqual(importer.sources.map(\.id), ["a", "b"])
        XCTAssertEqual(importer.selectedIDs, ["b"])
        XCTAssertTrue(importer.canImport)
    }

    func testNothingChosenCannotImport() async {
        let importer = makeImporter(sources: [listed("a")])
        await importer.scan()
        XCTAssertFalse(importer.canImport)
        importer.selectedIDs = ["a"]
        XCTAssertTrue(importer.canImport)
        importer.items = []
        XCTAssertFalse(importer.canImport)
    }

    func testImportingSumsTheProfilesAndReportsOnce() async {
        var reloads = 0
        let importer = makeImporter(
            sources: [listed("a"), listed("b")],
            counts: [
                "a": ImportCounts(bookmarksAdded: 2, historyAdded: 5),
                "b": ImportCounts(bookmarksAdded: 1, bookmarksExisting: 3),
            ],
            onImported: { reloads += 1 })
        await importer.scan()
        importer.selectedIDs = ["a", "b"]
        await importer.runImport()
        XCTAssertEqual(importer.phase, .finished)
        XCTAssertEqual(importer.counts.bookmarksAdded, 3)
        XCTAssertEqual(importer.counts.historyAdded, 5)
        XCTAssertEqual(importer.counts.bookmarksExisting, 3)
        XCTAssertTrue(importer.failures.isEmpty)
        XCTAssertEqual(reloads, 1)
    }

    func testAFailedProfileIsListedAndTheOthersStillRun() async {
        let importer = makeImporter(
            sources: [listed("a"), listed("b")], counts: ["b": ImportCounts(bookmarksAdded: 4)], failing: ["a"])
        await importer.scan()
        importer.selectedIDs = ["a", "b"]
        await importer.runImport()
        XCTAssertEqual(importer.counts.bookmarksAdded, 4)
        XCTAssertEqual(importer.failures, ["a: broken"])
    }

    func testNothingNewDoesNotReloadTheLibrary() async {
        var reloads = 0
        let importer = makeImporter(
            sources: [listed("a", primary: true)], counts: ["a": ImportCounts(bookmarksExisting: 7)],
            onImported: { reloads += 1 })
        await importer.scan()
        await importer.runImport()
        XCTAssertEqual(importer.phase, .finished)
        XCTAssertEqual(reloads, 0)
    }

    func testChoosingAgainGoesBackToTheChoices() async {
        let importer = makeImporter(sources: [listed("a", primary: true)])
        await importer.scan()
        await importer.runImport()
        importer.chooseAgain()
        XCTAssertEqual(importer.phase, .ready)
        // Not while it is still on the choices.
        importer.chooseAgain()
        XCTAssertEqual(importer.phase, .ready)
    }

    func testABlockedSafariShowsTheFullDiskAccessHelp() async {
        let safari = ImportSource(id: "s", browser: "Safari", family: .safari, isPrimary: true, needsFullDiskAccess: true)
        let importer = makeImporter(sources: [safari])
        await importer.scan()
        XCTAssertTrue(importer.blockedByFullDiskAccess)
        // It is not preselected, so nothing can run.
        XCTAssertFalse(importer.canImport)
    }
}

final class ImportSummaryTests: XCTestCase {
    private let identity: (String) -> String = { $0 }

    func testLinesNameWhatWasAdded() {
        let counts = ImportCounts(bookmarksAdded: 1, historyAdded: 300, readingAdded: 2)
        XCTAssertEqual(
            ImportSummary.lines(counts, t: identity),
            ["Imported 1 bookmark.", "Imported 300 history entries.", "Added 2 pages to the Reading List."])
    }

    func testNothingNewSaysHowManyExisted() {
        let counts = ImportCounts(bookmarksExisting: 3, historyExisting: 4)
        XCTAssertEqual(ImportSummary.lines(counts, t: identity), ["Nothing new to import; 7 already existed."])
    }

    func testABlockedImportHasNoNothingNewLine() {
        XCTAssertEqual(ImportSummary.lines(ImportCounts(needsFullDiskAccess: true), t: identity), [])
    }

    func testHoldingsListWhatIsKnown() {
        let both = ImportSource(id: "a", browser: "A", bookmarkCount: 12, historyCount: 1)
        XCTAssertEqual(ImportSummary.holdings(of: both, t: identity), "12 bookmarks, 1 history entry")
        let none = ImportSource(id: "b", browser: "B")
        XCTAssertNil(ImportSummary.holdings(of: none, t: identity))
        let noHistory = ImportSource(id: "c", browser: "C", hasHistory: false, bookmarkCount: 1, historyCount: 9)
        XCTAssertEqual(ImportSummary.holdings(of: noHistory, t: identity), "1 bookmark")
    }
}
