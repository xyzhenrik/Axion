import AxionKit
import AxionUI
import Foundation
import XCTest

/// Downloads without WebKit: file names, which responses are downloads, state transitions, speed
/// and time left, the settings, the list policy, the status lines, and `DownloadsController` with a
/// fake transfer and a temp profile (the list through the core, pause with resume data, cancel
/// deleting the partial file, a restart).
@MainActor
final class DownloadsTests: XCTestCase {
    private var directory: URL!
    private let en = Localizer(language: "en")

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-downloads-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func makeProfile() throws -> AxionProfile {
        try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
    }

    // MARK: File names

    func testSanitizedNamesNeverEscapeTheFolder() {
        XCTAssertEqual(DownloadNames.sanitized("report.pdf"), "report.pdf")
        XCTAssertEqual(DownloadNames.sanitized("../../etc/passwd"), "_.._etc_passwd")
        XCTAssertEqual(DownloadNames.sanitized("a/b:c.txt"), "a_b_c.txt")
        XCTAssertEqual(DownloadNames.sanitized(".hidden"), "hidden")
        XCTAssertEqual(DownloadNames.sanitized("  "), "download")
        XCTAssertEqual(DownloadNames.sanitized("", fallback: "file"), "file")
        XCTAssertEqual(DownloadNames.sanitized("tab\there.txt"), "tab_here.txt")
    }

    func testLongNamesAreCutButKeepTheirExtension() {
        let long = String(repeating: "a", count: 400) + ".pdf"
        let name = DownloadNames.sanitized(long)
        XCTAssertLessThanOrEqual(name.utf8.count, DownloadNames.maxBytes)
        XCTAssertTrue(name.hasSuffix(".pdf"))
    }

    func testUniqueNamesCountUpTheFindersWay() {
        let taken: Set<String> = ["a.zip", "a 2.zip", "b.tar.gz", "notes"]
        let exists: (String) -> Bool = { taken.contains($0) }
        XCTAssertEqual(DownloadNames.unique("free.zip", exists: exists), "free.zip")
        XCTAssertEqual(DownloadNames.unique("a.zip", exists: exists), "a 3.zip")
        XCTAssertEqual(DownloadNames.unique("b.tar.gz", exists: exists), "b 2.tar.gz")
        XCTAssertEqual(DownloadNames.unique("notes", exists: exists), "notes 2")
    }

    // MARK: Which responses are downloads

    func testAttachmentsAndUnshowableTypesAreDownloads() {
        func decide(
            mime: String? = "text/html", disposition: String? = nil, canShow: Bool = true,
            main: Bool = true, pdf: Bool = false
        ) -> Bool {
            DownloadDecision.shouldDownload(
                mimeType: mime, contentDisposition: disposition, canShowMIMEType: canShow, isMainFrame: main,
                pdfAsDownload: pdf)
        }
        XCTAssertFalse(decide())
        XCTAssertTrue(decide(disposition: "attachment; filename=\"a.zip\""))
        XCTAssertTrue(decide(disposition: "ATTACHMENT"))
        XCTAssertFalse(decide(disposition: "inline; filename=a.pdf"))
        XCTAssertTrue(decide(mime: "application/zip", canShow: false))
        // A frame that cannot show something is not turned into a download.
        XCTAssertFalse(decide(mime: "application/zip", canShow: false, main: false))
        XCTAssertTrue(decide(disposition: "attachment", main: false))
        XCTAssertFalse(decide(mime: "application/pdf"))
        XCTAssertTrue(decide(mime: "application/pdf", pdf: true))
        XCTAssertFalse(decide(mime: "application/pdf", main: false, pdf: true))
    }

    func testPageMadeAddresses() {
        XCTAssertTrue(DownloadDecision.isPageMade(URL(string: "blob:https://example.org/1234")))
        XCTAssertTrue(DownloadDecision.isPageMade(URL(string: "data:text/plain;base64,QQ==")))
        XCTAssertFalse(DownloadDecision.isPageMade(URL(string: "https://example.org/a.zip")))
        XCTAssertFalse(DownloadDecision.isPageMade(nil))
    }

    func testBlobAddressNamesItsSite() {
        let blob = DownloadItem(
            id: 1, url: "blob:https://example.org/1234", path: "", fileName: "a.txt", mimeType: "", size: 1,
            state: .complete, finished: Date(), note: "")
        XCTAssertEqual(blob.sourceHost, "example.org")
        let data = DownloadItem(
            id: 2, url: "data:text/plain;base64,QQ==", path: "", fileName: "a.txt", mimeType: "", size: 1,
            state: .complete, finished: Date(), note: "")
        XCTAssertEqual(data.sourceHost, "")
    }

