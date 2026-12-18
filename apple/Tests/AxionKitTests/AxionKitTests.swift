import AxionKit
import Foundation
import XCTest

final class AxionProfileTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-kit-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func openProfile() throws -> AxionProfile {
        try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
    }

    func testOpensAnEmptyProfile() throws {
        let profile = try openProfile()
        XCTAssertEqual(try profile.bookmarks(), [])
        XCTAssertEqual(try profile.recentHistory(limit: 10), [])
        XCTAssertTrue(
            FileManager.default.fileExists(
                atPath: profile.profileDirectory.appendingPathComponent("axion.sqlite").path))
    }

    func testBookmarksRoundTrip() throws {
        let profile = try openProfile()
        let id = try profile.addBookmark(url: "https://example.org/", title: "Example")
        let all = try profile.bookmarks()
        XCTAssertEqual(all.count, 1)
        XCTAssertEqual(all.first?.id, id)
        XCTAssertEqual(all.first?.title, "Example")
        XCTAssertEqual(all.first?.folderPath, "")
        try profile.removeBookmark(id: id)
        XCTAssertEqual(try profile.bookmarks(), [])
    }

    func testRecentSearchesRoundTrip() throws {
        let profile = try openProfile()
        XCTAssertEqual(try profile.recentSearches(), [])
        try profile.addRecentSearch("rust")
        try profile.addRecentSearch("swift")
        try profile.addRecentSearch("Rust")
        XCTAssertEqual(try profile.recentSearches(), ["Rust", "swift"])
        try profile.removeRecentSearch("swift")
        XCTAssertEqual(try profile.recentSearches(), ["Rust"])
        try profile.clearRecentSearches()
        XCTAssertEqual(try profile.recentSearches(), [])
    }

    func testEmptyAddressIsRejected() throws {
        let profile = try openProfile()
        XCTAssertThrowsError(try profile.addBookmark(url: "   ", title: "")) { error in
            XCTAssertTrue(error is CoreError, "got \(error)")
        }
    }

    func testDownloadsRoundTrip() throws {
        let profile = try openProfile()
        XCTAssertEqual(try profile.downloads(), [])
        let done = try profile.addDownload(
            url: "https://example.org/a.zip", path: "/tmp/a.zip", fileName: "a.zip",
            mimeType: "application/zip", size: 2048)
        let failed = try profile.addDownload(
            url: "https://example.org/b.pdf", path: "", fileName: "b.pdf", mimeType: "", size: 0,
            state: .failed)
        let all = try profile.downloads()
        XCTAssertEqual(all.count, 2)
        let first = try XCTUnwrap(all.first { $0.id == done })
        XCTAssertEqual(first.fileName, "a.zip")
        XCTAssertEqual(first.size, 2048)
        XCTAssertEqual(first.state, .complete)
        XCTAssertEqual(first.fileURL?.path, "/tmp/a.zip")
        XCTAssertEqual(try XCTUnwrap(all.first { $0.id == failed }).state, .failed)
        XCTAssertNil(try XCTUnwrap(all.first { $0.id == failed }).fileURL)
        XCTAssertThrowsError(try profile.addDownload(
            url: " ", path: "", fileName: "", mimeType: "", size: 0))
        try profile.removeDownload(id: done)
        XCTAssertEqual(try profile.downloads().map(\.id), [failed])
        try profile.clearDownloads()
        XCTAssertEqual(try profile.downloads(), [])
    }

    func testPlaylistRoundTrip() throws {
        let profile = try openProfile()
        XCTAssertEqual(try profile.playlist(), [])
        let first = try profile.addPlaylistItem(
            title: "Rust in 100 Seconds", pageURL: "https://example.org/v/1",
            mediaURL: "https://example.org/v/1.mp4", duration: 156)
        let second = try profile.addPlaylistItem(title: "", pageURL: "https://example.org/v/2")
        XCTAssertEqual(
            try profile.addPlaylistItem(
                title: "Again", pageURL: "https://example.org/v/3", mediaURL: "https://example.org/v/1.mp4"),
            first)
        let all = try profile.playlist()
        XCTAssertEqual(all.map(\.id), [second, first])
        XCTAssertEqual(all[0].displayTitle, "https://example.org/v/2")
        XCTAssertNil(all[0].mediaURL)
        XCTAssertEqual(all[1].duration, 156, accuracy: 0.001)
        XCTAssertEqual(all[1].downloadState, "none")
        try profile.setPlaylistProgress(id: first, position: 42, watched: true)
        let watched = try XCTUnwrap(try profile.playlist().first { $0.id == first })
        XCTAssertTrue(watched.watched)
        XCTAssertEqual(watched.position, 42, accuracy: 0.001)
        try profile.removePlaylistItem(id: second)
        XCTAssertEqual(try profile.playlist().map(\.id), [first])
        XCTAssertThrowsError(try profile.addPlaylistItem(title: "x", pageURL: "  "))
    }

    func testReadingListRoundTrip() throws {
        let profile = try openProfile()
        XCTAssertEqual(try profile.readingList(), [])
        let first = try profile.addReadingListItem(url: "https://www.example.org/a", title: "First")
        let second = try profile.addReadingListItem(url: "https://example.org/b", title: "")
        // The same page again keeps its entry; only web pages can be saved.
        XCTAssertEqual(try profile.addReadingListItem(url: "HTTPS://www.example.org/a#top", title: ""), first)
        XCTAssertThrowsError(try profile.addReadingListItem(url: "about:blank", title: "x"))
        XCTAssertThrowsError(try profile.addReadingListItem(url: "  ", title: "x"))

        var all = try profile.readingList()
        XCTAssertEqual(all.map(\.id), [first, second], "the page saved again comes first")
        XCTAssertEqual(all.first?.displayTitle, "First")
        XCTAssertEqual(all.first?.host, "example.org")
        XCTAssertEqual(all.last?.displayTitle, "example.org", "no title: the host")
        XCTAssertFalse(all.contains(where: \.isRead))

        try profile.markReadingRead(id: first, read: true)
        all = try profile.readingList()
        XCTAssertTrue(all.first(where: { $0.id == first })?.isRead == true)
        XCTAssertNotNil(all.first(where: { $0.id == first })?.readAt)
        XCTAssertEqual(try profile.readingList(unreadOnly: true).map(\.id), [second])
        XCTAssertEqual(try profile.readingList(limit: 1).count, 1)

        XCTAssertEqual(try profile.clearReadReadingList(), 1)
        XCTAssertEqual(try profile.readingList().map(\.id), [second])
        try profile.removeReadingListItem(id: second)
        try profile.removeReadingListItem(id: 9_999)
        XCTAssertEqual(try profile.readingList(), [])
    }

    func testHistoryAndSearchEverything() throws {
        let profile = try openProfile()
        try profile.recordVisit(url: "https://rust-lang.org/", title: "Rust Programming Language")
        try profile.recordVisit(url: "https://example.org/", title: "Example")
        try profile.addBookmark(url: "https://docs.rs/", title: "Rust docs")
        XCTAssertEqual(try profile.recentHistory(limit: 10).count, 2)
        XCTAssertEqual(try profile.searchHistory("rust").map(\.url), ["https://rust-lang.org/"])

        let hits = try profile.searchEverything("rust")
        XCTAssertTrue(hits.contains { $0.kind == .bookmark && $0.url == "https://docs.rs/" }, "\(hits)")
        XCTAssertTrue(hits.contains { $0.kind == .history && $0.url == "https://rust-lang.org/" }, "\(hits)")

        // A later write is seen by the next search.
        try profile.addBookmark(url: "https://rustup.rs/", title: "rustup")
        XCTAssertTrue(try profile.searchEverything("rustup").contains { $0.url == "https://rustup.rs/" })
    }

    func testReopeningKeepsTheData() throws {
        do {
            let profile = try openProfile()
            try profile.addBookmark(url: "https://example.org/", title: "Example")
        }
        XCTAssertEqual(try openProfile().bookmarks().map(\.url), ["https://example.org/"])
    }

    func testSessionRoundTripAndWriteGuard() throws {
        let tabs = [
            SessionTabState(url: "https://a.example/", title: "A", isPinned: true),
            SessionTabState(url: "", title: "", isSelectedInSet: true),
            SessionTabState(
                url: "https://w.example/2", title: "W", groupID: 1, isSelectedInSet: true,
                history: [
                    SessionHistoryEntry(url: "https://w.example/1", title: "One"),
                    SessionHistoryEntry(url: "https://w.example/2", title: "W"),
                ], historyIndex: 1),
            SessionTabState(url: "https://secret.example/", title: "S", isPrivate: true),
        ]
        let window = SessionWindowState(
            tabs: tabs, activeIndex: 2, groups: [SessionGroupState(id: 1, name: "Work", color: "green", position: 0)])
        do {
            let profile = try openProfile()
            // Not read yet: nothing is written.
            XCTAssertFalse(try profile.saveSession([window]))
            XCTAssertEqual(try profile.loadSession(), [])
            XCTAssertTrue(try profile.saveSession([window]))
            XCTAssertTrue(profile.restoresSessionAtLaunch)
        }
        let loaded = try openProfile().loadSession()
        XCTAssertEqual(loaded.count, 1)
        let restored = try XCTUnwrap(loaded.first)
        // The private tab was dropped; the rest came back as saved (seconds precision).
        XCTAssertEqual(restored.tabs.map(\.url), ["https://a.example/", "", "https://w.example/2"])
        XCTAssertEqual(restored.activeIndex, 2)
        XCTAssertEqual(restored.tabs[0].isPinned, true)
        XCTAssertEqual(restored.tabs[2].groupID, 1)
        XCTAssertEqual(restored.tabs[2].history.map(\.url), ["https://w.example/1", "https://w.example/2"])
        XCTAssertEqual(restored.tabs[2].historyIndex, 1)
        XCTAssertEqual(restored.groups.map(\.name), ["Work"])
        XCTAssertEqual(restored.groups.first?.color, "green")
    }
}

