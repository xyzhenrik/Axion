import AxionKit
import AxionUI
import Foundation
import XCTest

/// A page host without an engine: a load sets the address.
@MainActor
private final class PlaylistFakeHost: PageHost {
    let view = PlatformView()
    private(set) var state = PageState()
    /// The media the page reports once it is loaded (for the Add to Playlist tests).
    private let media: PageMedia?
    init(media: PageMedia? = nil) { self.media = media }
    var onChange: ((PageState, _ finished: Bool) -> Void)?
    var onScroll: ((CGFloat) -> Void)?

    func load(_ url: URL) {
        state.url = url
        state.media = media
        state.medias = media.map { [$0] } ?? []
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

/// Playing the Playlist through pages (the part that needs no AVPlayer): the queue follows the
/// page video's end, positions are saved, reports of other videos are ignored.
@MainActor
final class PlaylistPlaybackModelTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("axion-ui-playlist-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private let first = "https://video.example/watch?v=1"
    private let second = "https://video.example/watch?v=2"
    private let third = "https://video.example/watch?v=3"

    /// A model whose Playlist has three page videos of 100 s (newest first: 3, 2, 1).
    private func makeModel() throws -> BrowserModel {
        let profile = try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
        for (title, page) in [("One", first), ("Two", second), ("Three", third)] {
            try profile.addPlaylistItem(title: title, pageURL: page, duration: 100)
        }
        let model = BrowserModel(profile: profile, makeHost: { PlaylistFakeHost() })
        model.reloadLibrary()
        return model
    }

    private func report(_ time: TimeInterval, duration: TimeInterval = 100, ended: Bool = false) -> PageVideoReport {
        PageVideoReport(src: "", currentTime: time, duration: duration, ended: ended)
    }

    func testPlayAllOpensTheFirstPageAndEndsAdvanceInTheSameTab() throws {
        let model = try makeModel()
        XCTAssertEqual(model.playlist.map(\.title), ["Three", "Two", "One"])
        XCTAssertTrue(model.playAllPlaylist(), "a page item opens a tab")
        let tabCount = model.tabs.count
        let tab = try XCTUnwrap(model.selectedTabID)
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, third)
        XCTAssertEqual(model.playlistQueue.current, model.playlist[0].id)

        // The first report (the video is there) only seeks; nothing is saved yet.
        model.handlePageVideo(report(0), in: tab)
        XCTAssertEqual(model.playlist[0].position, 0)
        model.handlePageVideo(report(40), in: tab)
        XCTAssertEqual(model.playlist[0].position, 40)
        XCTAssertFalse(model.playlist[0].watched)

        // An advertisement is not the item.
        model.handlePageVideo(report(15, duration: 15, ended: true), in: tab)
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, third)

        // The end saves "watched, from the start" and starts the next item in the same tab.
        model.handlePageVideo(report(100, ended: true), in: tab)
        XCTAssertEqual(model.playlist[0].position, 0)
        XCTAssertTrue(model.playlist[0].watched)
        XCTAssertEqual(model.selectedTabID, tab)
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, second)
        XCTAssertEqual(model.playlistPageTrack?.item, model.playlist[1].id)
        XCTAssertEqual(model.tabs.count, tabCount, "no tab was added")
    }

    func testAnEndReportedTwiceAdvancesOnce() throws {
        let model = try makeModel()
        model.playAllPlaylist()
        let tab = try XCTUnwrap(model.selectedTabID)
        model.handlePageVideo(report(0), in: tab)
        model.handlePageVideo(report(100, ended: true), in: tab)
        model.handlePageVideo(report(100, ended: true), in: tab)
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, second, "not the third item")
    }

    func testTheQueueEndsAfterTheLastItem() throws {
        let model = try makeModel()
        model.playPlaylistItem(model.playlist[2])
        let tab = try XCTUnwrap(model.selectedTabID)
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, first)
        model.handlePageVideo(report(0), in: tab)
        model.handlePageVideo(report(100, ended: true), in: tab)
        XCTAssertNil(model.playlistPageTrack, "nothing is tracked any more")
        XCTAssertNil(model.playlistQueue.current)
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, first)
    }

    func testAutoadvanceOffLeavesThePageAlone() throws {
        let model = try makeModel()
        model.applyPlaylistSettings { $0 == "playlist.autoadvance" ? .bool(false) : nil }
        model.playAllPlaylist()
        let tab = try XCTUnwrap(model.selectedTabID)
        model.handlePageVideo(report(0), in: tab)
        model.handlePageVideo(report(100, ended: true), in: tab)
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, third)
        XCTAssertTrue(model.playlist[0].watched, "the end is still saved")
    }

    func testResumingSeeksBeforeAnythingIsSaved() throws {
        let model = try makeModel()
        let item = model.playlist[0]
        try XCTUnwrap(model.profile).setPlaylistProgress(id: item.id, position: 50, watched: false)
        model.reloadLibrary()
        model.playPlaylistItem(model.playlist[0])
        let tab = try XCTUnwrap(model.selectedTabID)
        XCTAssertEqual(model.playlistPageTrack?.seekTo, 48, "2 s before where it stopped")
        XCTAssertEqual(model.playlistPageTrack?.seeked, false)
        // The video reports from its start before the seek: the saved 50 s stay.
        model.handlePageVideo(report(0), in: tab)
        XCTAssertEqual(model.playlist[0].position, 50)
        XCTAssertEqual(model.playlistPageTrack?.seeked, true)
    }

    func testWatchedFlagsAndReordering() throws {
        let model = try makeModel()
        // The video played last would be pulled to the top (continue watching); not in this test.
        model.applyPlaylistSettings { $0 == "playlist.continue_on_top" ? .bool(false) : nil }
        var becameManual = 0
        model.onPlaylistBecameManual = { becameManual += 1 }
        let ids = model.playlist.map(\.id)
        model.setPlaylistWatched(model.playlist[1], true)
        XCTAssertTrue(model.playlist[1].watched)
        model.setPlaylistWatched(model.playlist[1], false)
        XCTAssertFalse(model.playlist[1].watched)

        // The first row goes to the end.
        model.movePlaylistItems(from: [0], to: 3)
        XCTAssertEqual(model.playlist.map(\.id), [ids[1], ids[2], ids[0]])
        // The queue follows the new order and keeps its playing item.
        model.playAllPlaylist()
        XCTAssertEqual(model.playlistQueue.ids, [ids[1], ids[2], ids[0]])
        model.movePlaylistItems(from: [2], to: 0)
        XCTAssertEqual(model.playlistQueue.ids, [ids[0], ids[1], ids[2]])
        XCTAssertEqual(model.playlistQueue.current, ids[1])
        XCTAssertEqual(becameManual, 1, "the first move turned the sort to Custom Order, once")
        XCTAssertEqual(model.playlistPolicy.sort, .manual)
    }

    func testRemovingThePlayingItemStopsFollowingIt() throws {
        let model = try makeModel()
        model.playAllPlaylist()
        let playing = model.playlist[0]
        model.removePlaylistItem(playing)
        XCTAssertNil(model.playlistPageTrack)
        XCTAssertFalse(model.playlist.contains(where: { $0.id == playing.id }))
        XCTAssertEqual(model.playlistQueue.following(ended: false), model.playlist[0].id)
    }

    func testShuffleAndRepeatCycle() throws {
        let model = try makeModel()
        XCTAssertFalse(model.playlistQueue.shuffle)
        model.togglePlaylistShuffle()
        XCTAssertTrue(model.playlistQueue.shuffle)
        XCTAssertEqual(model.playlistQueue.repeatMode, .off)
        model.cyclePlaylistRepeat()
        XCTAssertEqual(model.playlistQueue.repeatMode, .all)
        model.cyclePlaylistRepeat()
        XCTAssertEqual(model.playlistQueue.repeatMode, .one)
        model.cyclePlaylistRepeat()
        XCTAssertEqual(model.playlistQueue.repeatMode, .off)
    }

    // MARK: As on the desktop: repeat, sort, thumbnails, final position

    func testNextMovesOnAndWrapsEvenWithRepeatOne() throws {
        let model = try makeModel()
        model.cyclePlaylistRepeat()
        model.cyclePlaylistRepeat()
        XCTAssertEqual(model.playlistQueue.repeatMode, .one)
        model.playPlaylistItem(model.playlist[2])
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, first)
        model.playNextInPlaylist()
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, third, "the last one's Next wraps to the first")
        model.playNextInPlaylist()
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, second, "Repeat One does not keep Next on the same video")
    }

    func testRepeatOneReplaysTheEndedVideoEvenWithAutoadvanceOff() throws {
        let model = try makeModel()
        model.applyPlaylistSettings { $0 == "playlist.autoadvance" ? .bool(false) : nil }
        model.cyclePlaylistRepeat()
        model.cyclePlaylistRepeat()
        model.playAllPlaylist()
        let tab = try XCTUnwrap(model.selectedTabID)
        let item = model.playlist[0].id
        model.handlePageVideo(report(0), in: tab)
        model.handlePageVideo(report(100, ended: true), in: tab)
        XCTAssertEqual(model.playlistPageTrack?.item, item, "the same video is followed again")
        XCTAssertEqual(model.playlistPageTrack?.ended, false)
        XCTAssertEqual(model.selectedTab?.page.url?.absoluteString, third)
    }

    func testTheSortAndContinueWatchingOrderTheList() throws {
        let model = try makeModel()
        model.applyPlaylistSettings { $0 == "playlist.sort" ? .string("oldest") : nil }
        XCTAssertEqual(model.playlist.map(\.title), ["One", "Two", "Three"])
        // Playing Two makes it the one to continue; the list shows that when it is read again.
        model.playPlaylistItem(model.playlist[1])
        XCTAssertEqual(model.playlist.map(\.title), ["One", "Two", "Three"], "the order holds while playing")
        model.reloadLibrary()
        XCTAssertEqual(model.playlist.map(\.title), ["Two", "One", "Three"])
        // Switching the rule off shows the plain sort at once.
        model.applyPlaylistSettings {
            switch $0 {
            case "playlist.sort": return .string("oldest")
            case "playlist.continue_on_top": return .bool(false)
            default: return nil
            }
        }
        XCTAssertEqual(model.playlist.map(\.title), ["One", "Two", "Three"])
        model.applyPlaylistSettings { $0 == "playlist.continue_on_top" ? .bool(false) : nil }
        XCTAssertEqual(model.playlist.map(\.title), ["Three", "Two", "One"], "newest is the default sort")
    }

    func testTheLastPositionIsSavedWhenThePageIsLeft() throws {
        let model = try makeModel()
        model.playAllPlaylist()
        let tab = try XCTUnwrap(model.selectedTabID)
        let id = model.playlist[0].id
        // Left before the video reported itself: nothing is saved (the saved position stays).
        model.handlePageVideo(PageVideoReport(src: "", currentTime: 0, duration: 100, ended: false, isFinal: true), in: tab)
        XCTAssertEqual(model.playlist[0].position, 0)
        model.handlePageVideo(report(0), in: tab)
        model.handlePageVideo(report(20), in: tab)
        model.handlePageVideo(
            PageVideoReport(src: "", currentTime: 37, duration: 100, ended: false, isFinal: true), in: tab)
        XCTAssertEqual(model.playlist.first(where: { $0.id == id })?.position, 37)
        XCTAssertNotNil(model.playlistPageTrack, "leaving a page does not end the queue")
        // Closing the tab stops following it.
        model.close(tab)
        XCTAssertNil(model.playlistPageTrack)
    }

    /// A 1 x 1 PNG.
    private static let png = Data(
        base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")!

    private func emptyModel(media: PageMedia) throws -> BrowserModel {
        let profile = try AxionProfile(
            profileDirectory: directory.appendingPathComponent("profile"),
            configDirectory: directory.appendingPathComponent("config"))
        let model = BrowserModel(profile: profile, makeHost: { PlaylistFakeHost(media: media) })
        model.playlistCookieProvider = { [] }
        return model
    }

    func testAddingAVideoFetchesItsPosterAndTheCoreKeepsIt() async throws {
        let poster = "https://cdn.example/poster.png"
        let model = try emptyModel(media: PageMedia(src: "https://cdn.example/v.mp4", duration: 60, poster: poster))
        var asked: [(url: URL, referer: URL?)] = []
        model.playlistImageFetcher = { url, referer, _ in
            asked.append((url, referer))
            return Self.png
        }
        model.newTab(url: URL(string: first)!)
        XCTAssertTrue(model.canAddSelectedToPlaylist)
        model.addSelectedToPlaylist()
        XCTAssertEqual(model.playlist.count, 1)
        for _ in 0..<300 where model.playlist.first?.thumbnailPath.isEmpty ?? true {
            try await Task.sleep(nanoseconds: 10_000_000)
        }
        let path = try XCTUnwrap(model.playlist.first?.thumbnailPath)
        XCTAssertFalse(path.isEmpty, "the row shows the real thumbnail")
        XCTAssertTrue(FileManager.default.fileExists(atPath: path))
        XCTAssertEqual(asked.map(\.url.absoluteString), [poster])
        XCTAssertEqual(asked.first?.referer?.absoluteString, first, "the page is the referer")
        XCTAssertNil(model.errorMessage)
    }

    func testABrokenPictureLeavesTheItemWithoutAThumbnail() async throws {
        let model = try emptyModel(
            media: PageMedia(src: "https://cdn.example/v.mp4", duration: 60, poster: "https://cdn.example/poster.png"))
        var asked = 0
        model.playlistImageFetcher = { _, _, _ in
            asked += 1
            return Data("<html>not a picture</html>".utf8)
        }
        model.newTab(url: URL(string: first)!)
        model.addSelectedToPlaylist()
        for _ in 0..<300 where asked == 0 { try await Task.sleep(nanoseconds: 10_000_000) }
        try await Task.sleep(nanoseconds: 100_000_000)
        XCTAssertEqual(asked, 1)
        XCTAssertEqual(model.playlist.first?.thumbnailPath, "", "the row falls back to the site's icon")
        XCTAssertNil(model.errorMessage, "a missing thumbnail is no error")
    }
}
