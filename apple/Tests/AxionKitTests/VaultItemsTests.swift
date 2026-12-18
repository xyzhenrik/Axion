import AxionKit
import Foundation
import XCTest

/// Cards, addresses and secure notes, the password check, the export and the generator, over
/// the real core with the in-memory secret store (no Face ID or passcode in CI).
@MainActor
final class VaultItemsTests: XCTestCase {
    private func unlockedStore(
        secrets: MemorySecretStore = MemorySecretStore()
    ) async -> VaultStore {
        let store = VaultStore(inMemoryWith: secrets, lockAfterMinutes: 0)
        await store.unlock(reason: "test")
        return store
    }

    private func visa() -> CardDraft {
        CardDraft(
            label: "Work Visa", cardholder: "A. Person", number: "4111 1111 1111 1111", expiry: "12/30",
            cvc: "123")
    }

    // MARK: Kinds

    func testCardsAddressesAndNotesAreListedByKind() async throws {
        let store = await unlockedStore()
        XCTAssertNotNil(store.add(PasswordDraft(site: "example.com", username: "me", password: "pw")))
        XCTAssertNotNil(store.addCard(visa()))
        XCTAssertNotNil(store.addAddress(AddressDraft(name: "Home", street: "Main St 1", city: "Berlin")))
        XCTAssertNotNil(store.addNote(NoteDraft(title: "Wifi", text: "hunter2-test-only")))

        XCTAssertEqual(store.counts(), [.login: 1, .card: 1, .address: 1, .note: 1])
        XCTAssertEqual(store.entries.count, 1, "logins have their own list")

        store.selectedKind = .card
        XCTAssertEqual(store.items.map(\.title), ["Work Visa"])
        XCTAssertEqual(store.items.first?.subtitle, "•••• 1111", "a list shows the last four digits only")
        XCTAssertFalse(String(describing: store.items).contains("4111 1111"))

        store.selectedKind = .note
        XCTAssertEqual(store.items.map(\.title), ["Wifi"])
        store.query = "hunter2"
        XCTAssertEqual(store.items, [], "a note's text is never searched")
        store.query = "wifi"
        XCTAssertEqual(store.items.count, 1)
        store.query = ""

        store.selectedKind = .login
        XCTAssertEqual(store.items, [], "no second list while logins are shown")
    }

    func testEmptyItemsAreRefusedAndEditingKeepsTheKind() async throws {
        let store = await unlockedStore()
        XCTAssertNil(store.addCard(CardDraft()))
        XCTAssertEqual(store.problem, .emptyItem)
        XCTAssertNil(store.addNote(NoteDraft()))
        XCTAssertNil(store.addAddress(AddressDraft()))

        store.selectedKind = .note
        let id = try XCTUnwrap(store.addNote(NoteDraft(title: "T", text: "body-test-only")))
        let note = try XCTUnwrap(store.items.first { $0.id == id })
        XCTAssertEqual(store.revealNote(note)?.text, "body-test-only")
        XCTAssertTrue(store.updateNote(note, with: NoteDraft(title: "T2", text: "changed")))
        XCTAssertEqual(store.items.map(\.title), ["T2"])
        XCTAssertFalse(store.updateCard(note, with: visa()), "a note is no card")
        store.delete(note)
        XCTAssertEqual(store.items, [])
    }

    func testAddressesAreReadBackWhole() async throws {
        let store = await unlockedStore()
        let id = try XCTUnwrap(
            store.addAddress(AddressDraft(name: "Home", street: "Main St 1", city: "Berlin", zip: "10115")))
        store.selectedKind = .address
        let item = try XCTUnwrap(store.items.first { $0.id == id })
        let read = try XCTUnwrap(store.revealAddress(item))
        XCTAssertEqual([read.name, read.street, read.city, read.zip], ["Home", "Main St 1", "Berlin", "10115"])
    }

    // MARK: Cards: asked again

    func testACardsNumberAndCodeAskTheUserAgain() async throws {
        let secrets = MemorySecretStore()
        let store = await unlockedStore(secrets: secrets)
        store.cardsAskEveryTime = true
        let id = try XCTUnwrap(store.addCard(visa()))
        store.selectedKind = .card
        let item = try XCTUnwrap(store.items.first { $0.id == id })
        let readsBefore = secrets.reads

        let revealed = await store.revealCard(item, reason: "test")
        let card = try XCTUnwrap(revealed)
        XCTAssertEqual(card.number, "4111 1111 1111 1111")
        XCTAssertEqual(card.cvc, "123")
        XCTAssertEqual(secrets.reads, readsBefore + 1, "the system asked once more")
        XCTAssertFalse(String(describing: card).contains("4111"))
        XCTAssertFalse(String(reflecting: card).contains("123"))

        _ = await store.revealCard(item, reason: "test")
        XCTAssertEqual(secrets.reads, readsBefore + 2, "every time")
    }