    // MARK: State transitions

    func testStateTransitions() {
        XCTAssertEqual(DownloadState.running.applying(.pause), .paused)
        XCTAssertEqual(DownloadState.running.applying(.finish), .complete)
        XCTAssertEqual(DownloadState.running.applying(.fail), .failed)
        XCTAssertEqual(DownloadState.running.applying(.cancel), .cancelled)
        XCTAssertEqual(DownloadState.paused.applying(.resume), .running)
        XCTAssertEqual(DownloadState.paused.applying(.cancel), .cancelled)
        XCTAssertEqual(DownloadState.failed.applying(.retry), .running)
        XCTAssertEqual(DownloadState.cancelled.applying(.retry), .running)
        // What does not apply is refused.
        XCTAssertNil(DownloadState.complete.applying(.pause))
        XCTAssertNil(DownloadState.complete.applying(.retry))
        XCTAssertNil(DownloadState.running.applying(.resume))
        XCTAssertNil(DownloadState.paused.applying(.pause))
        XCTAssertNil(DownloadState.failed.applying(.cancel))
        XCTAssertTrue(DownloadState.paused.isActive)
        XCTAssertTrue(DownloadState.failed.isEnded)
    }

    // MARK: Speed and time left

    func testSpeedIsSmoothedAndTimeLeftFollowsIt() {
        var meter = DownloadSpeedMeter(smoothing: 0.5)
        let start = Date(timeIntervalSince1970: 1000)
        meter.sample(received: 0, at: start)
        XCTAssertEqual(meter.bytesPerSecond, 0)
        meter.sample(received: 1000, at: start.addingTimeInterval(1))
        XCTAssertEqual(meter.bytesPerSecond, 1000, accuracy: 0.001)
        meter.sample(received: 1000 + 3000, at: start.addingTimeInterval(2))
        // Half the new 3000 B/s and half the old 1000 B/s.
        XCTAssertEqual(meter.bytesPerSecond, 2000, accuracy: 0.001)
        XCTAssertEqual(try XCTUnwrap(meter.secondsLeft(received: 4000, total: 8000)), 2, accuracy: 0.001)
        XCTAssertNil(meter.secondsLeft(received: 4000, total: 0))
        XCTAssertNil(meter.secondsLeft(received: 8000, total: 8000))
        meter.reset()
        XCTAssertEqual(meter.bytesPerSecond, 0)
        XCTAssertNil(meter.secondsLeft(received: 1, total: 100))
    }

    func testAMeterIgnoresSamplesThatComeTooSoonAndCountersThatGoBack() {
        var meter = DownloadSpeedMeter(smoothing: 1)
        let start = Date(timeIntervalSince1970: 0)
        meter.sample(received: 0, at: start)
        meter.sample(received: 500, at: start.addingTimeInterval(0.01))
        XCTAssertEqual(meter.bytesPerSecond, 0)
        meter.sample(received: 500, at: start.addingTimeInterval(1))
        XCTAssertEqual(meter.bytesPerSecond, 500, accuracy: 0.001)
        meter.sample(received: 100, at: start.addingTimeInterval(2))
        XCTAssertEqual(meter.bytesPerSecond, 0)
    }

    func testOverallFractionCountsRunningDownloadsWithKnownSizes() {
        func item(_ id: Int64, _ state: DownloadState, size: Int64, received: Int64) -> DownloadItem {
            DownloadItem(
                id: id, url: "https://e.org/\(id)", path: "", fileName: "f", mimeType: "", size: size,
                state: state, finished: Date(), note: "", received: received)
        }
        XCTAssertNil(DownloadAggregate.fraction(of: []))
        XCTAssertNil(DownloadAggregate.fraction(of: [item(1, .running, size: 0, received: 10)]))
        let items = [
            item(1, .running, size: 100, received: 50), item(2, .running, size: 300, received: 100),
            item(3, .paused, size: 1000, received: 900), item(4, .complete, size: 10, received: 10),
        ]
        XCTAssertEqual(try XCTUnwrap(DownloadAggregate.fraction(of: items)), 150.0 / 400.0, accuracy: 0.0001)
    }

    // MARK: Settings and list policy

