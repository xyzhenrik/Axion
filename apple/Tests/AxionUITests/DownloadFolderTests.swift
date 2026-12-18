import AxionKit
import AxionUI
import Foundation
import XCTest

// iOS and iPadOS downloads folder: the grant's state machine (ask once, remember a bookmark, save
// silently, give up a stale or unusable one and ask again) with a fake bookmark store and fake
// scoped access, and a finished download moved into the folder by the controller.

private final class MemoryBookmarks: DownloadFolderBookmarkStore {
    var data: Data?
    private(set) var saves = 0

    init(data: Data? = nil) {
        self.data = data
    }

    func load() -> Data? { data }

    func save(_ data: Data?) {
        self.data = data
        saves += 1
    }
}

/// A bookmark is the folder's path; the test says what the system would do with it.
private final class FakeAccess: DownloadFolderAccessing {
    struct Failure: Error {}

    var stale = false
    var canBookmark = true
    var canResolve = true
    var allowsAccess = true
    private(set) var opened = 0
    private(set) var closed = 0

    func bookmark(for folder: URL) throws -> Data {
        guard canBookmark else { throw Failure() }
        return Data(folder.path.utf8)
    }

    func resolve(_ bookmark: Data) throws -> ResolvedFolder {
        guard canResolve, let path = String(data: bookmark, encoding: .utf8) else { throw Failure() }
        return ResolvedFolder(url: URL(fileURLWithPath: path, isDirectory: true), isStale: stale)
    }

    func startAccess(_ folder: URL) -> Bool {
        guard allowsAccess else { return false }
        opened += 1
        return true
    }

    func stopAccess(_ folder: URL) {
        closed += 1
    }
}

@MainActor
final class DownloadFolderGrantTests: XCTestCase {
    private var directory: URL!
    private var granted: URL!
    private var local: URL!
    private var staging: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-folder-" + UUID().uuidString)
        granted = directory.appendingPathComponent("Downloads", isDirectory: true)
        local = directory.appendingPathComponent("Local", isDirectory: true)
        staging = directory.appendingPathComponent("Staging", isDirectory: true)
        for folder in [granted!, local!, staging!] {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        }
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func makeGrant(
        bookmarks: MemoryBookmarks = MemoryBookmarks(), access: FakeAccess = FakeAccess()
    ) -> DownloadFolderGrant {
        DownloadFolderGrant(bookmarks: bookmarks, access: access)
    }

    private func stagedFile(_ name: String, contents: String = "data") throws -> URL {
        let file = staging.appendingPathComponent(name)
        try Data(contents.utf8).write(to: file)
        return file
    }

    private func exists(_ url: URL) -> Bool {
        FileManager.default.fileExists(atPath: url.path)
    }

    func testTheFirstDownloadAsksOnceAndTheNextOnesDoNot() {
        let bookmarks = MemoryBookmarks()
        let grant = makeGrant(bookmarks: bookmarks)
        var pickerShown = 0
        grant.presentPicker = { [folder = granted!] done in
            pickerShown += 1
            done(folder)
        }
        XCTAssertFalse(grant.hasFolder)
        XCTAssertNil(grant.folderName)

        var answers: [Bool] = []
        grant.ensureFolder { answers.append($0) }
        XCTAssertEqual(answers, [true])
        XCTAssertEqual(pickerShown, 1)
        XCTAssertNotNil(bookmarks.data, "the bookmark is kept in the profile")
        XCTAssertEqual(grant.folderName, "Downloads")

        grant.ensureFolder { answers.append($0) }
        XCTAssertEqual(answers, [true, true])
        XCTAssertEqual(pickerShown, 1, "a usable grant is not asked for again")
    }

