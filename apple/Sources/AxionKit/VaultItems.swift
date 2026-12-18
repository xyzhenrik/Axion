import AxionFFI
import Foundation

/// The kinds of things the password vault holds (the desktop's Passwords panel has the same
/// four sections).
public enum VaultKind: String, CaseIterable, Identifiable, Hashable, Sendable {
    case login
    case card
    case address
    case note

    public var id: String { rawValue }

    /// The core's kind; nil for logins (they have their own list, `VaultStore.entries`).
    var coreKind: VaultItemKind? {
        switch self {
        case .login: nil
        case .card: .card
        case .address: .address
        case .note: .note
        }
    }
}

/// A card, address or secure note as a list shows it: a title and a second line that is never a
/// secret (a card shows its last four digits only).
public struct VaultItem: Identifiable, Hashable, Sendable {
    public let id: String
    public let kind: VaultKind
    public let title: String
    public let subtitle: String
    public let created: Date
    public let updated: Date

    public init(id: String, kind: VaultKind, title: String, subtitle: String, created: Date, updated: Date) {
        self.id = id
        self.kind = kind
        self.title = title
        self.subtitle = subtitle
        self.created = created
        self.updated = updated
    }
}

/// A payment card to add or to save over a card. Its description hides the number and code.
public struct CardDraft: Equatable, Sendable, CustomStringConvertible, CustomDebugStringConvertible,
    CustomReflectable
{
    public var label: String
    public var cardholder: String
    public var number: String
    /// "MM/YY".
    public var expiry: String
    /// The security code.
    public var cvc: String

    public init(label: String = "", cardholder: String = "", number: String = "", expiry: String = "", cvc: String = "") {
        self.label = label
        self.cardholder = cardholder
        self.number = number
        self.expiry = expiry
        self.cvc = cvc
    }

    public var description: String { "CardDraft(label: \(label), <hidden>)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

/// A postal address with contact details.
public struct AddressDraft: Equatable, Sendable {
    public var name: String
    public var street: String
    public var city: String
    public var zip: String
    public var country: String
    public var email: String
    public var phone: String

    public init(
        name: String = "", street: String = "", city: String = "", zip: String = "", country: String = "",
        email: String = "", phone: String = ""
    ) {
        self.name = name
        self.street = street
        self.city = city
        self.zip = zip
        self.country = country
        self.email = email
        self.phone = phone
    }
}

/// A secure note. Its description hides the text.
public struct NoteDraft: Equatable, Sendable, CustomStringConvertible, CustomDebugStringConvertible,
    CustomReflectable
{
    public var title: String
    public var text: String

    public init(title: String = "", text: String = "") {
        self.title = title
        self.text = text
    }

    public var description: String { "NoteDraft(title: \(title), <hidden>)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

/// What the password check found for one login (never the password).
public struct PasswordIssue: Equatable, Hashable, Sendable {
    public let id: String
    /// Too short, or too simple for its length.
    public let isWeak: Bool
    /// Another site's login uses the same password.
    public let isReused: Bool
    /// One of the passwords attackers try first.
    public let isCommon: Bool
    /// Logins that share a reused password share this number; nil when not reused.
    public let reuseGroup: Int?

    public init(id: String, isWeak: Bool, isReused: Bool, isCommon: Bool, reuseGroup: Int?) {
        self.id = id
        self.isWeak = isWeak
        self.isReused = isReused
        self.isCommon = isCommon
        self.reuseGroup = reuseGroup
    }
}

/// The password check of the whole vault (Passwords › Security), grouped for the screen:
/// reused passwords by the logins that share one, weak and commonly used ones as lists. All of
/// it is computed on the device; nothing is looked up online.
public struct PasswordCheckReport: Equatable, Sendable {
    /// Login ids that share a password, one group per password (largest group first, ties by
    /// the smallest id, so the order is stable); each group has at least two logins.
    public let reusedGroups: [[String]]
    /// Login ids with a weak password, by id.
    public let weakIDs: [String]
    /// Login ids whose password is among the most used ones, by id.
    public let commonIDs: [String]
    /// How many logins have at least one problem.
    public let affected: Int

    public init(issues: [PasswordIssue]) {
        var groups: [Int: [String]] = [:]
        for issue in issues where issue.isReused {
            if let group = issue.reuseGroup { groups[group, default: []].append(issue.id) }
        }
        reusedGroups =
            groups.values
            .map { $0.sorted() }
            .filter { $0.count >= 2 }
            .sorted { ($0.count, $1[0]) > ($1.count, $0[0]) }
        weakIDs = issues.filter(\.isWeak).map(\.id).sorted()
        commonIDs = issues.filter(\.isCommon).map(\.id).sorted()
        affected = Set(issues.filter { $0.isWeak || $0.isReused || $0.isCommon }.map(\.id)).count
    }

    /// Nothing to fix.
    public var isClean: Bool { affected == 0 }

    /// Every login id the report names.
    public var ids: Set<String> {
        Set(reusedGroups.flatMap { $0 } + weakIDs + commonIDs)
    }
}

/// `passwords.related_domains` as the vault takes it.
public enum RelatedDomains {
    /// The groups of a settings value (a list of lists of domains); nil when it is no such list.
    public static func groups(from value: SchemaValue?) -> [[String]]? {
        guard case .list(let groups)? = value else { return nil }
        return groups.compactMap { group in
            guard case .list(let members) = group else { return nil }
            return members.compactMap(\.stringValue)
        }
    }
}

extension VaultStore {
    static func item(_ record: VaultItemRecord) -> VaultItem {
        let kind: VaultKind
        switch record.kind {
        case .login: kind = .login
        case .card: kind = .card
        case .address: kind = .address
        case .note: kind = .note
        }
        return VaultItem(
            id: record.id, kind: kind, title: record.title, subtitle: record.subtitle,
            created: Date(timeIntervalSince1970: TimeInterval(record.created)),
            updated: Date(timeIntervalSince1970: TimeInterval(record.updated)))
    }

    /// How many logins, cards, addresses and notes there are.
    public func counts() -> [VaultKind: Int] {
        guard let vault else { return [:] }
        do {
            let counts = try vault.itemCounts()
            used()
            var result: [VaultKind: Int] = [:]
            for (kind, count) in zip(VaultKind.allCases, counts) { result[kind] = Int(count) }
            return result
        } catch {
            handle(error)
            return [:]
        }
    }

    // MARK: Cards

    /// A card's every field. Asks the user again first (Face ID, Touch ID or the passcode) while
    /// `cardsAskEveryTime` is on, like the desktop asks for the account password before a card's
    /// number goes anywhere. nil when the user cancelled or it failed (`problem` says why).
    public func revealCard(_ item: VaultItem, reason: String) async -> CardDraft? {
        guard let vault else { return nil }
        if cardsAskEveryTime {
            let confirmed = await confirmUser(reason: reason)
            if !confirmed { return nil }
        }
        do {
            let card = try vault.revealCard(id: item.id)
            used()
            return CardDraft(
                label: card.label, cardholder: card.cardholder, number: card.number, expiry: card.expiry,
                cvc: card.cvc)
        } catch {
            handle(error)
            return nil
        }
    }

    /// Asks the system for the user again (Face ID, Touch ID or the passcode), without changing
    /// the lock. False when the user cancelled or it failed (`problem` says why, except for a
    /// cancel).
    public func confirmUser(reason: String) async -> Bool {
        do {
            var secret = try await secrets.readSecret(reason: reason)
            secret.resetBytes(in: 0..<secret.count)
            return true
        } catch let error as VaultSecretError {
            if error != .cancelled { problem = .authenticationFailed }
            return false
        } catch {
            problem = .authenticationFailed
            return false
        }
    }

    @discardableResult
    public func addCard(_ draft: CardDraft) -> String? {
        change { vault in try vault.addCard(card: Self.fields(draft)) }
    }

    @discardableResult
    public func updateCard(_ item: VaultItem, with draft: CardDraft) -> Bool {
        change { vault in try vault.updateCard(id: item.id, card: Self.fields(draft)) } != nil
    }

    // MARK: Addresses

    public func revealAddress(_ item: VaultItem) -> AddressDraft? {
        guard let vault else { return nil }
        do {
            let a = try vault.revealAddress(id: item.id)
            used()
            return AddressDraft(
                name: a.name, street: a.street, city: a.city, zip: a.zip, country: a.country, email: a.email,
                phone: a.phone)
        } catch {
            handle(error)
            return nil
        }
    }

    @discardableResult
    public func addAddress(_ draft: AddressDraft) -> String? {
        change { vault in try vault.addAddress(address: Self.fields(draft)) }
    }

    @discardableResult
    public func updateAddress(_ item: VaultItem, with draft: AddressDraft) -> Bool {
        change { vault in try vault.updateAddress(id: item.id, address: Self.fields(draft)) } != nil
    }

    // MARK: Secure notes

    public func revealNote(_ item: VaultItem) -> NoteDraft? {
        guard let vault else { return nil }
        do {
            let n = try vault.revealNote(id: item.id)
            used()
            return NoteDraft(title: n.title, text: n.text)
        } catch {
            handle(error)
            return nil
        }
    }

    @discardableResult
    public func addNote(_ draft: NoteDraft) -> String? {
        change { vault in try vault.addNote(note: NoteFields(title: draft.title, text: draft.text)) }
    }

    @discardableResult
    public func updateNote(_ item: VaultItem, with draft: NoteDraft) -> Bool {
        change { vault in
            try vault.updateNote(id: item.id, note: NoteFields(title: draft.title, text: draft.text))
        } != nil
    }

    public func delete(_ item: VaultItem) {
        _ = change { vault in try vault.deleteItem(id: item.id) }
    }

    /// Runs a changing call; reloads the lists when it worked. The result is nil when it failed
    /// (`problem` says why); a call without a result gives `()`.
    private func change<T>(_ body: (PasswordVault) throws -> T) -> T? {
        guard let vault else { return nil }
        do {
            let result = try body(vault)
            problem = nil
            reload()
            return result
        } catch {
            handle(error)
            return nil
        }
    }

    private static func fields(_ d: CardDraft) -> CardFields {
        CardFields(label: d.label, cardholder: d.cardholder, number: d.number, expiry: d.expiry, cvc: d.cvc)
    }

    private static func fields(_ d: AddressDraft) -> AddressFields {
        AddressFields(
            name: d.name, street: d.street, city: d.city, zip: d.zip, country: d.country, email: d.email,
            phone: d.phone)
    }

    // MARK: Password check

    /// Weak, reused and commonly used passwords (`passwords.weak_length` / `strong_length`),
    /// computed on the device. nil while locked.
    public func passwordCheck() -> PasswordCheckReport? {
        guard let vault else { return nil }
        do {
            let found = try vault.securityIssues(
                weakLength: UInt32(clamping: max(1, weakLength)), strongLength: UInt32(clamping: max(1, strongLength)))
            used()
            return PasswordCheckReport(
                issues: found.map {
                    PasswordIssue(
                        id: $0.id, isWeak: $0.weak, isReused: $0.reused, isCommon: $0.common,
                        reuseGroup: $0.reuseGroup.map { Int($0) })
                })
        } catch {
            handle(error)
            return nil
        }
    }

    // MARK: Export

    /// Everything in the vault, encrypted with `password` in the desktop's export format (the
    /// desktop restores it with "Add from an export"). There is no plain-text export, on
    /// purpose. nil when it failed (`problem` says why).
    public func exportEncrypted(password: String) -> Data? {
        guard let vault else { return nil }
        guard !password.isEmpty else {
            problem = .exportPasswordEmpty
            return nil
        }
        do {
            let data = try vault.exportEncrypted(password: password)
            used()
            problem = nil
            return data
        } catch {
            handle(error)
            return nil
        }
    }
}
