import AxionKit
import AxionUI
import Foundation
import XCTest

/// A page host without an engine: a load sets the address.
@MainActor
private final class PlaylistFakeHost: PageHost {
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
}