    func testACancelledPickerKeepsTheDownloadLocalAndAsksAgainNextTime() {
        let grant = makeGrant()
        var pickerShown = 0
        grant.presentPicker = { done in
            pickerShown += 1
            done(nil)
        }
        var answers: [Bool] = []
        grant.ensureFolder { answers.append($0) }
        grant.ensureFolder { answers.append($0) }
        XCTAssertEqual(answers, [false, false])
        XCTAssertEqual(pickerShown, 2)
        XCTAssertFalse(grant.hasFolder)
    }

    func testWithoutAPickerNoGrantIsPossible() {
        let grant = makeGrant()
        var answer: Bool?
        grant.ensureFolder { answer = $0 }
        XCTAssertEqual(answer, false)
    }

    func testAFolderThatCannotBeBookmarkedIsNotGranted() {
        let access = FakeAccess()
        access.canBookmark = false
        let bookmarks = MemoryBookmarks()
        let grant = makeGrant(bookmarks: bookmarks, access: access)
        XCTAssertFalse(grant.grant(granted))
        XCTAssertNil(bookmarks.data)
        XCTAssertEqual(access.opened, access.closed, "every opened scope is closed")
    }

    func testAGrantSurvivesARestart() {
        let bookmarks = MemoryBookmarks()
        XCTAssertTrue(makeGrant(bookmarks: bookmarks).grant(granted))
        let later = makeGrant(bookmarks: bookmarks)
        XCTAssertTrue(later.hasFolder)
        XCTAssertEqual(later.folderName, "Downloads")
    }

    func testAStaleBookmarkIsGivenUpAndAsksAgain() throws {
        let bookmarks = MemoryBookmarks()
        let access = FakeAccess()
        let grant = makeGrant(bookmarks: bookmarks, access: access)
        XCTAssertTrue(grant.grant(granted))
        access.stale = true

        let file = try stagedFile("a.zip")
        let delivery = grant.deliver(file, fallbackDirectory: local)
        XCTAssertEqual(delivery, .keptLocal(local.appendingPathComponent("a.zip")))
        XCTAssertTrue(exists(local.appendingPathComponent("a.zip")))
        XCTAssertNil(bookmarks.data, "the stale bookmark is forgotten")
        XCTAssertFalse(grant.hasFolder)
        XCTAssertNil(grant.folderName)

        var asked = 0
        grant.presentPicker = { [folder = granted!] done in
            asked += 1
            done(folder)
        }
        access.stale = false
        grant.ensureFolder { _ in }
        XCTAssertEqual(asked, 1)
        XCTAssertTrue(grant.hasFolder)
    }

    func testAnUnreadableBookmarkIsGivenUp() {
        let access = FakeAccess()
        let bookmarks = MemoryBookmarks(data: Data("junk".utf8))
        access.canResolve = false
        let grant = makeGrant(bookmarks: bookmarks, access: access)
        XCTAssertFalse(grant.hasFolder)
        XCTAssertNil(bookmarks.data)
    }

    func testAFinishedFileMovesIntoTheFolderWithAFreeName() throws {
        let access = FakeAccess()
        let grant = makeGrant(access: access)
        XCTAssertTrue(grant.grant(granted))
        try Data("old".utf8).write(to: granted.appendingPathComponent("a.zip"))

        let file = try stagedFile("a.zip", contents: "new")
        let delivery = grant.deliver(file, fallbackDirectory: local)
        XCTAssertEqual(delivery, .inFolder(granted.appendingPathComponent("a 2.zip")))
        XCTAssertFalse(exists(file), "moved, not copied")
        XCTAssertEqual(try String(contentsOf: granted.appendingPathComponent("a 2.zip"), encoding: .utf8), "new")
        XCTAssertEqual(try String(contentsOf: granted.appendingPathComponent("a.zip"), encoding: .utf8), "old")
        XCTAssertEqual(access.opened, access.closed, "the scope is closed after the write")
        XCTAssertGreaterThan(access.opened, 0)
    }

