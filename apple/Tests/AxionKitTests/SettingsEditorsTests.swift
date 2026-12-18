import AxionKit
import Foundation
import XCTest

/// The pickers computed from the user's settings and the list editors' logic
/// (`AxionKit/SettingsEditors.swift`), with the core's real schema and rules.
final class SettingsEditorsTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-editors-tests-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    func testTheCoreDescribesTheSearchEnginePickerAsData() throws {
        let schema = try SettingsSchema.load()
        let search = try XCTUnwrap(schema.entry("general.search_url"))
        XCTAssertEqual(search.choices.map(\.label), ["DuckDuckGo", "Google", "Brave", "Startpage", "Ecosia"])
        XCTAssertEqual(search.choices.first?.value.stringValue, AddressInput.defaultSearchTemplate)
        XCTAssertEqual(
            search.choicesFrom,
            ChoicesSource(key: SearchEngines.customKey, label: "name", value: "url"))
        let pane = try XCTUnwrap(schema.sections.first { $0.id == "search" })
        XCTAssertTrue(
            pane.groups.flatMap(\.entries).contains { $0.key == "general.search_url" },
            "the picker is a row of the Search pane")
        let list = try XCTUnwrap(schema.entry(SearchEngines.customKey))
        XCTAssertEqual(list.editor, .searchEngines)
        XCTAssertTrue(
            pane.groups.flatMap(\.entries).contains { $0.key == SearchEngines.customKey },
            "the engine list is a row of the Search pane")
    }

    func testListKeysGetTheTextLinesEditor() throws {
        let schema = try SettingsSchema.load()
        for key in ["preferences.languages.custom_words", "safe_browsing.exceptions", "shields.sign_in_hosts"] {
            let entry = try XCTUnwrap(schema.entry(key), key)
            XCTAssertEqual(entry.kind, .list, key)
            XCTAssertEqual(entry.editor, .strings, key)
        }
        XCTAssertNil(try XCTUnwrap(schema.entry("tabs.freeze_after_minutes")).editor)
    }

    func testSlidersFromTheCoreCoverTheNumbersTheDesktopHasSlidersFor() throws {
        let schema = try SettingsSchema.load()
        for key in ["address.suggest_per_section", "home.bookmark_count", "preferences.fonts.size"] {
            let entry = try XCTUnwrap(schema.entry(key), key)
            XCTAssertNotNil(entry.range, key)
            XCTAssertTrue(entry.labeled, key)
        }
    }

    func testOwnEnginesJoinTheFixedChoices() throws {
        let schema = try SettingsSchema.load()
        let search = try XCTUnwrap(schema.entry("general.search_url"))
        XCTAssertEqual(search.allChoices(values: [:]).count, 5, "no own engines: the fixed choices")
        let own = [
            SearchEngine(name: "Wikipedia", keyword: "@wiki", url: "https://w.org/?q={}"),
            // The same address as a built-in engine is not offered twice.
            SearchEngine(name: "My Google", keyword: "@mine", url: "https://www.google.com/search?q={}"),
        ]
        let values = [SearchEngines.customKey: SearchEngines.value(of: own)]
        let choices = search.allChoices(values: values)
        XCTAssertEqual(choices.map(\.label), ["DuckDuckGo", "Google", "Brave", "Startpage", "Ecosia", "Wikipedia"])
        XCTAssertEqual(choices.last?.value, .string("https://w.org/?q={}"))
        // A key without a source keeps its own choices.
        let theme = try XCTUnwrap(schema.entry("appearance.theme"))
        XCTAssertEqual(theme.allChoices(values: values), theme.choices)
    }

    func testEnginesRoundTripThroughSettingsValues() {
        let own = [SearchEngine(name: "Wikipedia", keyword: "@wiki", url: "https://w.org/?q={}")]
        XCTAssertEqual(SearchEngines.engines(in: SearchEngines.value(of: own)), own)
        XCTAssertEqual(SearchEngines.engines(in: nil), [])
        XCTAssertEqual(SearchEngines.engines(in: .list([.string("x"), .map(["name": .string("No address")])])), [])
        XCTAssertEqual(SearchEngines.removing(at: 0, from: own), [])
        XCTAssertEqual(SearchEngines.removing(at: 3, from: own), own)
    }

    func testTheBuiltInEnginesHaveKeywords() {
        let builtin = SearchEngines.builtin()
        XCTAssertEqual(builtin.map(\.name), ["DuckDuckGo", "Google", "Brave", "Startpage", "Ecosia"])
        XCTAssertEqual(builtin.first?.keyword, "@duckduckgo")
        XCTAssertEqual(builtin.first?.url, AddressInput.defaultSearchTemplate)
    }

    func testTheCoreChecksTypedEngines() {
        let own = [SearchEngine(name: "Wikipedia", keyword: "@wiki", url: "https://w.org/?q={}")]
        let ok = SearchEngines.check(
            name: " Maps ", keyword: " @Maps ", url: "https://maps.org/?q=%s", existing: own, max: 20)
        XCTAssertNil(ok.problem)
        XCTAssertEqual(ok.engine, SearchEngine(name: "Maps", keyword: "@maps", url: "https://maps.org/?q={}"))
        let noAddress = SearchEngines.check(name: "Maps", keyword: "@maps", url: "maps.org", existing: own, max: 20)
        XCTAssertEqual(noAddress.problem, "The address needs https:// and %s where the search words go.")
        let taken = SearchEngines.check(
            name: "Other", keyword: "@WIKI", url: "https://o.org/?q=%s", existing: own, max: 20)
        XCTAssertEqual(taken.problem, "Another engine has that keyword.")
        let builtinKeyword = SearchEngines.check(
            name: "Other", keyword: "@google", url: "https://o.org/?q=%s", existing: [], max: 20)
        XCTAssertEqual(builtinKeyword.problem, "Another engine has that keyword.")
        let full = SearchEngines.check(
            name: "Maps", keyword: "@maps", url: "https://maps.org/?q=%s", existing: own, max: 1)
        XCTAssertEqual(full.problem, "There are as many engines as can be kept.")
        let noName = SearchEngines.check(name: "  ", keyword: "@maps", url: "https://m.org/?q=%s", existing: [], max: 20)
        XCTAssertEqual(noName.problem, "Give the engine a name.")
        // The reasons are catalog keys: German comes from the core.
        XCTAssertEqual(
            Localizer(language: "de")("Give the engine a name."), "Gib der Suchmaschine einen Namen.")
    }

    func testRemovingTheEngineInUseFallsBackToTheDefault() {
        let wiki = SearchEngine(name: "Wikipedia", keyword: "@wiki", url: "https://w.org/?q={}")
        let defaultURL = AddressInput.defaultSearchTemplate
        XCTAssertEqual(
            SearchEngines.searchURL(afterRemoving: wiki, current: wiki.url, default: defaultURL), defaultURL)
        XCTAssertEqual(
            SearchEngines.searchURL(afterRemoving: wiki, current: "https://www.google.com/search?q={}", default: defaultURL),
            "https://www.google.com/search?q={}")
    }

    func testTextLinesAreCleanedUp() {
        XCTAssertEqual(StringList.adding("  a.example ", to: []), ["a.example"])
        XCTAssertEqual(StringList.adding("A.EXAMPLE", to: ["a.example"]), ["a.example"], "no duplicate")
        XCTAssertEqual(StringList.adding("   ", to: ["x"]), ["x"])
        XCTAssertEqual(StringList.removing(at: 1, from: ["a", "b", "c"]), ["a", "c"])
        XCTAssertEqual(StringList.removing(at: 9, from: ["a"]), ["a"])
        XCTAssertEqual(StringList.lines(in: StringList.value(of: ["a", "b"])), ["a", "b"])
        XCTAssertEqual(StringList.lines(in: .list([.string("a"), .int(2)])), ["a"])
        XCTAssertEqual(StringList.lines(in: nil), [])
    }

    func testEnginesAndLinesAreSavedThroughTheCore() throws {
        let settings = try AxionSettings(configDirectory: directory)
        let own = [SearchEngine(name: "Wikipedia", keyword: "@wiki", url: "https://w.org/?q={}")]
        try settings.set(SearchEngines.customKey, SearchEngines.value(of: own))
        try settings.set("preferences.languages.custom_words", StringList.value(of: ["axion", "rustc"]))
        try settings.set("general.search_url", .string(own[0].url))
        try settings.save()
        let again = try AxionSettings(configDirectory: directory)
        XCTAssertEqual(SearchEngines.engines(in: try again.value(SearchEngines.customKey)), own)
        XCTAssertEqual(StringList.lines(in: try again.value("preferences.languages.custom_words")), ["axion", "rustc"])
        XCTAssertEqual(try again.value("general.search_url"), .string(own[0].url))
        // The core refuses a list that is no list of text.
        XCTAssertThrowsError(try again.set("preferences.languages.custom_words", .list([.int(1)])))
    }
}
