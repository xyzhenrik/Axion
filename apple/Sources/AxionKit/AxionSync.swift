import AxionFFI
import Foundation

// Encrypted folder sync (the core's `axion-sync`, the same as the desktop browser's): plain Swift
// types for a round's result, the pure rules for scheduling and the status line, and the wrapper
// over the FFI. The Account pane is in AxionUI (`SyncController`, `SyncViews`).

/// How a sync round ended.
public enum SyncRoundKind: Sendable, Equatable {
    case ok
    /// Sync is off, or has no folder, or no passphrase was given yet.
    case notSetUp
    case wrongPassphrase
    case folderUnavailable
    /// Another round was running.
    case busy
    case failed
}

/// What one round did.
public struct SyncRoundResult: Equatable, Sendable {
    public var kind: SyncRoundKind
    /// The failure's text for `.failed`.
    public var message: String
    /// Bookmarks, history entries and site settings written to the database.
    public var stored: Int
    /// Settings, search engines and toolbar changes written to `config.toml`.
    public var settingsApplied: Int
    public var wrote: Bool
    /// Other devices' files that were read.
    public var files: Int
    /// Other devices' files that could not be used.
    public var unusable: Int
    public var at: Date

    public init(
        kind: SyncRoundKind, message: String = "", stored: Int = 0, settingsApplied: Int = 0, wrote: Bool = false,
        files: Int = 0, unusable: Int = 0, at: Date = Date()
    ) {
        self.kind = kind
        self.message = message
        self.stored = stored
        self.settingsApplied = settingsApplied
        self.wrote = wrote
        self.files = files
        self.unusable = unusable
        self.at = at
    }
}

/// What the Account pane shows about sync.
public enum SyncStatus: Equatable, Sendable {
    /// No folder chosen, or sync is off.
    case notSetUp
    /// A folder is set but the passphrase is not (it lives in memory only: asked at each launch).
    case needsPassphrase
    case waiting
    case syncing
    case synced(at: Date, unusable: Int)
    case wrongPassphrase
    case folderUnavailable
    case failed(String)

    /// The status after a round.
    public static func after(_ result: SyncRoundResult) -> SyncStatus {
        switch result.kind {
        case .ok: return .synced(at: result.at, unusable: result.unusable)
        case .notSetUp: return .needsPassphrase
        case .wrongPassphrase: return .wrongPassphrase
        case .folderUnavailable: return .folderUnavailable
        case .busy: return .syncing
        case .failed: return .failed(result.message)
        }
    }

    /// Whether the status is a trouble the user must act on.
    public var isProblem: Bool {
        switch self {
        case .wrongPassphrase, .folderUnavailable, .failed: return true
        case .synced(_, let unusable): return unusable > 0
        default: return false
        }
    }
}

/// The status line's words (pure; `t` translates a key).
public enum SyncStatusText {
    public static func line(_ status: SyncStatus, now: Date, t: (String) -> String) -> String {
        switch status {
        case .notSetUp: return ""
        case .needsPassphrase: return t("Enter the passphrase to start syncing")
        case .waiting: return t("Waiting to sync")
        case .syncing: return t("Syncing…")
        case .wrongPassphrase: return t("Wrong passphrase")
        case .folderUnavailable: return t("Folder not available")
        case .failed(let message): return t("Sync failed: {error}").replacingOccurrences(of: "{error}", with: message)
        case .synced(let at, let unusable):
            if unusable > 0 {
                let format = unusable == 1
                    ? t("{n} file in the folder could not be read") : t("{n} files in the folder could not be read")
                return format.replacingOccurrences(of: "{n}", with: String(unusable))
            }
            return lastSynced(seconds: now.timeIntervalSince(at), t: t)
        }
    }

