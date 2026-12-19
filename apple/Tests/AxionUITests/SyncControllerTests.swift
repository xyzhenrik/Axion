import AxionKit
import AxionUI
import XCTest

/// A sync backend without the core: it answers rounds from a list and remembers the calls.
private final class FakeSyncBackend: SyncBackend, @unchecked Sendable {
    private let lock = NSLock()
    private var passphrase: String?
    private var answers: [SyncRoundResult]
    private var forces: [Bool] = []
    private var stopped = false
    let firstTime: Bool

    init(answers: [SyncRoundResult], firstTime: Bool = false) {
        self.answers = answers
        self.firstTime = firstTime
    }

    var hasPassphrase: Bool { lock.withLock { passphrase != nil } }
    var isFirstTime: Bool { firstTime }
    var forcedCalls: [Bool] { lock.withLock { forces } }
    var wasStopped: Bool { lock.withLock { stopped } }

    func setPassphrase(_ text: String) throws {
        if text.isEmpty { throw CoreError(message: "the passphrase is empty") }
        lock.withLock { passphrase = text }
    }

    func syncNow(force: Bool) -> SyncRoundResult {
        lock.withLock {
            forces.append(force)
            return answers.isEmpty ? SyncRoundResult(kind: .ok) : answers.removeFirst()
        }
    }

    func stop() {
        lock.withLock {
            passphrase = nil
            stopped = true
        }
    }
}

/// The configuration the controller reads and writes, in memory.
@MainActor
private final class FakeSyncConfig {
    var enabled = false
    var folder = ""
    var interval = 30.0

    var access: SyncConfigAccess {
        SyncConfigAccess(
            enabled: { self.enabled }, folder: { self.folder }, intervalSeconds: { self.interval },
            setFolder: { self.folder = $0 }, setEnabled: { self.enabled = $0 })
    }
}

@MainActor
private final class Calls {
    var stored = 0
    var settings = 0
    var clock = Date(timeIntervalSince1970: 1_800_000_000)
}

@MainActor
final class SyncControllerTests: XCTestCase {
    private func makeController(
        _ backend: FakeSyncBackend, config: FakeSyncConfig, calls: Calls
    ) -> SyncController {
        SyncController(
            backend: backend, config: config.access, now: { calls.clock },
            onStored: { calls.stored += 1 }, onSettingsChanged: { calls.settings += 1 })
    }

    func testAFolderWithoutAPassphraseWaitsForOne() {
        let config = FakeSyncConfig()
        let controller = makeController(FakeSyncBackend(answers: []), config: config, calls: Calls())
        XCTAssertEqual(controller.status, .notSetUp)
        controller.chooseFolder("/Users/me/iCloud/axion")
        XCTAssertEqual(config.folder, "/Users/me/iCloud/axion")
        XCTAssertTrue(config.enabled)
        XCTAssertEqual(controller.status, .needsPassphrase)
        XCTAssertFalse(controller.hasPassphrase)
        XCTAssertFalse(controller.isRunning)
    }

    func testThePassphraseStartsAForcedRoundThatReportsWhatCameIn() async {
        let config = FakeSyncConfig()
        let calls = Calls()
        let backend = FakeSyncBackend(
            answers: [SyncRoundResult(kind: .ok, stored: 3, settingsApplied: 2, wrote: true, files: 1, at: calls.clock)])
        let controller = makeController(backend, config: config, calls: calls)
        controller.chooseFolder("/sync")
        XCTAssertNil(controller.submitPassphrase("correct horse"))
        XCTAssertTrue(controller.hasPassphrase)
        XCTAssertTrue(controller.isRunning)
        XCTAssertEqual(controller.status, .syncing)
        await controller.finishRound()
        XCTAssertFalse(controller.isRunning)
        XCTAssertEqual(controller.status, .synced(at: calls.clock, unusable: 0))
        XCTAssertEqual(backend.forcedCalls, [true])
        XCTAssertEqual(calls.stored, 1)
        XCTAssertEqual(calls.settings, 1)
    }