    func testACancelledPromptShowsNothingAndReportsNoProblem() async throws {
        let secrets = MemorySecretStore()
        let store = await unlockedStore(secrets: secrets)
        let id = try XCTUnwrap(store.addCard(visa()))
        store.selectedKind = .card
        let item = try XCTUnwrap(store.items.first { $0.id == id })
        secrets.refusesNextRead = true
        let shown = await store.revealCard(item, reason: "test")
        XCTAssertNil(shown)
        XCTAssertNil(store.problem, "cancelling is not a failure")
        XCTAssertEqual(store.state, .unlocked)
    }

    func testTheSettingCanSkipTheSecondPrompt() async throws {
        let secrets = MemorySecretStore()
        let store = await unlockedStore(secrets: secrets)
        store.cardsAskEveryTime = false
        let id = try XCTUnwrap(store.addCard(visa()))
        store.selectedKind = .card
        let item = try XCTUnwrap(store.items.first { $0.id == id })
        let readsBefore = secrets.reads
        let revealed = await store.revealCard(item, reason: "test")
        XCTAssertNotNil(revealed)
        XCTAssertEqual(secrets.reads, readsBefore)
    }

    func testLockingEmptiesEveryList() async throws {
        let store = await unlockedStore()
        store.addNote(NoteDraft(title: "T", text: "x"))
        store.selectedKind = .note
        XCTAssertEqual(store.items.count, 1)
        store.lock()
        XCTAssertEqual(store.items, [])
        XCTAssertNil(store.passwordCheck())
        XCTAssertNil(store.exportEncrypted(password: "x"))
    }

    // MARK: Password check

    func testTheReportGroupsReusedWeakAndCommonPasswords() {
        let issues = [
            PasswordIssue(id: "b", isWeak: false, isReused: true, isCommon: false, reuseGroup: 0),
            PasswordIssue(id: "a", isWeak: false, isReused: true, isCommon: false, reuseGroup: 0),
            PasswordIssue(id: "d", isWeak: true, isReused: true, isCommon: false, reuseGroup: 1),
            PasswordIssue(id: "c", isWeak: false, isReused: true, isCommon: false, reuseGroup: 1),
            PasswordIssue(id: "e", isWeak: false, isReused: true, isCommon: false, reuseGroup: 1),
            PasswordIssue(id: "f", isWeak: true, isReused: false, isCommon: false, reuseGroup: nil),
            PasswordIssue(id: "g", isWeak: false, isReused: false, isCommon: true, reuseGroup: nil),
        ]
        let report = PasswordCheckReport(issues: issues)
        XCTAssertEqual(report.reusedGroups, [["c", "d", "e"], ["a", "b"]], "the larger group first, ids sorted")
        XCTAssertEqual(report.weakIDs, ["d", "f"])
        XCTAssertEqual(report.commonIDs, ["g"])
        XCTAssertEqual(report.affected, 7)
        XCTAssertFalse(report.isClean)
        XCTAssertEqual(report.ids, ["a", "b", "c", "d", "e", "f", "g"])
    }

    func testAnEmptyReportIsClean() {
        let report = PasswordCheckReport(issues: [])
        XCTAssertTrue(report.isClean)
        XCTAssertEqual(report.reusedGroups, [])
        XCTAssertEqual(report.affected, 0)
    }

    func testAGroupOfOneIsNoReuse() {
        let report = PasswordCheckReport(issues: [
            PasswordIssue(id: "a", isWeak: false, isReused: true, isCommon: false, reuseGroup: 3)
        ])
        XCTAssertEqual(report.reusedGroups, [], "reuse needs two logins")
    }