    func testSettingsReadTheDownloadKeys() {
        let defaults = DownloadSettings(values: [:])
        XCTAssertEqual(defaults, DownloadSettings())
        let custom = DownloadSettings(values: [
            "downloads.directory": .string("~/Files"), "downloads.ask_where_to_save": .bool(false),
            "downloads.open_safe_files": .bool(true), "downloads.notify_when_finished": .bool(false),
            "downloads.list_limit": .int(20), "downloads.remove_list_items": .string("after_one_day"),
            "pdf.viewer": .string("download"),
        ])
        XCTAssertEqual(custom.directory, "~/Files")
        XCTAssertFalse(custom.askWhereToSave)
        XCTAssertTrue(custom.openSafeFiles)
        XCTAssertFalse(custom.notifyWhenFinished)
        XCTAssertEqual(custom.listLimit, 20)
        XCTAssertEqual(custom.removeListItems, "after_one_day")
        XCTAssertTrue(custom.pdfAsDownload)
        // A value of the wrong kind keeps the default.
        XCTAssertTrue(DownloadSettings(values: ["downloads.ask_where_to_save": .string("no")]).askWhereToSave)
    }

    func testSafeFilesAreMediaAndDocumentsNeverProgramsOrArchives() {
        for name in ["a.PNG", "b.pdf", "c.mp4", "d.txt"] { XCTAssertTrue(SafeFiles.isSafe(fileName: name), name) }
        for name in ["a.dmg", "b.pkg", "c.app", "d.zip", "e.sh", "f.html", "noext"] {
            XCTAssertFalse(SafeFiles.isSafe(fileName: name), name)
        }
    }

    func testListPolicyDropsOldAndSurplusEndedEntries() {
        let now = Date(timeIntervalSince1970: 1_000_000)
        func item(_ id: Int64, _ state: DownloadState, age: TimeInterval) -> DownloadItem {
            DownloadItem(
                id: id, url: "https://e.org/\(id)", path: "", fileName: "f\(id)", mimeType: "", size: 1,
                state: state, finished: now.addingTimeInterval(-age), note: "")
        }
        // Newest first, as the core gives them.
        let items = [
            item(1, .running, age: 0), item(2, .complete, age: 10), item(3, .failed, age: 100),
            item(4, .complete, age: 90_000),
        ]
        var settings = DownloadSettings()
        XCTAssertEqual(DownloadListPolicy.expired(items, settings: settings, now: now), [])
        settings.listLimit = 1
        XCTAssertEqual(DownloadListPolicy.expired(items, settings: settings, now: now).map(\.id), [3, 4])
        settings.listLimit = 500
        settings.removeListItems = "after_one_day"
        XCTAssertEqual(DownloadListPolicy.expired(items, settings: settings, now: now).map(\.id), [4])
        settings.removeListItems = "on_quit"
        XCTAssertEqual(DownloadListPolicy.expired(items, settings: settings, now: now).map(\.id), [2, 3, 4])
    }

    // MARK: Status lines

    func testStatusLines() {
        func item(_ state: DownloadState, size: Int64 = 0, received: Int64 = 0, note: String = "") -> DownloadItem {
            DownloadItem(
                id: 1, url: "https://e.org/a", path: "", fileName: "a", mimeType: "", size: size, state: state,
                finished: Date(), note: note, received: received)
        }
        let mb: Int64 = 1_000_000
        let running = DownloadText.status(
            item(.running, size: 10 * mb, received: 2 * mb), speed: Double(mb), secondsLeft: 8, en)
        XCTAssertTrue(running.hasPrefix("2 MB of 10 MB - 1 MB/s - 8 sec left"), running)
        XCTAssertEqual(DownloadText.status(item(.running, received: 2 * mb), en), "2 MB")
        XCTAssertTrue(DownloadText.status(item(.paused, size: 10 * mb, received: 2 * mb), en).hasPrefix("Paused - 2 MB of"))
        XCTAssertEqual(DownloadText.status(item(.cancelled), en), "Cancelled")
        XCTAssertEqual(DownloadText.status(item(.failed, note: "Timed out"), en), "Failed - Timed out")
        XCTAssertEqual(DownloadText.timeLeft(59, en), "59 sec left")
        XCTAssertEqual(DownloadText.timeLeft(61, en), "2 min left")
        XCTAssertEqual(DownloadText.timeLeft(3 * 3600 + 120, en), "3 hr 2 min left")
    }

    // MARK: The controller

    /// A transfer the test moves by hand.
    private final class FakeTransfer: DownloadTransfer {
        var receivedBytes: Int64 = 0
        var expectedBytes: Int64 = 0
        var resumeData: Data? = Data("resume".utf8)
        var cancelled = 0