final class SettingsSchemaTests: XCTestCase {
    func testTheCoreSchemaDecodes() throws {
        let schema = try SettingsSchema.load()
        XCTAssertGreaterThan(schema.entries.count, 100)
        XCTAssertEqual(schema.sections.first?.id, "general", "panes come in the core's order")
        let tabs = try XCTUnwrap(schema.sections.first { $0.id == "tabs" })
        XCTAssertEqual(tabs.title, "Tabs")
        XCTAssertTrue(tabs.groups.flatMap(\.entries).contains { $0.key == "tabs.freeze_after_minutes" })
        XCTAssertFalse(
            schema.sections.flatMap { $0.groups + $0.rawGroups }.flatMap(\.entries).contains { $0.section == "theme" },
            "rendering tokens are not shown")
        let pause = try XCTUnwrap(schema.entry("tabs.freeze_after_minutes"))
        XCTAssertEqual(pause.label, "Pause tabs after")
        XCTAssertTrue(pause.labeled)
        XCTAssertNotNil(pause.range)
        let theme = try XCTUnwrap(schema.entry("appearance.theme"))
        XCTAssertEqual(theme.choices.map(\.label), ["Light", "Dark", "Auto"])
        let search = try XCTUnwrap(schema.entry("general.search_url"))
        XCTAssertEqual(search.kind, .string)
        XCTAssertEqual(search.defaultValue.stringValue, AddressInput.defaultSearchTemplate)
        XCTAssertTrue(schema.entries.contains { $0.kind == .bool && $0.defaultValue.boolValue != nil })
        // The Mac app leaves out keys of the Linux and Windows interface.
        XCTAssertFalse(schema.sections.flatMap(\.groups).flatMap(\.entries).contains { $0.key == "window.decorations" })
        // German names come from the catalog.
        XCTAssertEqual(Localizer(language: "de")(pause.label), "Tabs pausieren nach")
    }