    /// "Last synced just now", "3 minutes ago", "2 hours ago", "5 days ago" (the desktop's wording).
    public static func lastSynced(seconds: TimeInterval, t: (String) -> String) -> String {
        let s = Int(max(seconds, 0))
        let n: Int
        let one: String
        let other: String
        switch s {
        case ..<45:
            return t("Last synced just now")
        case ..<(90 * 60):
            n = (s + 30) / 60
            one = "Last synced {n} minute ago"
            other = "Last synced {n} minutes ago"
        case ..<(36 * 3600):
            n = (s + 1800) / 3600
            one = "Last synced {n} hour ago"
            other = "Last synced {n} hours ago"
        default:
            n = (s + 43_200) / 86_400
            one = "Last synced {n} day ago"
            other = "Last synced {n} days ago"
        }
        let count = max(n, 1)
        return t(count == 1 ? one : other).replacingOccurrences(of: "{n}", with: String(count))
    }
}

/// When the next round starts (the app asks every few seconds).
public enum SyncSchedule {
    /// The least gap between two rounds, whatever `sync.interval_seconds` says.
    public static let minimumInterval: TimeInterval = 5

    /// A round is due when sync is on with a folder and a passphrase, none runs, and the interval
    /// has passed since the last start.
    public static func isDue(
        enabled: Bool, folder: String, hasPassphrase: Bool, running: Bool, lastStart: Date?, now: Date,
        interval: TimeInterval
    ) -> Bool {
        guard enabled, !folder.isEmpty, hasPassphrase, !running else { return false }
        guard let lastStart else { return true }
        return now.timeIntervalSince(lastStart) >= max(interval, minimumInterval)
    }
}

/// The passphrase fields' check (pure).
public enum SyncPassphraseCheck {
    /// Whether the two fields differ. `confirm` is asked for the first passphrase of a new device
    /// only (nil: one field); an empty confirmation is not a mismatch yet, the button just stays off.
    public static func mismatch(first: String, confirm: String?) -> Bool {
        guard !first.isEmpty, let confirm, !confirm.isEmpty else { return false }
        return first != confirm
    }

    /// Whether the passphrase can be submitted.
    public static func canSubmit(first: String, confirm: String?) -> Bool {
        guard !first.isEmpty else { return false }
        guard let confirm else { return true }
        return first == confirm
    }
}

/// What the sync controller needs from the core, so its logic is tested without it.
public protocol SyncBackend: Sendable {
    /// Whether a passphrase is set for this run.
    var hasPassphrase: Bool { get }
    /// This device never wrote its file: the first passphrase is asked twice.
    var isFirstTime: Bool { get }
    func setPassphrase(_ text: String) throws
    /// One round; blocks: not on the main thread.
    func syncNow(force: Bool) -> SyncRoundResult
    /// Forgets the passphrase and this device's state.
    func stop()
}

/// The real backend: the open profile's `SyncEngine`.
public final class ProfileSyncBackend: SyncBackend, @unchecked Sendable {
    private let engine: SyncEngine

    public init(profile: AxionProfile) {
        engine = SyncEngine(profile: profile.profile)
    }

    public var hasPassphrase: Bool { engine.hasPassphrase() }
    public var isFirstTime: Bool { engine.isFirstTime() }

    public func setPassphrase(_ text: String) throws {
        try core { try engine.setPassphrase(text: text) }
    }

    public func syncNow(force: Bool) -> SyncRoundResult {
        let report = engine.syncNow(force: force)
        return SyncRoundResult(
            kind: Self.kind(report.kind), message: report.message, stored: Int(report.stored),
            settingsApplied: Int(report.settingsApplied), wrote: report.wrote, files: Int(report.files),
            unusable: Int(report.unusable), at: Date(timeIntervalSince1970: TimeInterval(report.at)))
    }

    public func stop() {
        engine.stop()
    }

    private static func kind(_ kind: AxionFFI.SyncResultKind) -> SyncRoundKind {
        switch kind {
        case .ok: return .ok
        case .notSetUp: return .notSetUp
        case .wrongPassphrase: return .wrongPassphrase
        case .folderUnavailable: return .folderUnavailable
        case .busy: return .busy
        case .failed: return .failed
        }
    }
}