    func testTheCheckOverTheRealVault() async throws {
        let store = await unlockedStore()
        let a = try XCTUnwrap(store.add(PasswordDraft(site: "https://a.example.com", username: "me", password: "Same-Pass-123")))
        let b = try XCTUnwrap(store.add(PasswordDraft(site: "https://b.example.org", username: "me", password: "Same-Pass-123")))
        let weak = try XCTUnwrap(store.add(PasswordDraft(site: "https://c.example.net", username: "me", password: "abc")))
        let common = try XCTUnwrap(store.add(PasswordDraft(site: "https://d.example.io", username: "me", password: "Password1")))
        XCTAssertNotNil(store.add(PasswordDraft(site: "https://e.example.dev", username: "me", password: "Strong-And-Unique-789")))
        let report = try XCTUnwrap(store.passwordCheck())
        XCTAssertEqual(report.reusedGroups, [[a, b].sorted()])
        XCTAssertEqual(report.weakIDs, [weak])
        XCTAssertEqual(report.commonIDs, [common])
        XCTAssertEqual(report.affected, 4, "the strong unique one is fine")
        // The settings' lengths are the policy.
        store.weakLength = 30
        store.strongLength = 40
        XCTAssertGreaterThan(try XCTUnwrap(store.passwordCheck()).affected, 4)
    }

    // MARK: Export and import

    func testTheExportIsEncryptedAndRestoresEverythingElsewhere() async throws {
        let store = await unlockedStore()
        XCTAssertNotNil(store.add(PasswordDraft(site: "example.com", username: "me", password: "test-only-pass")))
        XCTAssertNotNil(store.addNote(NoteDraft(title: "Wifi", text: "hunter2-test-only")))
        XCTAssertNotNil(store.addCard(visa()))

        XCTAssertNil(store.exportEncrypted(password: ""))
        XCTAssertEqual(store.problem, .exportPasswordEmpty)
        let data = try XCTUnwrap(store.exportEncrypted(password: "export-pass"))
        let text = String(decoding: data, as: UTF8.self)
        for secret in ["test-only-pass", "hunter2", "4111"] {
            XCTAssertFalse(text.contains(secret), "the file holds no plain text")
        }

        let other = await unlockedStore()
        XCTAssertNil(other.importExport(data, password: "wrong"))
        XCTAssertEqual(other.problem, .wrongExportPassword)
        XCTAssertEqual(other.importExport(data, password: "export-pass"), 3)
        XCTAssertEqual(other.importExport(data, password: "export-pass"), 0, "no duplicates")
        XCTAssertEqual(other.counts(), [.login: 1, .card: 1, .address: 0, .note: 1])
    }

    func testACSVImportBringsLoginsAndNotes() async throws {
        let store = await unlockedStore()
        let csv = "name,url,username,password,note\nexample.com,https://example.com/,me,\"p,w\",\n"
        XCTAssertEqual(store.importCSV(csv), 1)
        XCTAssertEqual(store.importCSV(csv), 0, "duplicates are skipped")
    }

    // MARK: Generator

    func testGeneratedPasswordsFollowTheSettings() async throws {
        let store = await unlockedStore()
        store.generatorLength = 24
        store.generatorSymbols = true
        for _ in 0..<20 {
            let password = store.generatePassword()
            XCTAssertEqual(password.count, 24)
            XCTAssertTrue(password.contains { $0.isLowercase }, password)
            XCTAssertTrue(password.contains { $0.isUppercase }, password)
            XCTAssertTrue(password.contains { $0.isNumber }, password)
            XCTAssertTrue(password.contains { !$0.isLetter && !$0.isNumber }, "symbols are on")
            XCTAssertFalse(password.contains { "lIO01".contains($0) }, "look-alikes are left out")
        }
        store.generatorSymbols = false
        for _ in 0..<20 {
            XCTAssertFalse(store.generatePassword().contains { !$0.isLetter && !$0.isNumber })
        }
        store.generatorLength = 3
        XCTAssertEqual(store.generatePassword().count, 8, "at least 8")
        XCTAssertNotEqual(store.generatePassword(), store.generatePassword())
    }

    // MARK: Settings

    func testRelatedDomainsAreReadFromTheSettingsValue() {
        let value = SchemaValue.list([
            .list([.string("google.com"), .string("youtube.com")]),
            .list([.string("x.com"), .string("twitter.com")]),
        ])
        XCTAssertEqual(
            RelatedDomains.groups(from: value), [["google.com", "youtube.com"], ["x.com", "twitter.com"]])
        XCTAssertNil(RelatedDomains.groups(from: .string("no")))
        XCTAssertNil(RelatedDomains.groups(from: nil))
        XCTAssertEqual(RelatedDomains.groups(from: .list([])), [])
    }
}