    func testGroupsAndLabels() throws {
        let json = """
            [{"key":"a.x","section":"a","kind":"int","default":3,"label":"X","labeled":true,"category":"one","group":""},
             {"key":"a.t.y_z","section":"a","kind":"float","default":1.5,"label":"Y z","labeled":true,"category":"one","group":"Box"},
             {"key":"a.list","section":"a","kind":"list","default":["p","q"],"label":"List","labeled":false,"category":"one","group":"A"},
             {"key":"a.opt","section":"a","kind":"optional","default":null,"label":"Opt","labeled":true,"category":"two","group":"",
              "choices":[{"value":"x","label":"Ex"},{"value":2,"label":"Two"}],"range":null},
             {"key":"a.desk","section":"a","kind":"bool","default":true,"label":"Desk","labeled":true,"category":"one","group":"","desktop_only":true},
             {"key":"theme.c","section":"theme","kind":"string","default":"#fff","label":"C","category":""}]
            """
        let categories = """
            [{"id":"two","title":"Two"},{"id":"one","title":"One"},{"id":"empty","title":"Empty"}]
            """
        let schema = try SettingsSchema(json: json, categoriesJSON: categories)
        XCTAssertEqual(schema.sections.map(\.id), ["two", "one"], "category order, empty panes left out")
        let one = schema.sections[1]
        XCTAssertEqual(one.groups.map(\.title), ["", "Box"])
        XCTAssertEqual(one.groups[0].entries.map(\.key), ["a.x"], "desktop-only keys are left out")
        XCTAssertEqual(one.rawGroups.map(\.title), ["A"])
        XCTAssertEqual(schema.sections[0].groups[0].entries[0].choices.map(\.label), ["Ex", "Two"])
        XCTAssertEqual(schema.entry("a.x")?.defaultValue.intValue, 3)
        XCTAssertEqual(schema.entry("a.t.y_z")?.defaultValue.doubleValue, 1.5)
        XCTAssertEqual(schema.entry("a.list")?.defaultValue.summary, "p, q")
        XCTAssertEqual(schema.entry("a.opt")?.defaultValue, .null)
        XCTAssertEqual(SettingsSchema.humanize("search_everything"), "Search everything")
        let withDesktop = try SettingsSchema(json: json, categoriesJSON: categories, includeDesktopOnly: true)
        XCTAssertEqual(withDesktop.sections[1].groups[0].entries.map(\.key), ["a.x", "a.desk"])
    }