        func cancel(completion: @escaping @MainActor (Data?) -> Void) {
            cancelled += 1
            let data = resumeData
            Task { @MainActor in completion(data) }
        }
    }

    private final class RecordingNotifier: DownloadNotifying {
        var onOpen: ((Int64) -> Void)?
        var prepared = 0
        var notified: [DownloadItem] = []

        func prepare() { prepared += 1 }
        func notify(_ item: DownloadItem, _ t: Localizer) { notified.append(item) }
    }

    private func makeController(
        profile: AxionProfile?, notifier: RecordingNotifier? = nil
    ) -> DownloadsController {
        let controller = DownloadsController(
            profile: profile, notifier: notifier ?? RecordingNotifier(), localizer: en)
        controller.directoryOverride = directory.appendingPathComponent("Downloads")
        return controller
    }

    private func start(
        _ controller: DownloadsController, _ transfer: FakeTransfer, name: String = "big.iso",
        size: Int64 = 1000
    ) throws -> Int64 {
        try FileManager.default.createDirectory(
            at: controller.destinationDirectory(), withIntermediateDirectories: true)
        let destination = controller.destinationDirectory().appendingPathComponent(name)
        try Data("partial".utf8).write(to: destination)
        transfer.expectedBytes = size
        return controller.register(
            transfer: transfer, url: "https://example.org/\(name)", fileName: name, mimeType: "application/zip",
            destination: destination, expectedSize: size)
    }

    func testARunningDownloadShowsProgressAndFinishes() throws {
        let profile = try makeProfile()
        let notifier = RecordingNotifier()
        let controller = makeController(profile: profile, notifier: notifier)
        let transfer = FakeTransfer()
        var now = Date(timeIntervalSince1970: 5000)
        controller.clock = { now }
        let id = try start(controller, transfer)
        XCTAssertEqual(notifier.prepared, 1, "permission is asked for when a download starts")
        XCTAssertEqual(controller.runningCount, 1)
        XCTAssertEqual(controller.item(id)?.state, .running)

        controller.tick()
        now = now.addingTimeInterval(1)
        transfer.receivedBytes = 250
        controller.tick()
        XCTAssertEqual(controller.item(id)?.received, 250)
        XCTAssertEqual(try XCTUnwrap(controller.overallFraction), 0.25, accuracy: 0.0001)
        XCTAssertEqual(try XCTUnwrap(controller.live[id]?.bytesPerSecond), 250, accuracy: 0.001)
        XCTAssertEqual(try XCTUnwrap(controller.live[id]?.secondsLeft), 3, accuracy: 0.001)

        controller.finished(id)
        let done = try XCTUnwrap(controller.item(id))
        XCTAssertEqual(done.state, .complete)
        XCTAssertEqual(done.size, 7, "the size of the file on disk")
        XCTAssertEqual(controller.runningCount, 0)
        XCTAssertNil(controller.live[id])
        XCTAssertEqual(notifier.notified.map(\.state), [.complete])
        XCTAssertEqual(controller.endedCount, 1)
    }

    func testAFailureNotifiesAndTheListWorksWithoutAProfile() throws {
        let notifier = RecordingNotifier()
        let controller = makeController(profile: nil, notifier: notifier)
        let id = try start(controller, FakeTransfer())
        XCTAssertLessThan(id, 0, "without a profile the list lives in memory")
        controller.failed(id, message: "Lost connection", resumeData: nil)
        XCTAssertEqual(controller.item(id)?.state, .failed)
        XCTAssertEqual(controller.item(id)?.note, "Lost connection")
        XCTAssertEqual(notifier.notified.map(\.state), [.failed])
    }

    func testPauseKeepsResumeDataAndSurvivesARestart() async throws {
        let profile = try makeProfile()
        let controller = makeController(profile: profile)
        let transfer = FakeTransfer()
        let id = try start(controller, transfer)
        transfer.receivedBytes = 400
        controller.tick()
        controller.pause(id)
        // The cancel's completion comes on the main actor.
        try await Task.sleep(nanoseconds: 100_000_000)
        let paused = try XCTUnwrap(controller.item(id))
        XCTAssertEqual(paused.state, .paused)
        XCTAssertEqual(paused.received, 400)
        XCTAssertFalse(paused.resumePath.isEmpty)
        XCTAssertEqual(try Data(contentsOf: URL(fileURLWithPath: paused.resumePath)), Data("resume".utf8))
        XCTAssertEqual(transfer.cancelled, 1)
        XCTAssertEqual(controller.runningCount, 0)
        XCTAssertEqual(controller.unfinishedCount, 1)

        // A new controller on the same profile (the app started again) lists it paused.
        let again = makeController(profile: profile)
        let restored = try XCTUnwrap(again.item(id))
        XCTAssertEqual(restored.state, .paused)
        XCTAssertEqual(restored.received, 400)
        XCTAssertEqual(restored.resumePath, paused.resumePath)
    }

