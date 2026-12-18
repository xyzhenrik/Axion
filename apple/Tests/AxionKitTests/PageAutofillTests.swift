import AxionKit
import Foundation
import XCTest

/// The rules for which web-view messages count (pure).
final class AutofillMessageGateTests: XCTestCase {
    private let page = URL(string: "https://login.example.com/signin")

    func testAMainFrameStringFromThePagesOwnOriginPasses() {
        XCTAssertEqual(
            AutofillMessageGate.accept(
                body: "hello", isMainFrame: true, frameHost: "login.example.com", pageURL: page),
            "hello")
        XCTAssertEqual(
            AutofillMessageGate.accept(
                body: "hello", isMainFrame: true, frameHost: "LOGIN.example.com", pageURL: page),
            "hello", "host names compare without case")
    }

    func testOtherFramesOriginsAndBodiesAreIgnored() {
        // A frame of another origin (an ad, a payment frame) never takes part.
        XCTAssertNil(
            AutofillMessageGate.accept(body: "x", isMainFrame: false, frameHost: "login.example.com", pageURL: page))
        // A message from a document that was already replaced.
        XCTAssertNil(
            AutofillMessageGate.accept(body: "x", isMainFrame: true, frameHost: "evil.example.net", pageURL: page))
        XCTAssertNil(AutofillMessageGate.accept(body: "x", isMainFrame: true, frameHost: nil, pageURL: page))
        // Not a string.
        XCTAssertNil(
            AutofillMessageGate.accept(
                body: ["a": 1], isMainFrame: true, frameHost: "login.example.com", pageURL: page))
        XCTAssertNil(
            AutofillMessageGate.accept(body: 5, isMainFrame: true, frameHost: "login.example.com", pageURL: page))
    }

    func testOnlyWebPagesTakePart() {
        for text in ["file:///tmp/x.html", "about:blank", "data:text/html,hi", "javascript:1"] {
            XCTAssertNil(
                AutofillMessageGate.accept(
                    body: "x", isMainFrame: true, frameHost: "", pageURL: URL(string: text)), text)
        }
        XCTAssertNil(AutofillMessageGate.accept(body: "x", isMainFrame: true, frameHost: "a.com", pageURL: nil))
        XCTAssertEqual(
            AutofillMessageGate.accept(
                body: "x", isMainFrame: true, frameHost: "a.com", pageURL: URL(string: "http://a.com/")), "x")
    }
}

/// The page autofill over the real core (the desktop's form parser, login check and offer
/// planner) with the page script's messages written out by hand.
@MainActor
final class PageAutofillTests: XCTestCase {
    private let page = URL(string: "https://login.example.com/signin")!
    private let tab = "tab-1"
    private let prefix = "\u{1}axion:vault:"

    private func unlockedStore() async -> VaultStore {
        let store = VaultStore(inMemoryWith: MemorySecretStore(), lockAfterMinutes: 0)
        await store.unlock(reason: "test")
        return store
    }

    private func json(_ object: [String: Any]) throws -> String {
        let data = try JSONSerialization.data(withJSONObject: object)
        return prefix + String(decoding: data, as: UTF8.self)
    }

    private func signInScan() throws -> String {
        try json([
            "e": "scan",
            "fields": [
                ["i": 0, "t": "text", "n": "user", "f": true, "g": 0],
                ["i": 1, "t": "password", "n": "pass", "f": true, "g": 0],
            ],
        ])
    }

    private func signUpScan() throws -> String {
        try json([
            "e": "scan",
            "fields": [
                ["i": 0, "t": "text", "n": "email", "f": true, "g": 0],
                ["i": 1, "t": "password", "n": "a", "a": "new-password", "f": true, "g": 0],
                ["i": 2, "t": "password", "n": "b", "a": "new-password", "f": true, "g": 0],
            ],
        ])
    }

    private func submit(_ seq: Int, user: String, password: String) throws -> String {
        try json([
            "e": "submit", "s": seq,
            "fields": [
                ["i": 0, "t": "text", "n": "user", "v": user, "f": true, "g": 0],
                ["i": 1, "t": "password", "n": "pass", "v": password, "f": true, "g": 0],
            ],
        ])
    }