    func testValuesRoundTripThroughJSON() throws {
        let value = SchemaValue.list([.string("a"), .int(2), .map(["k": .bool(true)])])
        XCTAssertEqual(try SchemaValue.decodeJSON(value.jsonText), value)
        XCTAssertEqual(try SchemaValue.decodeJSON("null"), .null)
        XCTAssertTrue(SchemaValue.int(1).sameValue(as: .float(1.0)))
        XCTAssertFalse(SchemaValue.string("1").sameValue(as: .int(1)))
    }
}

final class AxionSettingsTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-settings-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    func testWriteSaveAndReadBack() throws {
        let settings = try AxionSettings(configDirectory: directory)
        XCTAssertEqual(try settings.value("home.show_clock"), .bool(true))
        XCTAssertTrue(settings.isDefault("home.show_clock"))
        try settings.set("home.show_clock", .bool(false))
        try settings.set("appearance.theme", .string("dark"))
        try settings.set("home.background_dim", .float(0.5))
        XCTAssertTrue(settings.hasChanges)
        try settings.save()
        XCTAssertFalse(settings.hasChanges)

        let text = try String(contentsOf: directory.appendingPathComponent("config.toml"), encoding: .utf8)
        XCTAssertTrue(text.contains("show_clock = false"), text)

        let again = try AxionSettings(configDirectory: directory)
        XCTAssertEqual(try again.value("home.show_clock"), .bool(false))
        XCTAssertEqual(try again.value("appearance.theme"), .string("dark"))
        XCTAssertEqual(try again.value("home.background_dim").doubleValue ?? 0, 0.5, accuracy: 0.0001)
        XCTAssertEqual(again.values()["appearance.theme"], .string("dark"))
        XCTAssertFalse(again.isDefault("home.show_clock"))