    func testARunningDownloadIsFailedWhenTheAppStartsAgain() throws {
        let profile = try makeProfile()
        let controller = makeController(profile: profile)
        let id = try start(controller, FakeTransfer())
        XCTAssertEqual(try profile.downloads().first { $0.id == id }?.state, .running)
        // The app quit: nothing moved the row on. The next start ends it.
        let again = makeController(profile: profile)
        let restored = try XCTUnwrap(again.item(id))
        XCTAssertEqual(restored.state, .failed)
        XCTAssertFalse(restored.note.isEmpty)
        XCTAssertEqual(again.runningCount, 0)
    }

    func testCancelDeletesThePartialFileAndTheResumeData() async throws {
        let profile = try makeProfile()
        let controller = makeController(profile: profile)
        let transfer = FakeTransfer()
        let id = try start(controller, transfer)
        let file = try XCTUnwrap(controller.item(id)?.fileURL)
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path))
        controller.cancel(id)
        XCTAssertEqual(controller.item(id)?.state, .cancelled)
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
        XCTAssertEqual(transfer.cancelled, 1)
        XCTAssertNil(controller.live[id])
        // A paused download can be cancelled too.
        let second = FakeTransfer()
        let other = try start(controller, second, name: "other.iso")
        controller.pause(other)
        try await Task.sleep(nanoseconds: 100_000_000)
        let resume = try XCTUnwrap(controller.item(other)).resumePath
        XCTAssertTrue(FileManager.default.fileExists(atPath: resume))
        controller.cancel(other)
        XCTAssertEqual(controller.item(other)?.state, .cancelled)
        XCTAssertFalse(FileManager.default.fileExists(atPath: resume))
        // The ended entries persist as cancelled.
        XCTAssertEqual(try profile.downloads().first { $0.id == id }?.state, .cancelled)
    }

    func testFailureWithResumeDataKeepsItForRetry() throws {
        let profile = try makeProfile()
        let controller = makeController(profile: profile)
        let id = try start(controller, FakeTransfer())
        controller.failed(id, message: "The network connection was lost.", resumeData: Data("r".utf8))
        let failed = try XCTUnwrap(controller.item(id))
        XCTAssertEqual(failed.state, .failed)
        XCTAssertFalse(failed.resumePath.isEmpty)
        XCTAssertEqual(try profile.downloads().first { $0.id == id }?.resumePath, failed.resumePath)
    }

    func testRetryOfARegisteredRowReusesItsId() throws {
        let profile = try makeProfile()
        let controller = makeController(profile: profile)
        let id = try start(controller, FakeTransfer())
        controller.failed(id, message: "Timed out", resumeData: nil)
        let again = FakeTransfer()
        again.expectedBytes = 2000
        let destination = controller.destinationDirectory().appendingPathComponent("big 2.iso")
        let reused = controller.register(
            transfer: again, url: "https://example.org/big.iso", fileName: "big 2.iso", mimeType: "",
            destination: destination, expectedSize: 2000, existingID: id)
        XCTAssertEqual(reused, id)
        XCTAssertEqual(controller.items.count, 1)
        let item = try XCTUnwrap(controller.item(id))
        XCTAssertEqual(item.state, .running)
        XCTAssertEqual(item.note, "")
        XCTAssertEqual(item.received, 0)
        XCTAssertEqual(item.size, 2000)
        XCTAssertEqual(item.fileName, "big 2.iso")
    }

    func testClearListKeepsRunningAndPausedDownloads() throws {
        let profile = try makeProfile()
        let controller = makeController(profile: profile)
        let running = try start(controller, FakeTransfer(), name: "a.iso")
        let ended = try start(controller, FakeTransfer(), name: "b.iso")
        controller.finished(ended)
        XCTAssertTrue(controller.hasEndedItems)
        controller.clearEnded()
        XCTAssertEqual(controller.items.map(\.id), [running])
        XCTAssertEqual(try profile.downloads().map(\.id), [running])
        controller.remove(running)
        XCTAssertTrue(controller.items.isEmpty)
        XCTAssertTrue(try profile.downloads().isEmpty)
    }
}
