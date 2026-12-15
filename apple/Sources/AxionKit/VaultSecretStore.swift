import Foundation
import LocalAuthentication
import Security

/// How the system lets the user unlock the passwords on this device (for the button's label).
public enum VaultUnlockMethod: Equatable, Sendable {
    case faceID
    case touchID
    case opticID
    /// No biometrics enrolled: the device passcode (iOS) or the account password (macOS).
    case passcode
    /// No passcode is set: the Keychain item cannot be protected, so the passwords stay off.
    case unavailable
}

/// Why reading or making the vault secret failed.
public enum VaultSecretError: Error, Equatable, Sendable {
    /// The user cancelled the Face ID / Touch ID / passcode prompt (nothing to report).
    case cancelled
    /// There is no secret (first use, or the Keychain item was removed).
    case notFound
    /// The device has no passcode, so the system offers no protected Keychain item.
    case passcodeNotSet
    /// Biometrics and the passcode both failed, or the system refused.
    case authenticationFailed
    /// Another Keychain error (OSStatus), never with secret data.
    case keychain(Int32)
}

/// Where the vault's 256-bit secret lives. The real one is the Keychain
/// (`KeychainSecretStore`); tests and the CI's `--vault-test-mode` use `MemorySecretStore`.
public protocol VaultSecretStore: AnyObject {
    /// Whether a secret exists (never asks the user).
    func hasSecret() -> Bool
    /// Makes a new random secret and stores it (replacing one that is there). Does not return
    /// it: reading always goes through `readSecret`, i.e. through the user.
    func createSecret() throws
    /// The secret, after the system asked the user (Face ID, Touch ID or the passcode;
    /// `reason` is shown in the prompt).
    func readSecret(reason: String) async throws -> Data
    /// Removes the secret (only after the user confirmed deleting a vault it no longer opens).
    func deleteSecret() throws
    /// How the user will be asked.
    var unlockMethod: VaultUnlockMethod { get }
}

/// The vault secret in the Keychain: a generic password item protected by `SecAccessControl`
/// with `.userPresence` (biometrics, else the device passcode, decided by the system) and
/// `kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly` (never synced to iCloud, never in a
/// backup that restores to another device, gone when the passcode is removed). It is read
/// through an `LAContext` with `.deviceOwnerAuthentication`, so the system shows its own
/// Face ID / Touch ID / passcode prompt.
///
/// macOS: the data protection keychain needs a signed app with a keychain entitlement. An
/// unsigned or ad-hoc signed build (CI, `swift run`) gets `errSecMissingEntitlement`; there
/// the item goes into the login keychain without an access control, and reading asks
/// `LAContext.evaluatePolicy` first (the prompt is the same, but the item itself is not bound
/// to it). Signed builds always use the protected item.
public final class KeychainSecretStore: VaultSecretStore, @unchecked Sendable {
    /// The Keychain service of the vault secrets.
    public static let service = "org.axionbrowser.Axion.vault"
    let account: String
    /// macOS without the keychain entitlement (see the type's docs). Decided on first use.
    private var legacyKeychain: Bool?

    /// `account` names the profile (one secret per profile).
    public init(account: String) {
        self.account = account
    }

    /// The account name for a profile directory: on iOS only its folder name (the app
    /// container's path changes with updates), on macOS the whole path.
    public static func account(for profileDirectory: URL) -> String {
        #if os(iOS)
            return "vault:" + profileDirectory.lastPathComponent
        #else
            return "vault:" + profileDirectory.standardizedFileURL.path
        #endif
    }

