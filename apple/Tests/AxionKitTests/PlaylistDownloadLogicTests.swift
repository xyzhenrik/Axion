@testable import AxionKit
import Foundation
import XCTest

/// The Playlist's download rules (pure logic): states, the row's menu and line, which file plays,
/// what a failure leaves behind, and the pieces of a download request.
final class PlaylistDownloadLogicTests: XCTestCase {
    private func item(
        state: String, path: String = "", size: Int64 = 0, note: String = "", media: String? = "https://e.org/a.mp4"
    ) -> PlaylistItem {
        PlaylistItem(
            id: 7, list: "Playlist", title: "Clip", pageURL: "https://e.org/watch", mediaURL: media, duration: 60,
            addedAt: Date(timeIntervalSince1970: 0), position: 0, watched: false, downloadState: state,
            downloadPath: path, downloadSize: size, downloadNote: note)
    }

    // MARK: State and menu

    func testTheCoreStatesAreRead() {
        XCTAssertEqual(PlaylistDownloadState(core: "downloading"), .downloading)
        XCTAssertEqual(PlaylistDownloadState(core: "streaming"), .streaming)
        XCTAssertEqual(PlaylistDownloadState(core: "something new"), .none)
        for running in ["queued", "downloading", "merging", "recording"] {
            XCTAssertTrue(PlaylistDownloadState(core: running).isRunning, running)
        }
        for idle in ["none", "done", "failed", "streaming"] {
            XCTAssertFalse(PlaylistDownloadState(core: idle).isRunning, idle)
        }
    }

    func testTheMenuOffersWhatTheStateAllows() {
        func actions(_ state: String, file: Bool = false) -> [PlaylistDownloadAction] {
            PlaylistDownloadLogic.actions(for: item(state: state), hasLocalFile: file)
        }
        XCTAssertEqual(actions("none"), [.download])
        XCTAssertEqual(actions("failed"), [.retry])
        XCTAssertEqual(actions("streaming"), [])
        XCTAssertEqual(actions("queued"), [.cancel])
        XCTAssertEqual(actions("downloading"), [.cancel])
        XCTAssertEqual(actions("merging"), [.cancel])
        XCTAssertEqual(actions("done", file: true), [.deleteDownload])
        // Done, but the file is gone (deleted in Files): downloadable again.
        XCTAssertEqual(actions("done", file: false), [.download])
    }

    func testTheRowSaysWhereTheDownloadIs() {
        func status(_ state: String, fraction: Double? = nil, size: Int64 = 0, file: Bool = false, note: String = "")
            -> PlaylistDownloadStatus
        {
            PlaylistDownloadLogic.status(
                of: item(state: state, size: size, note: note), fraction: fraction, hasLocalFile: file)
        }
        XCTAssertEqual(status("none"), .none)
        XCTAssertEqual(status("queued"), .queued)
        XCTAssertEqual(status("downloading"), .preparing)
        XCTAssertEqual(status("downloading", fraction: 0.4), .downloading(0.4))
        XCTAssertEqual(status("merging"), .merging)
        XCTAssertEqual(status("done", size: 5000, file: true), .done(5000))
        XCTAssertEqual(status("done", size: 5000, file: false), .none)
        XCTAssertEqual(status("failed", note: "offline"), .failed("offline"))
        XCTAssertEqual(status("streaming", note: "live"), .onlineOnly("live"))
    }

    func testOnlyDrmAndLiveStreamsStayOnlineOnly() {
        XCTAssertEqual(PlaylistDownloadLogic.stateAfter(.cancelled), .none)
        XCTAssertEqual(PlaylistDownloadLogic.stateAfter(.protected("drm")), .streaming)
        XCTAssertEqual(PlaylistDownloadLogic.stateAfter(.live("live")), .streaming)
        XCTAssertEqual(PlaylistDownloadLogic.stateAfter(.failed("offline")), .failed)
        XCTAssertTrue(MediaDownloadFailure.live("x").isOnlineOnly)
        XCTAssertFalse(MediaDownloadFailure.failed("x").isOnlineOnly)
        XCTAssertEqual(MediaDownloadFailure.cancelled.message, "")
    }

    // MARK: The file that plays