    func testAFolderThatCannotBeOpenedFallsBackAndAsksAgain() throws {
        let access = FakeAccess()
        let bookmarks = MemoryBookmarks()
        let grant = makeGrant(bookmarks: bookmarks, access: access)
        XCTAssertTrue(grant.grant(granted))
        access.allowsAccess = false

        let delivery = grant.deliver(try stagedFile("b.zip"), fallbackDirectory: local)
        XCTAssertEqual(delivery, .keptLocal(local.appendingPathComponent("b.zip")))
        XCTAssertNil(bookmarks.data)
        XCTAssertFalse(grant.hasFolder)
    }

    func testAFolderThatIsGoneFallsBackAndAsksAgain() throws {
        let bookmarks = MemoryBookmarks()
        let grant = makeGrant(bookmarks: bookmarks)
        XCTAssertTrue(grant.grant(granted))
        try FileManager.default.removeItem(at: granted)

        let delivery = grant.deliver(try stagedFile("c.zip"), fallbackDirectory: local)
        XCTAssertEqual(delivery, .keptLocal(local.appendingPathComponent("c.zip")))
        XCTAssertNil(bookmarks.data)
    }

    func testWithoutAGrantTheFileGoesToTheLocalFolderAndKeepsTheOneThereAlready() throws {
        let grant = makeGrant()
        try Data("x".utf8).write(to: local.appendingPathComponent("d.zip"))
        let delivery = grant.deliver(try stagedFile("d.zip"), fallbackDirectory: local)
        XCTAssertEqual(delivery, .keptLocal(local.appendingPathComponent("d 2.zip")))

        // A file that is in the local folder already stays where it is.
        let inPlace = local.appendingPathComponent("e.zip")
        try Data("e".utf8).write(to: inPlace)
        XCTAssertEqual(grant.deliver(inPlace, fallbackDirectory: local), .keptLocal(inPlace))
    }

    func testChangeKeepsTheOldFolderWhenThePickerIsCancelled() {
        let bookmarks = MemoryBookmarks()
        let grant = makeGrant(bookmarks: bookmarks)
        XCTAssertTrue(grant.grant(granted))
        let before = bookmarks.data
        grant.presentPicker = { done in done(nil) }
        var answer: Bool?
        grant.chooseFolder { answer = $0 }
        XCTAssertEqual(answer, false)
        XCTAssertEqual(bookmarks.data, before)
        XCTAssertEqual(grant.folderName, "Downloads")
    }

    func testChangeReplacesTheFolder() {
        let grant = makeGrant()
        XCTAssertTrue(grant.grant(granted))
        let other = directory.appendingPathComponent("Elsewhere", isDirectory: true)
        grant.presentPicker = { done in done(other) }
        grant.chooseFolder { _ in }
        XCTAssertEqual(grant.folderName, "Elsewhere")
    }

    func testTwoAsksWhileThePickerIsUpShareOneAnswer() {
        let grant = makeGrant()
        var pending: ((URL?) -> Void)?
        var shown = 0
        grant.presentPicker = { done in
            shown += 1
            pending = { url in done(url) }
        }
        var answers: [Bool] = []
        grant.ensureFolder { answers.append($0) }
        grant.ensureFolder { answers.append($0) }
        XCTAssertEqual(shown, 1)
        XCTAssertTrue(answers.isEmpty)
        pending?(granted)
        XCTAssertEqual(answers, [true, true])
    }

    func testAccessIsOpenedAroundAReadOfTheFolder() {
        let access = FakeAccess()
        let grant = makeGrant(access: access)
        XCTAssertTrue(grant.grant(granted))
        let opened = access.opened
        let result = grant.withAccess { 42 }
        XCTAssertEqual(result, 42)
        XCTAssertEqual(access.opened, opened + 1)
        XCTAssertEqual(access.opened, access.closed)
    }
}

