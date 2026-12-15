import AxionKit
import Foundation
import XCTest

/// `VaultStore` over the real core (`PasswordVault`, the desktop's file format) with the
/// in-memory secret store instead of the Keychain (no Face ID or passcode in CI).
@MainActor
final class VaultStoreTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-vault-tests-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func login(_ site: String, _ user: String, _ password: String) -> PasswordDraft {
        PasswordDraft(site: site, username: user, password: password)
    }

    func testFirstUnlockMakesTheSecretAndTheVault() async throws {
        let secrets = MemorySecretStore()
        let store = VaultStore(profileDirectory: directory, secrets: secrets, lockAfterMinutes: 0)
        XCTAssertEqual(store.state, .locked)
        XCTAssertFalse(store.vaultExists)
        await store.unlock(reason: "test")
        XCTAssertEqual(store.state, .unlocked)
        XCTAssertTrue(secrets.hasSecret())
        XCTAssertEqual(secrets.reads, 1, "the user is asked even on first use")
        XCTAssertTrue(store.vaultExists)
        XCTAssertTrue(
            FileManager.default.fileExists(atPath: directory.appendingPathComponent("vault.sqlite").path))
    }

    func testAddRevealSearchEditDelete() async throws {
        let store = VaultStore(profileDirectory: directory, secrets: MemorySecretStore(), lockAfterMinutes: 0)
        await store.unlock(reason: "test")
        let id = try XCTUnwrap(store.add(login("https://www.github.com/login", "me", "test-only-secret")))
        XCTAssertNotNil(store.add(login("example.org", "other", "pw")))
        XCTAssertNil(store.add(login("  ", "x", "y")))
        XCTAssertEqual(store.problem, .emptySite)
        XCTAssertEqual(store.entries.count, 2)
        let github = try XCTUnwrap(store.entries.first { $0.id == id })
        XCTAssertEqual(github.host, "github.com")
        XCTAssertEqual(github.username, "me")
        XCTAssertFalse(String(describing: store.entries).contains("test-only-secret"))

        let secret = try XCTUnwrap(store.reveal(github))
        XCTAssertEqual(secret.password, "test-only-secret")
        XCTAssertFalse(String(describing: secret).contains("test-only-secret"))
        XCTAssertFalse(String(reflecting: secret).contains("test-only-secret"))

        store.query = "GITHUB"
        XCTAssertEqual(store.entries.map(\.id), [id])
        store.query = "test-only"
        XCTAssertEqual(store.entries, [], "passwords are never searched")
        store.query = ""

        XCTAssertTrue(store.update(github, with: login("https://github.com", "me", "test-only-new")))
        let updated = try XCTUnwrap(store.entries.first { $0.id == id })
        XCTAssertEqual(store.reveal(updated)?.password, "test-only-new")
        store.delete(updated)
        XCTAssertEqual(store.entries.count, 1)

        let generated = store.generatePassword()
        XCTAssertEqual(generated.count, store.generatorLength)
    }

    func testLockWipesAndUnlockAsksAgain() async throws {
        let secrets = MemorySecretStore()
        let store = VaultStore(profileDirectory: directory, secrets: secrets, lockAfterMinutes: 0)
        await store.unlock(reason: "test")
        store.add(login("a.com", "u", "pw"))
        store.lock()
        XCTAssertEqual(store.state, .locked)
        XCTAssertEqual(store.entries, [])
        // A cancelled prompt leaves it locked, without a problem to show.
        secrets.refusesNextRead = true
        await store.unlock(reason: "test")
        XCTAssertEqual(store.state, .locked)
        XCTAssertNil(store.problem)
        await store.unlock(reason: "test")
        XCTAssertEqual(store.state, .unlocked)
        XCTAssertEqual(store.entries.count, 1)
        XCTAssertEqual(secrets.reads, 3)

        // A new store over the same profile and secret (the next launch) reads the same file.
        let next = VaultStore(profileDirectory: directory, secrets: secrets, lockAfterMinutes: 0)
        await next.unlock(reason: "test")
        XCTAssertEqual(next.entries.map(\.host), ["a.com"])
    }

    func testIdleLock() async throws {
        let store = VaultStore(profileDirectory: directory, secrets: MemorySecretStore(), lockAfterMinutes: 0)
        await store.unlock(reason: "test")
        store.add(login("a.com", "u", "pw"))
        store.lockIfIdle()
        XCTAssertEqual(store.state, .unlocked, "0: no idle lock")
        store.lockAfterMinutes = 1e-6
        try await Task.sleep(nanoseconds: 50_000_000)
        store.lockIfIdle()
        XCTAssertEqual(store.state, .locked)
    }

    func testALostSecretOnlyOffersToDelete() async throws {
        let secrets = MemorySecretStore()
        let store = VaultStore(profileDirectory: directory, secrets: secrets, lockAfterMinutes: 0)
        await store.unlock(reason: "test")
        store.add(login("a.com", "u", "pw"))
        store.lock()
        // The Keychain item is gone (the passcode was turned off); the file stays.
        try secrets.deleteSecret()
        let next = VaultStore(profileDirectory: directory, secrets: secrets, lockAfterMinutes: 0)
        await next.unlock(reason: "test")
        XCTAssertEqual(next.state, .lostSecret)
        XCTAssertFalse(secrets.hasSecret(), "no new secret over an existing vault")
        next.deleteLostVault()
        XCTAssertEqual(next.state, .locked)
        XCTAssertFalse(next.vaultExists)
        await next.unlock(reason: "test")
        XCTAssertEqual(next.state, .unlocked)
        XCTAssertEqual(next.entries, [], "a new, empty vault")
    }

    func testAnotherSecretDoesNotOpenTheVault() async throws {
        let first = MemorySecretStore()
        let store = VaultStore(profileDirectory: directory, secrets: first, lockAfterMinutes: 0)
        await store.unlock(reason: "test")
        let other = MemorySecretStore()
        try other.createSecret()
        let stranger = VaultStore(profileDirectory: directory, secrets: other, lockAfterMinutes: 0)
        await stranger.unlock(reason: "test")
        XCTAssertEqual(stranger.state, .locked)
        XCTAssertEqual(stranger.problem, .wrongSecret)
    }

    func testInMemoryVaultForTheTestMode() async throws {
        let store = VaultStore(inMemoryWith: MemorySecretStore())
        await store.unlock(reason: "test")
        XCTAssertEqual(store.state, .unlocked)
        store.add(login("https://github.com", "alex.demo", store.generatePassword()))
        store.lock()
        await store.unlock(reason: "test")
        XCTAssertEqual(store.entries.count, 1, "lock keeps the in-memory vault, unlock opens it again")
    }
}