    func testARoundThatBroughtNothingTellsNobody() async {
        let config = FakeSyncConfig()
        let calls = Calls()
        let controller = makeController(FakeSyncBackend(answers: []), config: config, calls: calls)
        controller.chooseFolder("/sync")
        controller.submitPassphrase("pw")
        await controller.finishRound()
        XCTAssertEqual(calls.stored, 0)
        XCTAssertEqual(calls.settings, 0)
    }

    func testAnEmptyPassphraseIsRefusedWithTheCoresReason() {
        let config = FakeSyncConfig()
        let controller = makeController(FakeSyncBackend(answers: []), config: config, calls: Calls())
        controller.chooseFolder("/sync")
        XCTAssertEqual(controller.submitPassphrase(""), "the passphrase is empty")
        XCTAssertFalse(controller.hasPassphrase)
        XCTAssertFalse(controller.isRunning)
    }

    func testAWrongPassphraseAsksAgainAndStopsTheRounds() async {
        let config = FakeSyncConfig()
        let calls = Calls()
        let backend = FakeSyncBackend(answers: [SyncRoundResult(kind: .wrongPassphrase)])
        let controller = makeController(backend, config: config, calls: calls)
        controller.chooseFolder("/sync")
        controller.submitPassphrase("nope")
        await controller.finishRound()
        XCTAssertEqual(controller.status, .wrongPassphrase)
        XCTAssertFalse(controller.hasPassphrase)
        // No round starts by itself while the passphrase is missing.
        calls.clock = calls.clock.addingTimeInterval(600)
        controller.tick()
        XCTAssertFalse(controller.isRunning)
        XCTAssertEqual(backend.forcedCalls.count, 1)
    }

    func testTheTickWaitsForTheInterval() async {
        let config = FakeSyncConfig()
        let calls = Calls()
        let backend = FakeSyncBackend(answers: [])
        let controller = makeController(backend, config: config, calls: calls)
        controller.chooseFolder("/sync")
        controller.submitPassphrase("pw")
        await controller.finishRound()
        calls.clock = calls.clock.addingTimeInterval(10)
        controller.tick()
        XCTAssertFalse(controller.isRunning, "inside the interval")
        calls.clock = calls.clock.addingTimeInterval(25)
        controller.tick()
        XCTAssertTrue(controller.isRunning)
        await controller.finishRound()
        // The scheduled round does not force the write.
        XCTAssertEqual(backend.forcedCalls, [true, false])
    }

    func testStoppingForgetsEverything() async {
        let config = FakeSyncConfig()
        let backend = FakeSyncBackend(answers: [])
        let controller = makeController(backend, config: config, calls: Calls())
        controller.chooseFolder("/sync")
        controller.submitPassphrase("pw")
        await controller.finishRound()
        controller.stop()
        XCTAssertTrue(backend.wasStopped)
        XCTAssertFalse(config.enabled)
        XCTAssertEqual(config.folder, "")
        XCTAssertEqual(controller.status, .notSetUp)
        XCTAssertFalse(controller.hasPassphrase)
    }

    func testANewDeviceAsksForTheFirstPassphraseTwice() {
        let config = FakeSyncConfig()
        let fresh = makeController(FakeSyncBackend(answers: [], firstTime: true), config: config, calls: Calls())
        XCTAssertTrue(fresh.asksTwice)
        let known = makeController(FakeSyncBackend(answers: [], firstTime: false), config: config, calls: Calls())
        XCTAssertFalse(known.asksTwice)
    }

    func testAFolderThatWentAwayIsShown() async {
        let config = FakeSyncConfig()
        let backend = FakeSyncBackend(answers: [SyncRoundResult(kind: .folderUnavailable)])
        let controller = makeController(backend, config: config, calls: Calls())
        controller.chooseFolder("/Volumes/stick/axion")
        controller.submitPassphrase("pw")
        await controller.finishRound()
        XCTAssertEqual(controller.status, .folderUnavailable)
        // The passphrase is still good: the next round can try again.
        XCTAssertTrue(controller.hasPassphrase)
    }
}