    private func after(_ seq: Int, formStillThere: Bool) throws -> String {
        try json(["e": "after", "s": seq, "form": formStillThere, "cleared": false, "invalid": false])
    }

    private func deliver(_ controller: AutofillController, _ message: String, isMainFrame: Bool = true) {
        controller.receive(
            tab: tab, url: page, body: message, isMainFrame: isMainFrame, frameHost: "login.example.com")
    }

    // MARK: Offers

    func testASignInFormOffersTheSitesLoginsWithoutTheirPasswords() async throws {
        let store = await unlockedStore()
        XCTAssertNotNil(store.add(PasswordDraft(site: "https://example.com", username: "me", password: "test-only-pw")))
        XCTAssertNotNil(store.add(PasswordDraft(site: "https://other.org", username: "you", password: "test-only-2")))
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        let state = controller.state(of: tab)
        XCTAssertEqual(state.logins.map(\.username), ["me"], "this site's logins only")
        XCTAssertEqual(state.logins.first?.host, "example.com")
        XCTAssertFalse(state.needsUnlock)
        XCTAssertFalse(String(describing: state).contains("test-only"), "an offer never carries a password")
    }

    func testFillingGivesTheCoresScriptForThatSiteOnly() async throws {
        let store = await unlockedStore()
        let mine = try XCTUnwrap(store.add(PasswordDraft(site: "https://example.com", username: "me", password: "test-only-pw")))
        let other = try XCTUnwrap(store.add(PasswordDraft(site: "https://other.org", username: "you", password: "test-only-2")))
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())

