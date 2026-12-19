import AxionKit
import XCTest

// The pure parts of sync: the status line, the schedule and the passphrase check.

final class SyncStatusTextTests: XCTestCase {
    private let identity: (String) -> String = { $0 }
    private let base = Date(timeIntervalSince1970: 1_800_000_000)

    private func line(_ status: SyncStatus, after seconds: TimeInterval = 0) -> String {
        SyncStatusText.line(status, now: base.addingTimeInterval(seconds), t: identity)
    }

    func testTheLastSyncReadsLikeTheDesktop() {
        let synced = SyncStatus.synced(at: base, unusable: 0)
        XCTAssertEqual(line(synced, after: 5), "Last synced just now")
        XCTAssertEqual(line(synced, after: 60), "Last synced 1 minute ago")
        XCTAssertEqual(line(synced, after: 3 * 60 + 10), "Last synced 3 minutes ago")
        XCTAssertEqual(line(synced, after: 2 * 3600), "Last synced 2 hours ago")
        XCTAssertEqual(line(synced, after: 3 * 86_400), "Last synced 3 days ago")
        // A clock that went backwards is "just now", not a negative number.
        XCTAssertEqual(line(synced, after: -50), "Last synced just now")
    }

    func testTroubleIsNamed() {
        XCTAssertEqual(line(.wrongPassphrase), "Wrong passphrase")
        XCTAssertEqual(line(.folderUnavailable), "Folder not available")
        XCTAssertEqual(line(.failed("disk full")), "Sync failed: disk full")
        XCTAssertEqual(line(.needsPassphrase), "Enter the passphrase to start syncing")
        XCTAssertEqual(line(.syncing), "Syncing…")
        XCTAssertEqual(line(.notSetUp), "")
        XCTAssertEqual(line(.synced(at: base, unusable: 2)), "2 files in the folder could not be read")
        XCTAssertEqual(line(.synced(at: base, unusable: 1)), "1 file in the folder could not be read")
    }

    func testWhichStatusesAreProblems() {
        XCTAssertTrue(SyncStatus.wrongPassphrase.isProblem)
        XCTAssertTrue(SyncStatus.folderUnavailable.isProblem)
        XCTAssertTrue(SyncStatus.failed("x").isProblem)
        XCTAssertTrue(SyncStatus.synced(at: base, unusable: 1).isProblem)
        XCTAssertFalse(SyncStatus.synced(at: base, unusable: 0).isProblem)
        XCTAssertFalse(SyncStatus.syncing.isProblem)
    }

    func testARoundMapsToAStatus() {
        let at = base
        XCTAssertEqual(SyncStatus.after(SyncRoundResult(kind: .ok, unusable: 1, at: at)), .synced(at: at, unusable: 1))
        XCTAssertEqual(SyncStatus.after(SyncRoundResult(kind: .wrongPassphrase)), .wrongPassphrase)
        XCTAssertEqual(SyncStatus.after(SyncRoundResult(kind: .folderUnavailable)), .folderUnavailable)
        XCTAssertEqual(SyncStatus.after(SyncRoundResult(kind: .notSetUp)), .needsPassphrase)
        XCTAssertEqual(SyncStatus.after(SyncRoundResult(kind: .busy)), .syncing)
        XCTAssertEqual(SyncStatus.after(SyncRoundResult(kind: .failed, message: "boom")), .failed("boom"))
    }
}

final class SyncScheduleTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func due(
        enabled: Bool = true, folder: String = "/x", pass: Bool = true, running: Bool = false,
        last: TimeInterval? = nil, interval: TimeInterval = 30
    ) -> Bool {
        SyncSchedule.isDue(
            enabled: enabled, folder: folder, hasPassphrase: pass, running: running,
            lastStart: last.map { now.addingTimeInterval(-$0) }, now: now, interval: interval)
    }

    func testARoundIsDueOnlyWhenEverythingIsThere() {
        XCTAssertTrue(due())
        XCTAssertFalse(due(enabled: false))
        XCTAssertFalse(due(folder: ""))
        XCTAssertFalse(due(pass: false))
        XCTAssertFalse(due(running: true))
    }

    func testTheIntervalHoldsRoundsBackButNeverBelowTheMinimum() {
        XCTAssertFalse(due(last: 10))
        XCTAssertTrue(due(last: 30))
        // A very short interval is raised to the minimum.
        XCTAssertFalse(due(last: 2, interval: 0))
        XCTAssertTrue(due(last: 5, interval: 0))
    }
}

final class SyncPassphraseCheckTests: XCTestCase {
    func testAnEmptyPassphraseCannotBeSubmitted() {
        XCTAssertFalse(SyncPassphraseCheck.canSubmit(first: "", confirm: nil))
        XCTAssertFalse(SyncPassphraseCheck.canSubmit(first: "", confirm: ""))
        XCTAssertFalse(SyncPassphraseCheck.mismatch(first: "", confirm: ""))
    }

    func testAKnownDeviceNeedsOneField() {
        XCTAssertTrue(SyncPassphraseCheck.canSubmit(first: "pw", confirm: nil))
        XCTAssertFalse(SyncPassphraseCheck.mismatch(first: "pw", confirm: nil))
    }

    func testANewDeviceNeedsTheSameTwice() {
        XCTAssertFalse(SyncPassphraseCheck.canSubmit(first: "pw", confirm: ""))
        // Nothing typed in the second field yet is no complaint.
        XCTAssertFalse(SyncPassphraseCheck.mismatch(first: "pw", confirm: ""))
        XCTAssertTrue(SyncPassphraseCheck.mismatch(first: "pw", confirm: "pq"))
        XCTAssertFalse(SyncPassphraseCheck.canSubmit(first: "pw", confirm: "pq"))
        XCTAssertTrue(SyncPassphraseCheck.canSubmit(first: "pw", confirm: "pw"))
    }
}
