import AxionKit
import AxionUI
import Foundation
import XCTest

/// A page host without an engine, for the lock tests.
@MainActor
private final class LockFakeHost: PageHost {
    let view = PlatformView()
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?

    func load(_ url: URL) { state.url = url }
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
final class SettingsLinkTests: XCTestCase {
    private func sections() throws -> [SettingSection] {
        try SettingsSchema.load().sections
    }

    func testAPaneWithoutKeyOpensThatPane() throws {
        let result = SettingsLinkResolver.resolve(SettingsDestination(pane: .privacy), in: try sections())
        XCTAssertEqual(result?.paneID, "privacy")
        XCTAssertNil(result?.key)
    }

    func testAKeyOfThePaneIsKept() throws {
        let result = SettingsLinkResolver.resolve(
            SettingsDestination(pane: .privacy, key: "shields.default_level"), in: try sections())
        XCTAssertEqual(result?.paneID, "privacy")
        XCTAssertEqual(result?.key, "shields.default_level")
        XCTAssertEqual(result?.needsAllKeys, false)
    }

    func testAKeyInAnotherPaneWinsOverTheGivenPane() throws {
        let result = SettingsLinkResolver.resolve(
            SettingsDestination(pane: .general, key: "shields.default_level"), in: try sections())
        XCTAssertEqual(result?.paneID, "privacy")
    }

    func testAnUnknownKeyKeepsThePaneWithoutHighlight() throws {
        let result = SettingsLinkResolver.resolve(
            SettingsDestination(pane: .websites, key: "no.such_key"), in: try sections())
        XCTAssertEqual(result?.paneID, "websites")
        XCTAssertNil(result?.key)
    }

    func testNoPanesResolvesToNothing() {
        XCTAssertNil(SettingsLinkResolver.resolve(SettingsDestination(pane: .general), in: []))
    }

    func testEveryPaneIDIsARealPane() throws {
        let ids = Set(try sections().map(\.id))
        // The Apple Settings show a pane only when it has rows; the ones every link uses exist.
        for pane in [SettingsPaneID.general, .privacy, .passwords, .websites] {
            XCTAssertTrue(ids.contains(pane.rawValue), pane.rawValue)
        }
    }

    func testOpeningSelectsThePaneAndFocusesTheKey() throws {
        let model = SettingsModel(configDirectory: nil)
        model.searchText = "zzz"
        model.open(SettingsDestination(pane: .general, key: "downloads.ask_where_to_save"))
        XCTAssertEqual(model.selectedSectionID, "general")
        XCTAssertEqual(model.requestedPaneID, "general")
        XCTAssertEqual(model.focusKey, "downloads.ask_where_to_save")
        XCTAssertEqual(model.searchText, "")
    }

    func testBrowserModelQueuesTheRequest() {
        let model = BrowserModel(profile: nil, makeHost: { LockFakeHost() })
        model.openSettings(pane: .passwords, key: "passwords.autofill")
        XCTAssertEqual(model.requestedSettings, SettingsDestination(pane: .passwords, key: "passwords.autofill"))
    }
}

@MainActor
private final class LockSettingsBox {
    var value: PrivateLockSettings
    init(_ value: PrivateLockSettings) { self.value = value }
}

@MainActor
final class PrivateLockModelTests: XCTestCase {
    func testTheLockObjectAsksTheAuthenticator() async {
        let auth = ScriptedAuthenticator(result: .failed)
        let box = LockSettingsBox(PrivateLockSettings(enabled: true))
        let lock = PrivateLock(settings: { box.value }, authenticator: auth)
        XCTAssertTrue(lock.isCovering)
        let failed = await lock.unlock(reason: "test")
        XCTAssertFalse(failed)
        XCTAssertTrue(lock.isCovering)
        auth.result = .success
        let unlocked = await lock.unlock(reason: "test")
        XCTAssertTrue(unlocked)
        XCTAssertFalse(lock.isCovering)
        XCTAssertEqual(auth.asked, 2)
        // Turning the setting off needs no prompt at all.
        box.value.enabled = false
        lock.enterPrivateSet()
        XCTAssertFalse(lock.isCovering)
    }

    func testNoPasscodeKeepsItLockedAndSaysSo() async {
        let auth = ScriptedAuthenticator(result: .unavailable)
        let lock = PrivateLock(settings: { PrivateLockSettings(enabled: true) }, authenticator: auth)
        let opened = await lock.unlock(reason: "test")
        XCTAssertFalse(opened)
        XCTAssertTrue(lock.unavailable)
        XCTAssertTrue(lock.isCovering)
    }

    func testWithTheSettingOffPrivateTabsAreNeverCovered() async {
        let auth = ScriptedAuthenticator(result: .success)
        let model = BrowserModel(
            profile: nil, makeHost: { LockFakeHost() }, privateLockAuthenticator: auth)
        // Off by default: nothing is covered.
        XCTAssertFalse(model.privateLock.isCovering)
        model.newPrivateTab()
        XCTAssertEqual(model.shownSet, .privateTabs)
        XCTAssertFalse(model.privateLock.isCovering)
    }
}