        let foreign = await controller.fillScript(tab: tab, url: page, loginID: other, reason: "test")
        XCTAssertNil(foreign, "a login is never filled into another site")
        let script = await controller.fillScript(tab: tab, url: page, loginID: mine, reason: "test")
        let text = try XCTUnwrap(script)
        XCTAssertTrue(text.contains("test-only-pw"))
        XCTAssertTrue(text.contains("login.example.com"), "the script checks the host it was made for")
        XCTAssertEqual(controller.state(of: tab), TabAutofill(), "the offer is over once a login was chosen")
    }

    func testALockedVaultOffersTheKeyButtonAndUnlockingTheLogins() async throws {
        let store = await unlockedStore()
        XCTAssertNotNil(store.add(PasswordDraft(site: "https://example.com", username: "me", password: "pw")))
        store.lock()
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        XCTAssertTrue(controller.state(of: tab).needsUnlock)
        XCTAssertTrue(controller.state(of: tab).logins.isEmpty)

        await controller.unlockAndOffer(tab: tab, url: page, reason: "test")
        XCTAssertEqual(store.state, .unlocked)
        XCTAssertFalse(controller.state(of: tab).needsUnlock)
        XCTAssertEqual(controller.state(of: tab).logins.map(\.username), ["me"])
    }

    func testLockingTakesTheLoginsBackIntoTheKeyButton() async throws {
        let store = await unlockedStore()
        XCTAssertNotNil(store.add(PasswordDraft(site: "https://example.com", username: "me", password: "pw")))
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        XCTAssertEqual(controller.state(of: tab).logins.count, 1)
        store.lock()
        XCTAssertTrue(controller.state(of: tab).logins.isEmpty)
        XCTAssertTrue(controller.state(of: tab).needsUnlock)
    }

    func testNoVaultYetMeansNoKeyButton() async throws {
        let store = VaultStore(inMemoryWith: MemorySecretStore(), lockAfterMinutes: 0)
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        XCTAssertEqual(controller.state(of: tab), TabAutofill(), "nothing saved, nothing to unlock")
    }

    func testTheSettingTurnsTheOffersOff() async throws {
        let store = await unlockedStore()
        XCTAssertNotNil(store.add(PasswordDraft(site: "https://example.com", username: "me", password: "pw")))
        let controller = AutofillController(store: store)
        controller.config.autofill = false
        deliver(controller, try signInScan())
        XCTAssertEqual(controller.state(of: tab), TabAutofill())
    }

    func testMessagesFromOtherFramesAndForgedOnesAreIgnored() async throws {
        let store = await unlockedStore()
        XCTAssertNotNil(store.add(PasswordDraft(site: "https://example.com", username: "me", password: "pw")))
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan(), isMainFrame: false)
        controller.receive(
            tab: tab, url: page, body: try signInScan(), isMainFrame: true, frameHost: "ads.example.net")
        controller.receive(
            tab: tab, url: page, body: "{\"e\":\"scan\",\"fields\":[]}", isMainFrame: true,
            frameHost: "login.example.com")
        controller.receive(
            tab: tab, url: URL(string: "about:blank"), body: try signInScan(), isMainFrame: true, frameHost: "")
        XCTAssertEqual(controller.state(of: tab), TabAutofill())
    }

    func testTheHandlerNameMatchesTheCore() async throws {
        let controller = AutofillController(store: await unlockedStore())
        XCTAssertEqual(AutofillController.handlerName, controller.messageHandlerName)
        let script = controller.pageScript()
        XCTAssertTrue(script.contains("messageHandlers.\(AutofillController.handlerName).postMessage"))
        XCTAssertTrue(script.contains("window !== window.top"), "the script runs in the top frame only")
    }

    // MARK: Save Password?

    func testASignInThatWorkedOffersToSaveAndSaves() async throws {
        let store = await unlockedStore()
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        deliver(controller, try submit(1, user: "me", password: "test-only-new"))
        XCTAssertNil(controller.state(of: tab).save, "nothing before the page showed it worked")
        // The sign-in form is gone: it worked.
        deliver(controller, try after(1, formStillThere: false))
        let offer = try XCTUnwrap(controller.state(of: tab).save)
        XCTAssertEqual(offer, SaveOffer(host: "login.example.com", username: "me", isUpdate: false))

        let saved = await controller.acceptSave(tab: tab, reason: "test")
        XCTAssertTrue(saved)
        XCTAssertNil(controller.state(of: tab).save)
        let entry = try XCTUnwrap(store.entries.first)
        XCTAssertEqual(entry.username, "me")
        XCTAssertEqual(store.reveal(entry)?.password, "test-only-new")
    }

    func testAWrongPasswordIsNeverOffered() async throws {
        let store = await unlockedStore()
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        deliver(controller, try submit(1, user: "me", password: "test-only-wrong"))
        // The same form is still there: the login failed.
        deliver(controller, try after(1, formStillThere: true))
        XCTAssertNil(controller.state(of: tab).save)
    }

    func testAChangedPasswordIsOfferedAsAnUpdateAndNotNowIsRemembered() async throws {
        let store = await unlockedStore()
        let id = try XCTUnwrap(store.add(PasswordDraft(site: "https://login.example.com", username: "me", password: "test-only-old")))
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        deliver(controller, try submit(1, user: "me", password: "test-only-newer"))
        deliver(controller, try after(1, formStillThere: false))
        XCTAssertEqual(controller.state(of: tab).save?.isUpdate, true)

        controller.declineSave(tab: tab)
        XCTAssertNil(controller.state(of: tab).save)
        deliver(controller, try submit(2, user: "me", password: "test-only-newer"))
        deliver(controller, try after(2, formStillThere: false))
        XCTAssertNil(controller.state(of: tab).save, "the same credentials are not offered again")

        deliver(controller, try submit(3, user: "me", password: "test-only-third"))
        deliver(controller, try after(3, formStillThere: false))
        let saved = await controller.acceptSave(tab: tab, reason: "test")
        XCTAssertTrue(saved)
        let entry = try XCTUnwrap(store.entries.first { $0.id == id })
        XCTAssertEqual(store.reveal(entry)?.password, "test-only-third")
        XCTAssertEqual(store.entries.count, 1, "an update, not a second login")
    }

    func testTheOfferToSaveCanBeSwitchedOff() async throws {
        let store = await unlockedStore()
        let controller = AutofillController(store: store)
        controller.config.offerToSave = false
        deliver(controller, try signInScan())
        deliver(controller, try submit(1, user: "me", password: "test-only-new"))
        deliver(controller, try after(1, formStillThere: false))
        XCTAssertNil(controller.state(of: tab).save)
    }

    func testSavingAsksToUnlockFirstAndNeverDuplicates() async throws {
        let store = await unlockedStore()
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        deliver(controller, try submit(1, user: "me", password: "test-only-new"))
        store.lock()
        deliver(controller, try after(1, formStillThere: false))
        XCTAssertNotNil(controller.state(of: tab).save, "the offer shows even while locked")
        let saved = await controller.acceptSave(tab: tab, reason: "test")
        XCTAssertTrue(saved, "unlocked for the save")
        XCTAssertEqual(store.entries.count, 1)
    }

    // MARK: Strong passwords

    func testANewPasswordFormSuggestsAStrongPasswordFilledIntoBothFields() async throws {
        let store = await unlockedStore()
        let controller = AutofillController(store: store)
        deliver(controller, try signUpScan())
        XCTAssertTrue(controller.state(of: tab).suggestsPassword)
        let script = try XCTUnwrap(controller.strongPasswordScript(tab: tab, url: page))
        XCTAssertEqual(script.components(separatedBy: "(function").count - 1, 2, "new password and confirmation")
        XCTAssertFalse(controller.state(of: tab).suggestsPassword, "once")
        // A plain sign-in has none.
        let other = AutofillController(store: store)
        deliver(other, try signInScan())
        XCTAssertFalse(other.state(of: tab).suggestsPassword)
        XCTAssertNil(other.strongPasswordScript(tab: tab, url: page))
    }

    func testTheGeneratorSettingsReachTheSuggestion() async throws {
        let store = await unlockedStore()
        let controller = AutofillController(store: store)
        controller.config.generatorLength = 31
        controller.config.generatorSymbols = false
        deliver(controller, try signUpScan())
        let script = try XCTUnwrap(controller.strongPasswordScript(tab: tab, url: page))
        // The password is the JSON string after "pass": of the data object.
        let marker = "\"pass\":\""
        let start = try XCTUnwrap(script.range(of: marker)).upperBound
        let rest = script[start...]
        let end = try XCTUnwrap(rest.firstIndex(of: "\""))
        let password = String(rest[..<end])
        XCTAssertEqual(password.count, 31)
        XCTAssertFalse(password.contains { !$0.isLetter && !$0.isNumber }, "no symbols")
    }

    // MARK: Tabs

    func testClosingATabForgetsItsOffers() async throws {
        let store = await unlockedStore()
        XCTAssertNotNil(store.add(PasswordDraft(site: "https://example.com", username: "me", password: "pw")))
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        XCTAssertFalse(controller.state(of: tab).isEmpty)
        controller.forget(tab: tab)
        XCTAssertTrue(controller.state(of: tab).isEmpty)
    }

    func testANewPageTakesTheOldOffersAway() async throws {
        let store = await unlockedStore()
        XCTAssertNotNil(store.add(PasswordDraft(site: "https://example.com", username: "me", password: "pw")))
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        controller.navigated(tab: tab, url: URL(string: "https://login.example.com/account"))
        XCTAssertTrue(controller.state(of: tab).logins.isEmpty)
    }

    func testDismissingTheBarKeepsItAwayOnThatPage() async throws {
        let store = await unlockedStore()
        XCTAssertNotNil(store.add(PasswordDraft(site: "https://example.com", username: "me", password: "pw")))
        let controller = AutofillController(store: store)
        deliver(controller, try signInScan())
        controller.dismiss(tab: tab, url: page)
        XCTAssertTrue(controller.state(of: tab).isEmpty)
        // The page re-renders and reports its form again: still no offer.
        deliver(controller, try json(["e": "focus", "i": 1]))
        XCTAssertTrue(controller.state(of: tab).isEmpty)
    }
}