        try again.reset("home.show_clock")
        try again.save()
        XCTAssertTrue(try AxionSettings(configDirectory: directory).isDefault("home.show_clock"))
    }

    func testRefusedValuesChangeNothing() throws {
        let settings = try AxionSettings(configDirectory: directory)
        XCTAssertThrowsError(try settings.set("home.show_clock", .string("yes"))) { error in
            XCTAssertTrue(error is CoreError, "got \(error)")
        }
        XCTAssertThrowsError(try settings.set("appearance.theme", .string("purple")))
        XCTAssertThrowsError(try settings.set("no.such_key", .bool(true)))
        XCTAssertFalse(settings.hasChanges)
    }

    func testAnotherWritersChangeIsKept() throws {
        let ours = try AxionSettings(configDirectory: directory)
        let theirs = try AxionSettings(configDirectory: directory)
        try theirs.set("tabs.limit_memory", .bool(true))
        try theirs.save()
        try ours.set("home.show_clock", .bool(false))
        try ours.save()
        let after = try AxionSettings(configDirectory: directory)
        XCTAssertEqual(try after.value("tabs.limit_memory"), .bool(true))
        XCTAssertEqual(try after.value("home.show_clock"), .bool(false))
        XCTAssertTrue(try theirs.reload())
        XCTAssertEqual(try theirs.value("home.show_clock"), .bool(false))
    }

    func testUnknownKeysAreReported() throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try "[tabs]\nnope = 1\n".write(
            to: directory.appendingPathComponent("config.toml"), atomically: true, encoding: .utf8)
        XCTAssertThrowsError(try AxionSettings(configDirectory: directory)) { error in
            XCTAssertTrue(String(describing: error).contains("tabs.nope"), "got \(error)")
        }
    }

    func testShortcutsComeFromTheKeymap() throws {
        let settings = try AxionSettings(configDirectory: directory)
        let focus = try XCTUnwrap(settings.shortcuts().first { $0.action == "focus_address_bar" })
        XCTAssertEqual(focus.chord?.key, "l")
        XCTAssertEqual(focus.chord?.command, true)
        XCTAssertEqual(focus.chord?.symbols, "⌘L")
        XCTAssertEqual(focus.title(Localizer(language: "en")), "Focus address bar")
        let tab3 = try XCTUnwrap(settings.shortcuts().first { $0.action == "select_tab_3" })
        XCTAssertEqual(tab3.title(Localizer(language: "en")), "Select tab 3")
        try settings.set("keymap.focus_address_bar", .string("Ctrl+Shift+E"))
        XCTAssertEqual(settings.shortcuts().first { $0.action == "focus_address_bar" }?.chord?.symbols, "⇧⌘E")
        XCTAssertTrue(AxionCore.defaultShortcuts().contains { $0.mediaOnly })
    }
}

final class LocalizerTests: XCTestCase {
    func testGermanComesFromTheCoreCatalog() {
        XCTAssertEqual(Localizer(language: "de")("Bookmarks"), "Lesezeichen")
        XCTAssertEqual(Localizer(language: "en")("Bookmarks"), "Bookmarks")
        XCTAssertEqual(Localizer(language: "xx")("Bookmarks"), "Bookmarks")
        XCTAssertTrue(AxionCore.languages().contains { $0.code == "de" })
        XCTAssertEqual(Localizer.preferred(["de-DE", "en-US"]).language, "de")
    }
}

final class AddressInputTests: XCTestCase {
    func testClassifiesInput() {
        XCTAssertEqual(AddressInput.parse("https://example.org/a"), .url(URL(string: "https://example.org/a")!))
        XCTAssertEqual(AddressInput.parse(" example.org "), .url(URL(string: "https://example.org")!))
        XCTAssertEqual(AddressInput.parse("localhost:8080"), .url(URL(string: "https://localhost:8080")!))
        XCTAssertEqual(AddressInput.parse("rust borrow checker"), .search("rust borrow checker"))
        XCTAssertEqual(AddressInput.parse("swift"), .search("swift"))
        XCTAssertNil(AddressInput.parse("   "))
    }

    func testSearchDestinationEncodesTheQuery() {
        let url = AddressInput.search("a&b c").destination()
        XCTAssertEqual(url?.absoluteString, "https://www.google.com/search?q=a%26b%20c")
    }
}

final class AddressDisplayHostTests: XCTestCase {
    func testDisplayHostDropsWww() {
        XCTAssertEqual(AddressInput.displayHost(of: URL(string: "https://www.example.org/a?b=1")), "example.org")
        XCTAssertEqual(AddressInput.displayHost(of: URL(string: "https://news.example.org/")), "news.example.org")
        XCTAssertEqual(AddressInput.displayHost(of: nil), "")
    }