    private func query(legacy: Bool) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Self.service,
            kSecAttrAccount as String: account,
        ]
        #if os(macOS)
            if !legacy { query[kSecUseDataProtectionKeychain as String] = true }
        #endif
        return query
    }

    /// Whether the protected (data protection) keychain is usable. Always on iOS.
    private func usesLegacyKeychain() -> Bool {
        #if os(macOS)
            if let legacyKeychain { return legacyKeychain }
            var probe = query(legacy: false)
            probe[kSecReturnAttributes as String] = true
            probe[kSecMatchLimit as String] = kSecMatchLimitOne
            let context = LAContext()
            context.interactionNotAllowed = true
            probe[kSecUseAuthenticationContext as String] = context
            var item: CFTypeRef?
            let legacy = SecItemCopyMatching(probe as CFDictionary, &item) == errSecMissingEntitlement
            legacyKeychain = legacy
            return legacy
        #else
            return false
        #endif
    }

    public func hasSecret() -> Bool {
        var probe = query(legacy: usesLegacyKeychain())
        probe[kSecReturnAttributes as String] = true
        probe[kSecMatchLimit as String] = kSecMatchLimitOne
        let context = LAContext()
        context.interactionNotAllowed = true
        probe[kSecUseAuthenticationContext as String] = context
        var item: CFTypeRef?
        let status = SecItemCopyMatching(probe as CFDictionary, &item)
        return status == errSecSuccess || status == errSecInteractionNotAllowed
    }

    public func createSecret() throws {
        guard unlockMethod != .unavailable else { throw VaultSecretError.passcodeNotSet }
        var bytes = [UInt8](repeating: 0, count: 32)
        defer { for index in bytes.indices { bytes[index] = 0 } }
        let random = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        guard random == errSecSuccess else { throw VaultSecretError.keychain(random) }
        var data = Data(bytes)
        defer { data.resetBytes(in: 0..<data.count) }

        let legacy = usesLegacyKeychain()
        SecItemDelete(query(legacy: legacy) as CFDictionary)
        var add = query(legacy: legacy)
        add[kSecValueData as String] = data
        if legacy {
            add[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        } else {
            var error: Unmanaged<CFError>?
            guard
                let access = SecAccessControlCreateWithFlags(
                    nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, .userPresence, &error)
            else {
                throw VaultSecretError.keychain(errSecParam)
            }
            add[kSecAttrAccessControl as String] = access
        }
        let status = SecItemAdd(add as CFDictionary, nil)
        guard status == errSecSuccess else {
            // No passcode: the system refuses a passcode-bound item.
            if status == errSecNotAvailable || status == errSecDecode { throw VaultSecretError.passcodeNotSet }
            throw VaultSecretError.keychain(status)
        }
    }

    public func readSecret(reason: String) async throws -> Data {
        let legacy = usesLegacyKeychain()
        let context = LAContext()
        context.localizedReason = reason
        if legacy {
            // The item has no access control here: the prompt comes first.
            do {
                _ = try await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)
            } catch {
                throw Self.secretError(error)
            }
        }
        var read = query(legacy: legacy)
        read[kSecReturnData as String] = true
        read[kSecMatchLimit as String] = kSecMatchLimitOne
        read[kSecUseAuthenticationContext as String] = context
        let request = read
        // SecItemCopyMatching blocks while the system asks the user: never on the main thread.
        let (status, data): (OSStatus, Data?) = await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                var item: CFTypeRef?
                let status = SecItemCopyMatching(request as CFDictionary, &item)
                continuation.resume(returning: (status, item as? Data))
            }
        }
        switch status {
        case errSecSuccess:
            guard let data else { throw VaultSecretError.keychain(errSecDecode) }
            return data
        case errSecItemNotFound: throw VaultSecretError.notFound
        case errSecUserCanceled: throw VaultSecretError.cancelled
        case errSecAuthFailed: throw VaultSecretError.authenticationFailed
        default: throw VaultSecretError.keychain(status)
        }
    }

    public func deleteSecret() throws {
        let status = SecItemDelete(query(legacy: usesLegacyKeychain()) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw VaultSecretError.keychain(status)
        }
    }

    public var unlockMethod: VaultUnlockMethod {
        let context = LAContext()
        var error: NSError?
        if context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &error) {
            switch context.biometryType {
            case .faceID: return .faceID
            case .touchID: return .touchID
            case .opticID: return .opticID
            default: return .passcode
            }
        }
        error = nil
        if context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) { return .passcode }
        if let code = error?.code, code == LAError.passcodeNotSet.rawValue { return .unavailable }
        return .passcode
    }

    private static func secretError(_ error: Error) -> VaultSecretError {
        guard let laError = error as? LAError else { return .authenticationFailed }
        switch laError.code {
        case .userCancel, .appCancel, .systemCancel, .userFallback: return .cancelled
        case .passcodeNotSet: return .passcodeNotSet
        default: return .authenticationFailed
        }
    }
}

/// A vault secret in memory: unit tests, and the CI's `--vault-test-mode` (debug builds only),
/// where the runner has no biometrics or passcode. `refusesNextRead` simulates a cancelled
/// prompt.
public final class MemorySecretStore: VaultSecretStore, @unchecked Sendable {
    private var secret: Data?
    public var refusesNextRead = false
    /// How many times the "user" was asked (tests).
    public private(set) var reads = 0

    public init() {}

    public func hasSecret() -> Bool { secret != nil }

    public func createSecret() throws {
        var bytes = [UInt8](repeating: 0, count: 32)
        let status = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        guard status == errSecSuccess else { throw VaultSecretError.keychain(status) }
        secret = Data(bytes)
    }

    public func readSecret(reason: String) async throws -> Data {
        reads += 1
        if refusesNextRead {
            refusesNextRead = false
            throw VaultSecretError.cancelled
        }
        guard let secret else { throw VaultSecretError.notFound }
        return secret
    }

    public func deleteSecret() throws {
        secret = nil
    }

    public var unlockMethod: VaultUnlockMethod { .passcode }
}
