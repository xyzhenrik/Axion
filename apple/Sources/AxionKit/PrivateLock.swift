import Foundation
import LocalAuthentication
import Observation

/// The app's state as far as the private-tab lock cares (SwiftUI's `ScenePhase`, without the
/// dependency on SwiftUI).
public enum AppPhase: Equatable, Sendable {
    case active
    /// Visible but not in use: the app switcher's snapshot is taken here.
    case inactive
    case background
}

/// What `privacy.lock_private_with_device` and `privacy.lock_private_after_minutes` say.
public struct PrivateLockSettings: Equatable, Sendable {
    public var enabled: Bool
    public var afterMinutes: Int

    public init(enabled: Bool = false, afterMinutes: Int = 0) {
        self.enabled = enabled
        self.afterMinutes = max(afterMinutes, 0)
    }
}

/// The lock's rules, without any UI or clock of its own (`PrivateLock` wraps it).
///
/// - Entering the private tab set always locks it (the tab switcher, a new private tab).
/// - Leaving the foreground starts the clock; coming back locks when the app was away for at
///   least `afterMinutes` (0: always).
/// - While the app is not active the private content is covered (the app switcher's snapshot).
public struct PrivateLockState: Equatable, Sendable {
    /// Private content may be shown (the user authenticated since the last lock).
    public private(set) var isUnlocked = false
    public private(set) var phase = AppPhase.active
    /// When the app left the foreground (nil while it is active, or inactive only).
    public private(set) var backgroundedAt: Date?

    public init() {}

    /// The user entered the private set: locked until they authenticate.
    public mutating func enterPrivateSet() {
        isUnlocked = false
    }

    public mutating func unlock() {
        isUnlocked = true
    }

    public mutating func lock() {
        isUnlocked = false
    }

    /// The app's phase changed (`now` is injected so tests need no clock).
    public mutating func phaseChanged(to new: AppPhase, now: Date, settings: PrivateLockSettings) {
        switch new {
        case .background:
            if backgroundedAt == nil { backgroundedAt = now }
        case .active:
            if let left = backgroundedAt {
                let away = now.timeIntervalSince(left)
                if away >= Double(settings.afterMinutes) * 60 { isUnlocked = false }
            }
            backgroundedAt = nil
        case .inactive:
            break
        }
        phase = new
    }

    /// Whether the private tabs (and their cards) are hidden behind the lock screen: locked,
    /// or the app is not active (so its snapshot shows nothing).
    public func isCovering(settings: PrivateLockSettings) -> Bool {
        guard settings.enabled else { return false }
        return !isUnlocked || phase != .active
    }

    /// Whether the lock screen offers the Unlock button (the app is in front and still locked).
    public func offersUnlock(settings: PrivateLockSettings) -> Bool {
        settings.enabled && !isUnlocked && phase == .active
    }
}

/// The result of asking the device owner to authenticate.
public enum DeviceAuthResult: Equatable, Sendable {
    case success
    /// The user cancelled or failed the prompt.
    case failed
    /// The device has no passcode, so nothing can protect the private tabs.
    case unavailable
}

/// Asks the device owner to prove who they are.
public protocol DeviceAuthenticator: Sendable {
    func authenticate(reason: String) async -> DeviceAuthResult
}

/// Face ID, Touch ID or Optic ID, with the device passcode (the account password on the Mac) as
/// the fallback: the same policy as the password vault's prompt.
public struct LocalDeviceAuthenticator: DeviceAuthenticator {
    public init() {}

    public func authenticate(reason: String) async -> DeviceAuthResult {
        let context = LAContext()
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else {
            return .unavailable
        }
        do {
            let ok = try await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)
            return ok ? .success : .failed
        } catch {
            return .failed
        }
    }

    /// How the user will be asked, for the settings label and the Unlock button.
    public static var method: VaultUnlockMethod { KeychainSecretStore(account: "").unlockMethod }
}

/// A scripted authenticator for tests.
public final class ScriptedAuthenticator: DeviceAuthenticator, @unchecked Sendable {
    public var result: DeviceAuthResult
    public private(set) var asked = 0

    public init(result: DeviceAuthResult) {
        self.result = result
    }

    public func authenticate(reason: String) async -> DeviceAuthResult {
        asked += 1
        return result
    }
}

/// One window's private-tab lock: `PrivateLockState` plus the prompt. The window's views cover
/// the private tabs while `isCovering` is true.
@MainActor
@Observable
public final class PrivateLock {
    public private(set) var state = PrivateLockState()
    /// The settings now (read each time, so a change in Settings applies at once).
    @ObservationIgnored private let settingsProvider: @MainActor () -> PrivateLockSettings
    @ObservationIgnored private let authenticator: any DeviceAuthenticator
    @ObservationIgnored private let now: @MainActor () -> Date
    /// A prompt is on screen (a second Unlock tap does not stack another).
    public private(set) var isAuthenticating = false
    /// The last attempt could not run (the device has no passcode).
    public private(set) var unavailable = false

    public init(
        settings: @escaping @MainActor () -> PrivateLockSettings,
        authenticator: any DeviceAuthenticator = LocalDeviceAuthenticator(),
        now: @escaping @MainActor () -> Date = { Date() }
    ) {
        settingsProvider = settings
        self.authenticator = authenticator
        self.now = now
    }

    public var settings: PrivateLockSettings { settingsProvider() }

    /// Private tabs and their cards are hidden.
    public var isCovering: Bool { state.isCovering(settings: settings) }

    public var offersUnlock: Bool { state.offersUnlock(settings: settings) }

    public func enterPrivateSet() {
        state.enterPrivateSet()
        unavailable = false
    }

    public func phaseChanged(to phase: AppPhase) {
        state.phaseChanged(to: phase, now: now(), settings: settings)
    }

    /// Asks the device owner; unlocks on success.
    @discardableResult
    public func unlock(reason: String) async -> Bool {
        guard settings.enabled else { return true }
        guard !isAuthenticating else { return false }
        isAuthenticating = true
        defer { isAuthenticating = false }
        switch await authenticator.authenticate(reason: reason) {
        case .success:
            unavailable = false
            state.unlock()
            return true
        case .failed:
            unavailable = false
            return false
        case .unavailable:
            // Nothing can protect the tabs: stay locked and say why.
            unavailable = true
            return false
        }
    }
}