    func testDefaultSearchIsGoogle() {
        let url = AddressInput.search("swift").destination()
        XCTAssertEqual(url?.absoluteString, "https://www.google.com/search?q=swift")
    }
}

final class SystemSettingsSyncTests: XCTestCase {
    private var suiteName = ""
    private var defaults: UserDefaults!
    private var directory: URL!

    override func setUpWithError() throws {
        suiteName = "axion-system-settings-tests-\(UUID().uuidString)"
        defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-system-settings-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        defaults.removePersistentDomain(forName: suiteName)
        try? FileManager.default.removeItem(at: directory)
    }

    private func makeSync() throws -> SystemSettingsSync {
        let sync = SystemSettingsSync(defaults: defaults, schema: try SettingsSchema.load())
        sync.registerDefaults()
        return sync
    }

    func testTheCoreListsTheBundleKeys() {
        let keys = AxionCore.systemSettingKeys()
        let control = { (key: String) in keys.first { $0.key == key }?.control }
        XCTAssertEqual(control("home.show_clock"), .toggle)
        XCTAssertEqual(control("shields.default_level"), .multiValue)
        XCTAssertEqual(control("general.search_url"), .textField)
        XCTAssertNil(control("window.decorations"), "desktop-only keys are not in the Settings app")
    }

    func testRegisteredDefaultsAreTheCoresDefaults() throws {
        _ = try makeSync()
        XCTAssertEqual(defaults.object(forKey: "home.show_clock") as? Bool, true)
        XCTAssertEqual(defaults.string(forKey: "shields.default_level"), "standard")
        XCTAssertEqual(defaults.string(forKey: "passwords.clear_clipboard_seconds"), "60", "text fields hold text")
    }

    func testUntouchedValuesLeaveTheConfigAlone() throws {
        let settings = try AxionSettings(configDirectory: directory)
        // As if the desktop browser had written it.
        try settings.set("shields.default_level", .string("aggressive"))
        try settings.save()
        let sync = try makeSync()
        XCTAssertEqual(sync.apply(to: settings), SystemSettingsSync.Outcome())
        XCTAssertEqual(try settings.value("shields.default_level"), .string("aggressive"))
        XCTAssertFalse(settings.hasChanges)
    }

    func testChangedValuesReachConfigToml() throws {
        let settings = try AxionSettings(configDirectory: directory)
        let sync = try makeSync()
        sync.apply(to: settings)
        // What the Settings app writes.
        defaults.set(false, forKey: "home.show_clock")
        defaults.set("aggressive", forKey: "shields.default_level")
        defaults.set("30", forKey: "passwords.clear_clipboard_seconds")
        let outcome = sync.apply(to: settings)
        XCTAssertEqual(
            outcome.applied, ["home.show_clock", "passwords.clear_clipboard_seconds", "shields.default_level"])
        XCTAssertEqual(outcome.refused, [:])
        let reread = try AxionSettings(configDirectory: directory)
        XCTAssertEqual(try reread.value("home.show_clock"), .bool(false))
        XCTAssertEqual(try reread.value("shields.default_level"), .string("aggressive"))
        XCTAssertEqual(try reread.value("passwords.clear_clipboard_seconds").doubleValue ?? 0, 30, accuracy: 0.001)
        // Nothing changed since: nothing to do.
        XCTAssertEqual(sync.apply(to: settings).applied, [])
    }

    func testRefusedValuesAreReported() throws {
        let settings = try AxionSettings(configDirectory: directory)
        let sync = try makeSync()
        defaults.set("purple", forKey: "shields.default_level")
        defaults.set("abc", forKey: "passwords.clear_clipboard_seconds")
        defaults.set(false, forKey: "home.show_clock")
        let outcome = sync.apply(to: settings)
        XCTAssertEqual(outcome.applied, ["home.show_clock"])
        XCTAssertEqual(Set(outcome.refused.keys), ["shields.default_level", "passwords.clear_clipboard_seconds"])
        XCTAssertEqual(try AxionSettings(configDirectory: directory).value("home.show_clock"), .bool(false))
        XCTAssertEqual(try settings.value("shields.default_level"), .string("standard"))
    }
}
