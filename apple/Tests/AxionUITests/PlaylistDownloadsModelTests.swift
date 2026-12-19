import AxionKit
import AxionUI
import Foundation
import XCTest

/// A page host without an engine.
@MainActor
private final class DownloadsFakeHost: PageHost {
    let view = PlatformView()
    private(set) var state = PageState()
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?

    func load(_ url: URL) {
        state.url = url
        onChange?(state, false)
    }
    func goBack() {}
    func goForward() {}
    func reload() {}
    func stopLoading() {}
    func setMuted(_ muted: Bool) {}
    func scrollDown() {}
    var pageBackgroundColor: PlatformColor? { nil }
    func takeSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) { completion(nil) }
    func iconLinks(completion: @escaping @MainActor ([FaviconLink]) -> Void) { completion([]) }
}

/// The Playlist's downloads in the model, against the real core and no network: what an item's
/// menu offers, what the core's states do to it, and the rules that delete files.
@MainActor
final class PlaylistDownloadsModelTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-ui-pldl-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private func makeProfile() throws -> AxionProfile {
        try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
    }

    private func makeModel(_ profile: AxionProfile) -> BrowserModel {
        let model = BrowserModel(profile: profile, makeHost: { DownloadsFakeHost() })
        model.reloadLibrary()
        return model
    }

    @discardableResult
    private func add(_ profile: AxionProfile, _ title: String, media: String?) throws -> Int64 {
        try profile.addPlaylistItem(
            title: title, pageURL: "https://site.example/\(title)", mediaURL: media, duration: 30)
    }

    func testAFreshItemOffersDownloadAndABlobIsOnlineOnly() throws {
        let profile = try makeProfile()
        let file = try add(profile, "File", media: "https://cdn.example/a.mp4")
        let blob = try add(profile, "Blob", media: "blob:https://site.example/1")
        let model = makeModel(profile)
        let fileItem = try XCTUnwrap(model.playlist.first { $0.id == file })
        XCTAssertEqual(model.playlistDownloadActions(for: fileItem), [.download])
        XCTAssertEqual(model.playlistDownloadStatus(for: fileItem), .none)

        // Asking to download the blob finds out that it cannot be: it stays online only, with why.
        model.playlistDownloads.start(blob)
        let blobItem = try XCTUnwrap(model.playlist.first { $0.id == blob })
        XCTAssertEqual(blobItem.downloadState, "streaming")
        XCTAssertFalse(blobItem.downloadNote.isEmpty)
        XCTAssertEqual(model.playlistDownloadActions(for: blobItem), [])
        if case .onlineOnly(let why) = model.playlistDownloadStatus(for: blobItem) {
            XCTAssertEqual(why, blobItem.downloadNote)
        } else {
            XCTFail("online only")
        }
    }

    func testAFinishedDownloadPlaysFromItsFileAndCanBeDeleted() throws {
        let profile = try makeProfile()
        let id = try add(profile, "Clip", media: "https://cdn.example/a.mp4")
        let folder = profile.playlistDownloadDirectory()
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent("Clip.mp4")
        try Data("video".utf8).write(to: file)
        try profile.setPlaylistDownload(id: id, state: "done", path: file.path, size: 5)
        let model = makeModel(profile)
        let item = try XCTUnwrap(model.playlist.first { $0.id == id })
        XCTAssertEqual(model.downloadedFile(of: item)?.path, file.path)
        XCTAssertEqual(model.playlistDownloadActions(for: item), [.deleteDownload])
        XCTAssertEqual(model.playlistDownloadStatus(for: item), .done(5))

        model.perform(.deleteDownload, on: item)
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
        let after = try XCTUnwrap(model.playlist.first { $0.id == id })
        XCTAssertEqual(after.downloadState, "none")
        XCTAssertNil(model.downloadedFile(of: after))
        XCTAssertEqual(model.playlistDownloadActions(for: after), [.download])
    }

    func testRemovingAnItemDeletesItsFileAndAStartedUpAppResetsInterruptedDownloads() throws {
        let profile = try makeProfile()
        let gone = try add(profile, "Gone", media: "https://cdn.example/a.mp4")
        let stale = try add(profile, "Stale", media: "https://cdn.example/b.mp4")
        let folder = profile.playlistDownloadDirectory()
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent("Gone.mp4")
        try Data("video".utf8).write(to: file)
        try profile.setPlaylistDownload(id: gone, state: "done", path: file.path, size: 5)
        try profile.setPlaylistDownload(id: stale, state: "downloading")

        // The model starts up: the download the last run left running is not running now.
        let model = makeModel(profile)
        XCTAssertEqual(model.playlist.first { $0.id == stale }?.downloadState, "none")

        // `playlist.delete_files_on_remove` is on by default.
        let item = try XCTUnwrap(model.playlist.first { $0.id == gone })
        model.removePlaylistItem(item)
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
        XCTAssertNil(model.playlist.first { $0.id == gone })
    }

    func testNothingStartsByItselfWithoutTheSetting() throws {
        let profile = try makeProfile()
        let id = try add(profile, "Clip", media: "https://cdn.example/a.mp4")
        let model = makeModel(profile)
        XCTAssertFalse(profile.playlistAutoDownload())
        model.playlistDownloads.autoDownloadIfWanted(id)
        XCTAssertTrue(model.playlistDownloads.running.isEmpty)
        XCTAssertEqual(model.playlist.first { $0.id == id }?.downloadState, "none")
    }
}
