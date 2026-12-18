import AxionFFI
import Foundation
import Observation

/// A saved login as the Passwords list shows it: never its password.
public struct PasswordEntry: Identifiable, Hashable, Sendable {
    public let id: String
    /// The site as saved (an address or a host).
    public let site: String
    /// The site's host without `www.` (the row's title).
    public let host: String
    public let username: String
    public let created: Date
    public let updated: Date

    public init(id: String, site: String, host: String, username: String, created: Date, updated: Date) {
        self.id = id
        self.site = site
        self.host = host
        self.username = username
        self.created = created
        self.updated = updated
    }

    /// The site as an address (a bare host gets `https://`), for its icon and for opening it.
    public var address: String {
        site.contains("://") ? site : "https://" + site
    }
}

/// One login's secrets, read on demand. Never printed: its descriptions hide the values.
public struct PasswordSecret: Equatable, Sendable, CustomStringConvertible, CustomDebugStringConvertible,
    CustomReflectable
{
    public let password: String
    public let notes: String

    public init(password: String, notes: String) {
        self.password = password
        self.notes = notes
    }

    public var description: String { "PasswordSecret(<hidden>)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

/// A login to add or to save over an entry.
public struct PasswordDraft: Equatable, Sendable, CustomStringConvertible {
    public var site: String
    public var username: String
    public var password: String
    public var notes: String

    public init(site: String = "", username: String = "", password: String = "", notes: String = "") {
        self.site = site
        self.username = username
        self.password = password
        self.notes = notes
    }

    public var description: String { "PasswordDraft(site: \(site), username: \(username), <hidden>)" }
}

/// The state of the Passwords sheet.
public enum VaultState: Equatable, Sendable {
    case locked
    case unlocked
    /// A vault exists but the Keychain has no secret for it any more (the passcode was
    /// removed, or the app's Keychain items were reset): it can only be deleted.
    case lostSecret
}

/// What went wrong, for the view to say in the interface language.
public enum VaultProblem: Equatable, Sendable {
    /// No device passcode: the system offers no protected Keychain item.
    case passcodeNotSet
    case authenticationFailed
    /// The Keychain's secret does not open the vault file.
    case wrongSecret
    /// The profile holds a desktop vault with a master password.
    case needsPassword
    case wrongExportPassword
    case notAnExport
    case emptySite
    /// A card, address or note with nothing in it.
    case emptyItem
    /// The password of an export file is empty.
    case exportPasswordEmpty
    /// Anything else (the core's or the Keychain's message, never secret data).
    case other(String)
}

/// The password vault of the Apple apps: the core's `PasswordVault` (the desktop's
/// `vault.sqlite` format) unlocked with a secret from a `VaultSecretStore` (the Keychain, behind
/// Face ID, Touch ID or the passcode).
///
/// - First use: a random 256-bit secret is made and stored in the Keychain, then read back
///   through the system prompt, and the vault is created with it.
/// - Locking (`lock()`, the app leaving the foreground, or `lockAfterMinutes` without use, i.e.
///   `passwords.lock_after_minutes`) wipes the key and the entries in the core; unlocking asks
///   the user again.
/// - Lists never hold passwords; `reveal` reads one entry's on demand.
@MainActor
@Observable
public final class VaultStore {
    public private(set) var state: VaultState = .locked
    public private(set) var isUnlocking = false
    /// The entries matching `query`, by site (empty while locked).
    public private(set) var entries: [PasswordEntry] = []
    /// The last problem (nil after a call that worked).
    public var problem: VaultProblem?
    /// The search text (site or user name).
    public var query = "" {
        didSet { if query != oldValue { reload() } }
    }
    /// `passwords.lock_after_minutes`: lock after this long without use (0: only when the app
    /// leaves the foreground).
    public var lockAfterMinutes: Double {
        didSet {
            vault?.setLockAfterSeconds(secondsValue: lockAfterSeconds)
            scheduleIdleLock()
        }
    }
    /// `passwords.clear_clipboard_seconds`: a copied password leaves the clipboard after this
    /// long (0: never).
    public var clipboardClearSeconds: Double = 60
    /// `passwords.generator_length` and `passwords.generator_symbols`.
    public var generatorLength = 20
    public var generatorSymbols = true
    /// `passwords.weak_length` and `passwords.strong_length` (the password check).
    public var weakLength = 8
    public var strongLength = 12
    /// `autofill.card_requires_unlock_each_time`: showing a card's number and security code asks
    /// the user (Face ID, Touch ID or the passcode) again, every time.
    public var cardsAskEveryTime = true
    /// `passwords.related_domains`: groups of sites that share one sign-in.
    public var relatedDomains: [[String]] = defaultRelatedDomains() {
        didSet { vault?.setRelatedDomains(groups: relatedDomains) }
    }
    /// What the Passwords sheet lists: logins in `entries`, any other kind in `items`.
    public var selectedKind: VaultKind = .login {
        didSet { if selectedKind != oldValue { reload() } }
    }
    /// The cards, addresses or secure notes matching `query` (when `selectedKind` is one of
    /// those; empty for logins).
    public private(set) var items: [VaultItem] = []
    /// Called after the vault locked (the page autofill takes its offers back).
    @ObservationIgnored public var onLock: (() -> Void)?

    @ObservationIgnored let secrets: VaultSecretStore
    /// nil: an in-memory vault (tests and the CI's demo vault).
    @ObservationIgnored private let profileDirectory: URL?
    @ObservationIgnored var vault: PasswordVault?
    @ObservationIgnored private var lastUse = Date()
    @ObservationIgnored private var idleTask: Task<Void, Never>?
    /// Progress lines without secrets (the iOS app writes them to stderr for CI).
    @ObservationIgnored public var log: ((String) -> Void)?

    /// The vault of `profileDirectory` (`vault.sqlite`), with its secret in `secrets`.
    public init(profileDirectory: URL, secrets: VaultSecretStore, lockAfterMinutes: Double = 5) {
        self.profileDirectory = profileDirectory
        self.secrets = secrets
        self.lockAfterMinutes = max(0, lockAfterMinutes)
    }

    /// A vault that lives in memory only (tests, and the CI's `--vault-test-mode`).
    public init(inMemoryWith secrets: VaultSecretStore, lockAfterMinutes: Double = 5) {
        profileDirectory = nil
        self.secrets = secrets
        self.lockAfterMinutes = max(0, lockAfterMinutes)
    }

    /// The Keychain-backed vault of a profile.
    public static func keychain(profileDirectory: URL, lockAfterMinutes: Double) -> VaultStore {
        VaultStore(
            profileDirectory: profileDirectory,
            secrets: KeychainSecretStore(account: KeychainSecretStore.account(for: profileDirectory)),
            lockAfterMinutes: lockAfterMinutes)
    }

    /// How the system will ask (the unlock button's label).
    public var unlockMethod: VaultUnlockMethod { secrets.unlockMethod }

    private var lockAfterSeconds: Double { max(0, lockAfterMinutes) * 60 }

    // MARK: Lock and unlock

    /// Asks the system for the secret (Face ID, Touch ID or the passcode; `reason` is shown in
    /// the prompt) and unlocks. A cancelled prompt leaves it locked without a problem.
    public func unlock(reason: String) async {
        guard state != .unlocked, !isUnlocking else { return }
        isUnlocking = true
        defer { isUnlocking = false }
        problem = nil
        do {
            if vault == nil && !secrets.hasSecret() {
                if vaultExists {
                    state = .lostSecret
                    log?("vault: the Keychain has no secret for the existing vault")
                    return
                }
                try secrets.createSecret()
                log?("vault: made a new secret")
            }
            var secret = try await secrets.readSecret(reason: reason)
            defer { secret.resetBytes(in: 0..<secret.count) }
            if let vault {
                try vault.unlock(secret: secret)
            } else if let profileDirectory {
                vault = try PasswordVault.open(
                    profileDir: profileDirectory.path, secret: secret, lockAfterSeconds: lockAfterSeconds)
            } else {
                vault = try PasswordVault.inMemory(secret: secret, lockAfterSeconds: lockAfterSeconds)
            }
            vault?.setRelatedDomains(groups: relatedDomains)
            state = .unlocked
            lastUse = Date()
            reload()
            scheduleIdleLock()
            log?("vault: unlocked, \(entries.count) entries")
        } catch let error as VaultSecretError {
            switch error {
            case .cancelled: break
            case .notFound: state = vaultExists ? .lostSecret : .locked
            case .passcodeNotSet: problem = .passcodeNotSet
            case .authenticationFailed: problem = .authenticationFailed
            case .keychain(let status): problem = .other("Keychain error \(status)")
            }
            log?("vault: unlock failed (\(error))")
        } catch {
            let found = Self.problem(error)
            problem = found
            log?("vault: unlock failed (\(found))")
        }
    }

    /// Locks now: the core wipes the key, the entries and the index key.
    public func lock() {
        idleTask?.cancel()
        idleTask = nil
        vault?.lock()
        entries = []
        items = []
        if state == .unlocked {
            state = .locked
            log?("vault: locked")
        }
        onLock?()
    }

    /// Whether the profile already has a vault file that is set up.
    public var vaultExists: Bool {
        guard let profileDirectory else { return vault != nil }
        return passwordsVaultExists(profileDir: profileDirectory.path)
    }

    /// Deletes a vault the Keychain's secret no longer opens, and its secret (the view asks
    /// first). Afterwards the next unlock starts a new, empty vault.
    public func deleteLostVault() {
        do {
            vault = nil
            entries = []
            if let profileDirectory {
                try deletePasswordsVault(profileDir: profileDirectory.path)
            }
            try secrets.deleteSecret()
            state = .locked
            problem = nil
            log?("vault: deleted the vault that could not be opened")
        } catch {
            problem = Self.problem(error)
        }
    }

    /// Checks the idle time now (the app calls it when it comes back to the foreground).
    public func lockIfIdle() {
        guard state == .unlocked else { return }
        if lockAfterSeconds > 0 && Date().timeIntervalSince(lastUse) >= lockAfterSeconds {
            lock()
        } else if vault?.lockIfIdle() == true {
            lock()
        }
    }

    /// Locks after `lockAfterMinutes` without use: one task that sleeps until the deadline.
    private func scheduleIdleLock() {
        idleTask?.cancel()
        idleTask = nil
        guard state == .unlocked, lockAfterSeconds > 0 else { return }
        let deadline = lastUse.addingTimeInterval(lockAfterSeconds)
        idleTask = Task { [weak self] in
            let wait = max(0, deadline.timeIntervalSinceNow)
            try? await Task.sleep(nanoseconds: UInt64(wait * 1_000_000_000))
            guard !Task.isCancelled, let self else { return }
            if Date().timeIntervalSince(self.lastUse) >= self.lockAfterSeconds {
                self.lock()
            } else {
                self.scheduleIdleLock()
            }
        }
    }

    func used() {
        lastUse = Date()
    }

    // MARK: Entries

    /// Reads the list again (after a change or a new query).
    public func reload() {
        guard state == .unlocked, let vault else {
            entries = []
            return
        }
        do {
            entries = try vault.search(query: query).map(Self.entry)
            if let kind = selectedKind.coreKind {
                items = try vault.items(kind: kind, query: query).map(Self.item)
            } else {
                items = []
            }
            used()
        } catch {
            handle(error)
        }
    }

    /// The password and notes of one entry, for showing or copying.
    public func reveal(_ entry: PasswordEntry) -> PasswordSecret? {
        guard let vault else { return nil }
        do {
            let record = try vault.reveal(id: entry.id)
            used()
            return PasswordSecret(password: record.password, notes: record.notes)
        } catch {
            handle(error)
            return nil
        }
    }

    /// Saves a new login; returns its id (nil when it failed, `problem` says why).
    @discardableResult
    public func add(_ draft: PasswordDraft) -> String? {
        guard let vault else { return nil }
        do {
            let id = try vault.add(input: Self.input(draft))
            problem = nil
            reload()
            return id
        } catch {
            handle(error)
            return nil
        }
    }

    /// Saves `draft` over `entry`; whether it worked.
    @discardableResult
    public func update(_ entry: PasswordEntry, with draft: PasswordDraft) -> Bool {
        guard let vault else { return false }
        do {
            try vault.update(id: entry.id, input: Self.input(draft))
            problem = nil
            reload()
            return true
        } catch {
            handle(error)
            return false
        }
    }

    public func delete(_ entry: PasswordEntry) {
        guard let vault else { return }
        do {
            try vault.delete(id: entry.id)
            reload()
        } catch {
            handle(error)
        }
    }

    /// Adds the entries of a desktop Axion export (made with that vault's master password);
    /// returns how many were added (nil when it failed).
    public func importExport(_ data: Data, password: String) -> Int? {
        guard let vault else { return nil }
        do {
            let added = try vault.importExport(bytes: data, password: password)
            problem = nil
            reload()
            return Int(added)
        } catch {
            handle(error)
            return nil
        }
    }

    /// Adds the logins of another browser's or manager's CSV export; how many were added.
    public func importCSV(_ text: String) -> Int? {
        guard let vault else { return nil }
        do {
            let added = try vault.importCsv(text: text)
            problem = nil
            reload()
            return Int(added)
        } catch {
            handle(error)
            return nil
        }
    }

    /// A strong random password (the desktop's generator, `passwords.generator_*`).
    public func generatePassword() -> String {
        AxionFFI.generatePassword(length: UInt32(clamping: max(8, generatorLength)), symbols: generatorSymbols)
    }

    func handle(_ error: Error) {
        if let failure = error as? PasswordsError, failure == .Locked {
            // The core's idle lock came first.
            lock()
            return
        }
        problem = Self.problem(error)
    }

    static func problem(_ error: Error) -> VaultProblem {
        guard let error = error as? PasswordsError else { return .other(String(describing: error)) }
        switch error {
        case .Locked: return .other("locked")
        case .WrongSecret: return .wrongSecret
        case .NeedsPassword: return .needsPassword
        case .WrongExportPassword: return .wrongExportPassword
        case .NotAnExport: return .notAnExport
        case .NoSuchEntry: return .other("no such entry")
        case .InvalidInput: return .emptySite
        case .EmptyItem: return .emptyItem
        case .Storage(let message): return .other(message)
        }
    }

    private static func input(_ draft: PasswordDraft) -> PasswordInput {
        PasswordInput(site: draft.site, username: draft.username, password: draft.password, notes: draft.notes)
    }

    static func entry(_ record: PasswordEntryRecord) -> PasswordEntry {
        PasswordEntry(
            id: record.id, site: record.site, host: record.host, username: record.username,
            created: Date(timeIntervalSince1970: TimeInterval(record.created)),
            updated: Date(timeIntervalSince1970: TimeInterval(record.updated)))
    }
}
