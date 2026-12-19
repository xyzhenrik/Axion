import AxionKit
import Foundation
import Observation

/// What the controller reads and writes of the configuration (`sync.*`), so it is tested
/// without a settings file.
public struct SyncConfigAccess {
    public var enabled: @MainActor () -> Bool
    public var folder: @MainActor () -> String
    public var intervalSeconds: @MainActor () -> Double
    public var setFolder: @MainActor (String) -> Void
    public var setEnabled: @MainActor (Bool) -> Void

    public init(
        enabled: @escaping @MainActor () -> Bool, folder: @escaping @MainActor () -> String,
        intervalSeconds: @escaping @MainActor () -> Double, setFolder: @escaping @MainActor (String) -> Void,
        setEnabled: @escaping @MainActor (Bool) -> Void
    ) {
        self.enabled = enabled
        self.folder = folder
        self.intervalSeconds = intervalSeconds
        self.setFolder = setFolder
        self.setEnabled = setEnabled
    }
}

/// Settings › Account › Sync: the folder and the passphrase, the rounds (every
/// `sync.interval_seconds`, and "Sync Now") and the status line. A round runs off the main
/// thread; what it brought in (library lists, settings) is announced through the callbacks.
@MainActor
@Observable
public final class SyncController {
    public private(set) var status: SyncStatus = .notSetUp
    /// A round is running.
    public private(set) var isRunning = false
    /// The passphrase for this run is set (it is never saved: asked again at each launch).
    public private(set) var hasPassphrase = false

    @ObservationIgnored private let backend: any SyncBackend
    @ObservationIgnored private let config: SyncConfigAccess
    @ObservationIgnored private let now: @MainActor () -> Date
    @ObservationIgnored private let onStored: @MainActor () -> Void
    @ObservationIgnored private let onSettingsChanged: @MainActor () -> Void
    @ObservationIgnored private var lastStart: Date?
    @ObservationIgnored private var schedule: Task<Void, Never>?
    @ObservationIgnored private var round: Task<Void, Never>?

    /// `onStored` runs after a round wrote bookmarks, history or site settings; `onSettingsChanged`
    /// after one wrote settings to `config.toml` (the settings model reads the file again).
    public init(
        backend: any SyncBackend, config: SyncConfigAccess, now: @escaping @MainActor () -> Date,
        onStored: @escaping @MainActor () -> Void, onSettingsChanged: @escaping @MainActor () -> Void
    ) {
        self.backend = backend
        self.config = config
        self.now = now
        self.onStored = onStored
        self.onSettingsChanged = onSettingsChanged
        hasPassphrase = backend.hasPassphrase
        refreshIdleStatus()
    }

    /// Sync has a folder and is on.
    public var isSetUp: Bool { config.enabled() && !config.folder().isEmpty }

    /// The folder's path ("" when none).
    public var folder: String { config.folder() }

    /// The first passphrase of a new device is typed twice.
    public var asksTwice: Bool { backend.isFirstTime }

    /// A folder was chosen: sync turns on; the round starts once the passphrase is there.
    public func chooseFolder(_ path: String) {
        config.setFolder(path)
        config.setEnabled(true)
        refreshIdleStatus()
        if hasPassphrase { startRound(force: false) }
    }

    /// The passphrase was typed: it is kept in memory and a round starts at once. Returns the
    /// core's reason when it refuses it (an empty one).
    @discardableResult
    public func submitPassphrase(_ text: String) -> String? {
        do {
            try backend.setPassphrase(text)
        } catch {
            return error.localizedDescription
        }
        hasPassphrase = true
        config.setEnabled(true)
        startRound(force: true)
        return nil
    }

    /// "Sync Now".
    public func syncNow() {
        startRound(force: true)
    }

    /// "Stop Syncing": forgets the passphrase and this device's state, turns sync off and clears
    /// the folder (the files in it stay for the other devices).
    public func stop() {
        schedule?.cancel()
        schedule = nil
        backend.stop()
        hasPassphrase = false
        config.setEnabled(false)
        config.setFolder("")
        lastStart = nil
        status = .notSetUp
    }

    /// Starts a round when one is due (the app calls this every few seconds while it runs).
    public func tick() {
        let due = SyncSchedule.isDue(
            enabled: config.enabled(), folder: config.folder(), hasPassphrase: hasPassphrase, running: isRunning,
            lastStart: lastStart, now: now(), interval: config.intervalSeconds())
        if due { startRound(force: false) }
    }

    /// Calls `tick()` every `seconds` until `stopScheduling()`.
    public func startScheduling(every seconds: Double = 5) {
        schedule?.cancel()
        schedule = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(seconds))
                guard let self else { return }
                self.tick()
            }
        }
    }

    public func stopScheduling() {
        schedule?.cancel()
        schedule = nil
    }

    /// Waits for the round that is running (none: returns at once).
    public func finishRound() async {
        await round?.value
    }

    private func refreshIdleStatus() {
        guard !isRunning else { return }
        if !isSetUp {
            status = .notSetUp
        } else if !hasPassphrase {
            status = .needsPassphrase
        } else if case .notSetUp = status {
            status = .waiting
        } else if case .needsPassphrase = status {
            status = .waiting
        }
    }

    private func startRound(force: Bool) {
        guard isSetUp, hasPassphrase, !isRunning else {
            refreshIdleStatus()
            return
        }
        isRunning = true
        status = .syncing
        lastStart = now()
        let backend = self.backend
        round = Task { @MainActor [weak self] in
            let result = await Task.detached(priority: .utility) { () -> SyncRoundResult in
                backend.syncNow(force: force)
            }.value
            self?.finish(result)
        }
    }

    private func finish(_ result: SyncRoundResult) {
        isRunning = false
        status = SyncStatus.after(result)
        if result.kind == .wrongPassphrase {
            // Ask again: the passphrase field shows with the status.
            hasPassphrase = false
        }
        if result.stored > 0 { onStored() }
        if result.settingsApplied > 0 { onSettingsChanged() }
    }
}