    func testTheStoredPathPlaysWhenItIsThere() {
        let video = item(state: "done", path: "/old/container/playlist/Clip.mp4")
        let folder = URL(fileURLWithPath: "/new/container/playlist", isDirectory: true)
        let there: (String) -> Bool = { $0 == "/old/container/playlist/Clip.mp4" }
        XCTAssertEqual(PlaylistDownloadLogic.localFile(of: video, directory: folder, fileExists: there)?.path,
                       "/old/container/playlist/Clip.mp4")
    }

    func testAMovedContainerFindsTheFileByItsName() {
        let video = item(state: "done", path: "/old/container/playlist/Clip.mp4")
        let folder = URL(fileURLWithPath: "/new/container/playlist", isDirectory: true)
        let moved: (String) -> Bool = { $0 == "/new/container/playlist/Clip.mp4" }
        XCTAssertEqual(PlaylistDownloadLogic.localFile(of: video, directory: folder, fileExists: moved)?.path,
                       "/new/container/playlist/Clip.mp4")
        XCTAssertNil(PlaylistDownloadLogic.localFile(of: video, directory: folder, fileExists: { _ in false }))
    }

    func testOnlyAFinishedDownloadHasAFile() {
        let folder = URL(fileURLWithPath: "/x", isDirectory: true)
        for state in ["none", "queued", "downloading", "merging", "failed", "streaming"] {
            let video = item(state: state, path: "/x/Clip.mp4")
            XCTAssertNil(PlaylistDownloadLogic.localFile(of: video, directory: folder, fileExists: { _ in true }), state)
        }
        XCTAssertNil(PlaylistDownloadLogic.localFile(of: item(state: "done"), directory: folder, fileExists: { _ in true }))
    }

    func testTheSystemPlayerTakesTheFamiliarContainersWithoutATrial() {
        for name in ["a.mp4", "a.M4V", "a.mov", "a.m4a", "a.mp3"] {
            XCTAssertTrue(PlaylistDownloadLogic.playsNatively(URL(fileURLWithPath: "/x/\(name)")), name)
        }
        for name in ["a.ts", "a.webm", "a.mkv"] {
            XCTAssertFalse(PlaylistDownloadLogic.playsNatively(URL(fileURLWithPath: "/x/\(name)")), name)
        }
    }

    // MARK: Pieces of a request

    func testAcceptLanguageKeepsTheOrderWithFallingWeights() {
        XCTAssertEqual(PlaylistDownloadLogic.acceptLanguage(["de-DE"]), "de-DE")
        XCTAssertEqual(PlaylistDownloadLogic.acceptLanguage(["de-DE", "en-US"]), "de-DE,en-US;q=0.9")
        XCTAssertEqual(
            PlaylistDownloadLogic.acceptLanguage(["de", "en", "fr", "it"]), "de,en;q=0.9,fr;q=0.8")
        XCTAssertEqual(PlaylistDownloadLogic.acceptLanguage([]), "")
    }

    func testCookiesGoToTheCoreWithTheirSameSiteRule() throws {
        func cookie(_ extra: [HTTPCookiePropertyKey: Any] = [:]) throws -> HTTPCookie {
            var properties: [HTTPCookiePropertyKey: Any] = [
                .name: "sid", .value: "abc", .domain: ".cdn.example", .path: "/",
            ]
            properties.merge(extra) { $1 }
            return try XCTUnwrap(HTTPCookie(properties: properties))
        }
        XCTAssertEqual(MediaDownloadSpec.sameSiteCode(try cookie()), 0)
        XCTAssertEqual(MediaDownloadSpec.sameSiteCode(try cookie([.sameSitePolicy: "lax"])), 2)
        XCTAssertEqual(MediaDownloadSpec.sameSiteCode(try cookie([.sameSitePolicy: "strict"])), 3)
    }

    func testProgressKeepsItsPhaseAndAnUnknownPhaseCountsAsDownloading() {
        XCTAssertEqual(MediaDownloadProgress.Phase(rawValue: "merging"), .merging)
        XCTAssertNil(MediaDownloadProgress.Phase(rawValue: "other"))
        XCTAssertEqual(MediaDownloadProgress().phase, .idle)
    }
}