/// The controller moves a finished download from the staging folder into the granted one.
@MainActor
final class DownloadFolderDeliveryTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "axion-delivery-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private final class IdleTransfer: DownloadTransfer {
        var receivedBytes: Int64 = 0
        var expectedBytes: Int64 = 0

        func cancel(completion: @escaping @MainActor (Data?) -> Void) {
            Task { @MainActor in completion(nil) }
        }
    }

    private final class QuietNotifier: DownloadNotifying {
        var onOpen: ((Int64) -> Void)?

        func prepare() {}
        func notify(_ item: DownloadItem, _ t: Localizer) {}
    }

    private struct Fixture {
        let controller: DownloadsController
        let grant: DownloadFolderGrant
        let granted: URL
        let local: URL
    }

    private func makeFixture(grantFolder: Bool) throws -> Fixture {
        let granted = directory.appendingPathComponent("Granted", isDirectory: true)
        let local = directory.appendingPathComponent("Local", isDirectory: true)
        for folder in [granted, local] {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        }
        let grant = DownloadFolderGrant(bookmarks: MemoryBookmarks(), access: FakeAccess())
        if grantFolder { XCTAssertTrue(grant.grant(granted)) }
        let controller = DownloadsController(profile: nil, notifier: QuietNotifier(), localizer: Localizer(language: "en"))
        controller.directoryOverride = local
        controller.folderGrant = grant
        return Fixture(controller: controller, grant: grant, granted: granted, local: local)
    }

    /// A download that is running in the staging folder (where the controller puts files while a
    /// granted folder will take them).
    private func startStaged(_ controller: DownloadsController, name: String) throws -> (Int64, URL) {
        let staging = FileManager.default.temporaryDirectory.appendingPathComponent(
            "AxionDownloads", isDirectory: true)
        try FileManager.default.createDirectory(at: staging, withIntermediateDirectories: true)
        let file = staging.appendingPathComponent(name)
        try Data("payload".utf8).write(to: file)
        let id = controller.register(
            transfer: IdleTransfer(), url: "https://example.org/" + name, fileName: name,
            mimeType: "application/zip", destination: file, expectedSize: 7)
        return (id, file)
    }

    func testAFinishedDownloadEndsUpInTheGrantedFolder() throws {
        let fixture = try makeFixture(grantFolder: true)
        let name = "staged-\(UUID().uuidString).zip"
        let (id, staged) = try startStaged(fixture.controller, name: name)
        fixture.controller.finished(id)

        let item = try XCTUnwrap(fixture.controller.item(id))
        XCTAssertEqual(item.state, .complete)
        XCTAssertEqual(item.path, fixture.granted.appendingPathComponent(name).path)
        XCTAssertEqual(item.fileName, name)
        XCTAssertEqual(item.size, 7)
        XCTAssertFalse(FileManager.default.fileExists(atPath: staged.path))
        XCTAssertNotNil(fixture.controller.existingFile(of: item))
    }

    func testWithoutAGrantTheFinishedDownloadMovesToTheLocalFolder() throws {
        let fixture = try makeFixture(grantFolder: false)
        let name = "staged-\(UUID().uuidString).zip"
        let (id, _) = try startStaged(fixture.controller, name: name)
        fixture.controller.finished(id)

        let item = try XCTUnwrap(fixture.controller.item(id))
        XCTAssertEqual(item.state, .complete)
        XCTAssertEqual(item.path, fixture.local.appendingPathComponent(name).path)
        XCTAssertNotNil(fixture.controller.existingFile(of: item))
    }

    func testADownloadAlreadyInTheLocalFolderIsLeftAlone() throws {
        let fixture = try makeFixture(grantFolder: true)
        let file = fixture.local.appendingPathComponent("plain.zip")
        try Data("payload".utf8).write(to: file)
        let id = fixture.controller.register(
            transfer: IdleTransfer(), url: "https://example.org/plain.zip", fileName: "plain.zip",
            mimeType: "application/zip", destination: file, expectedSize: 7)
        fixture.controller.finished(id)
        XCTAssertEqual(fixture.controller.item(id)?.path, file.path)
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path))
    }
}
