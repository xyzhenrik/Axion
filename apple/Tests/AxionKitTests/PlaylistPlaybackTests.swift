import AxionKit
import Foundation
import XCTest

/// The Playlist's playback rules: which player an item goes to, the queue, resuming positions,
/// which page report counts, the cookies for the system's player (pure logic, no core).
final class PlaylistPlaybackTests: XCTestCase {
    private func item(
        _ id: Int64, media: String? = nil, page: String = "https://example.org/watch", duration: TimeInterval = 100,
        position: TimeInterval = 0, watched: Bool = false
    ) -> PlaylistItem {
        PlaylistItem(
            id: id, list: "Playlist", title: "Item \(id)", pageURL: page, mediaURL: media, duration: duration,
            addedAt: Date(timeIntervalSince1970: 0), position: position, watched: watched, downloadState: "none")
    }

    private func route(_ media: String?, page: String = "https://example.org/watch", mime: String? = nil)
        -> PlaybackRoute
    {
        MediaRouting.route(mediaURL: media, pageURL: page, mimeType: mime)
    }

    private func url(_ text: String) -> URL { URL(string: text)! }

    // MARK: Routing

    func testMediaFilesGoToTheSystemPlayerByExtension() {
        for ext in ["mp4", "m4v", "mov", "m3u8", "mp3", "m4a", "MP4"] {
            let media = "https://cdn.example.org/a/clip.\(ext)?token=1#t=5"
            XCTAssertEqual(route(media), .player(url(media)), ext)
        }
    }

    func testUncertainContainersAreProbed() {
        XCTAssertEqual(route("https://e.org/v.webm"), .probe(url("https://e.org/v.webm")))
        XCTAssertEqual(route("https://e.org/v.mkv"), .probe(url("https://e.org/v.mkv")))
        // No extension: the asset check decides.
        XCTAssertEqual(route("https://e.org/stream/42"), .probe(url("https://e.org/stream/42")))
    }

    func testTheMimeTypeDecidesWithoutAKnownExtension() {
        XCTAssertEqual(
            route("https://e.org/stream/42", mime: "video/mp4; codecs=avc1"), .player(url("https://e.org/stream/42")))
        XCTAssertEqual(route("https://e.org/s", mime: "application/x-mpegURL"), .player(url("https://e.org/s")))
        XCTAssertEqual(route("https://e.org/s", mime: "video/webm"), .probe(url("https://e.org/s")))
        // The extension wins over a wrong MIME type.
        XCTAssertEqual(route("https://e.org/v.mp4", mime: "text/html"), .player(url("https://e.org/v.mp4")))
    }

    func testPagesManifestsAndOddAddressesOpenThePage() {
        let page = url("https://example.org/watch")
        XCTAssertEqual(route(nil), .page(page))
        XCTAssertEqual(route("blob:https://example.org/1234"), .page(page))
        XCTAssertEqual(route("data:video/mp4;base64,AAAA"), .page(page))
        XCTAssertEqual(route("https://e.org/manifest.mpd"), .page(page))
        XCTAssertEqual(route("https://e.org/list.m3u"), .page(page))
        XCTAssertEqual(route("https://rr1.googlevideo.com/videoplayback?id=1"), .page(page))
        XCTAssertEqual(route("https://e.org/s", mime: "text/html"), .page(page))
        XCTAssertEqual(route("file:///tmp/a.mp4"), .page(page))
    }

    func testAPageThatIsTheFileItselfPlaysInThePlayer() {
        XCTAssertEqual(
            route(nil, page: "https://e.org/files/movie.mp4"), .player(url("https://e.org/files/movie.mp4")))
        // A page address without a media extension is a page, not a probe.
        XCTAssertEqual(route(nil, page: "https://e.org/files/movie"), .page(url("https://e.org/files/movie")))
        XCTAssertEqual(
            route("blob:https://e.org/1", page: "https://e.org/a.mp3"), .player(url("https://e.org/a.mp3")),
            "an unusable media address falls back to the page's address, which is a file")
    }

    // MARK: Queue

    func testQueueGoesForwardAndBackAndEnds() {
        var queue = PlaylistQueue(ids: [1, 2, 3])
        XCTAssertEqual(queue.following(ended: true), 1, "nothing plays: the first")
        queue.play(1)
        XCTAssertEqual(queue.following(ended: true), 2)
        queue.play(3)
        XCTAssertNil(queue.following(ended: true), "the list ends")
        XCTAssertEqual(queue.following(ended: false), 1, "a manual Next wraps around at the end (the desktop's Next)")
        XCTAssertTrue(queue.hasNext)
        XCTAssertEqual(queue.preceding(), 2)
        queue.play(1)
        XCTAssertEqual(queue.preceding(), 1, "before the first it is the first again")
        XCTAssertFalse(queue.hasPrevious)
        XCTAssertTrue(queue.hasNext)
    }

    func testRepeatAllWrapsAndRepeatOneReplaysOnlyWhenItEnds() {
        var queue = PlaylistQueue(ids: [1, 2, 3], current: 3, repeatMode: .all)
        XCTAssertEqual(queue.following(ended: true), 1)
        queue.repeatMode = .one
        XCTAssertEqual(queue.following(ended: true), 3, "the ending video plays again")
        queue.play(2)
        XCTAssertEqual(queue.following(ended: false), 3, "Next moves on even with Repeat One (the desktop does)")
        queue.play(3)
        XCTAssertEqual(queue.following(ended: false), 1, "and wraps at the end")
        queue.repeatMode = .off
        XCTAssertNil(queue.following(ended: true), "Repeat Off ends after the last video")
        XCTAssertEqual(queue.following(ended: false), 1)
        queue.play(1)
        XCTAssertEqual(queue.following(ended: false), 2)
    }

    func testShuffleAlsoPicksThePreviousVideoAtRandom() {
        let queue = PlaylistQueue(ids: [1, 2, 3, 4], current: 3, shuffle: true)
        for random in UInt64(0)..<20 {
            let previous = queue.preceding(random: random)
            XCTAssertNotNil(previous)
            XCTAssertNotEqual(previous, 3)
        }
        XCTAssertTrue(queue.hasPrevious)
        let alone = PlaylistQueue(ids: [7], current: 7, shuffle: true)
        XCTAssertEqual(alone.following(ended: false), 7, "Next on a single video starts it again")
        XCTAssertEqual(alone.preceding(), 7)
    }

    func testShuffleNeverPicksTheCurrentItem() {
        let queue = PlaylistQueue(ids: [1, 2, 3, 4], current: 2, shuffle: true)
        for random in UInt64(0)..<20 {
            let next = queue.following(ended: true, random: random)
            XCTAssertNotNil(next)
            XCTAssertNotEqual(next, 2)
        }
        let alone = PlaylistQueue(ids: [7], current: 7, shuffle: true)
        XCTAssertNil(alone.following(ended: true), "a single video with Repeat Off ends")
        XCTAssertEqual(PlaylistQueue(ids: [7], current: 7, shuffle: true, repeatMode: .all).following(ended: true), 7)
    }

    func testRemovingTheCurrentItemLetsTheNextOneMoveUp() {
        var queue = PlaylistQueue(ids: [1, 2, 3], current: 2)
        queue.update(ids: [1, 3])
        XCTAssertNil(queue.current)
        XCTAssertEqual(queue.following(ended: true), 3, "the item that took its place")
        XCTAssertEqual(queue.preceding(), 1)
        var last = PlaylistQueue(ids: [1, 2], current: 2)
        last.update(ids: [1])
        XCTAssertNil(last.following(ended: true))
        last.repeatMode = .all
        XCTAssertEqual(last.following(ended: true), 1)
    }

    func testReorderingKeepsThePlayingItem() {
        var queue = PlaylistQueue(ids: [1, 2, 3], current: 2)
        queue.update(ids: [3, 2, 1])
        XCTAssertEqual(queue.current, 2)
        XCTAssertEqual(queue.following(ended: true), 1)
        queue.play(99)
        XCTAssertEqual(queue.current, 2, "an item that is not queued cannot be played")
    }

    func testMovingRowsFollowsSwiftUIsConvention() {
        XCTAssertEqual(PlaylistOrdering.moving([1, 2, 3, 4], from: [0], to: 3), [2, 3, 1, 4])
        XCTAssertEqual(PlaylistOrdering.moving([1, 2, 3, 4], from: [3], to: 0), [4, 1, 2, 3])
        XCTAssertEqual(PlaylistOrdering.moving([1, 2, 3, 4], from: [0, 1], to: 4), [3, 4, 1, 2])
        XCTAssertEqual(PlaylistOrdering.moving([1, 2, 3, 4], from: [2], to: 4), [1, 2, 4, 3])
        XCTAssertEqual(PlaylistOrdering.moving([1, 2], from: [5], to: 0), [1, 2])
    }

    // MARK: Positions

    func testProgressMarksWatchedAndFinishedVideosStartOver() {
        let policy = PlaylistPolicy()
        XCTAssertEqual(PlaylistProgress.progress(time: 30, duration: 100, policy: policy).position, 30)
        XCTAssertFalse(PlaylistProgress.progress(time: 30, duration: 100, policy: policy).watched)
        let late = PlaylistProgress.progress(time: 95, duration: 100, policy: policy)
        XCTAssertTrue(late.watched)
        XCTAssertEqual(late.position, 95)
        let done = PlaylistProgress.progress(time: 100, duration: 100, policy: policy)
        XCTAssertTrue(done.watched)
        XCTAssertEqual(done.position, 0, "played to its last second: from the start next time")
        let unknown = PlaylistProgress.progress(time: 12, duration: 0, policy: policy)
        XCTAssertEqual(unknown.position, 12)
        XCTAssertFalse(unknown.watched)
        XCTAssertEqual(PlaylistProgress.progress(time: .nan, duration: 100, policy: policy).position, 0)
    }

    func testResumeRules() {
        var policy = PlaylistPolicy()
        XCTAssertEqual(PlaylistProgress.resumePosition(item(1, position: 40), policy: policy), 38, "2 s before")
        XCTAssertEqual(PlaylistProgress.resumePosition(item(1, position: 3), policy: policy), 0, "not worth it")
        XCTAssertEqual(PlaylistProgress.resumePosition(item(1, position: 95), policy: policy), 0, "finished")
        XCTAssertEqual(
            PlaylistProgress.resumePosition(item(1, position: 0, watched: true), policy: policy), 0)
        policy.resumePlayback = false
        XCTAssertEqual(PlaylistProgress.resumePosition(item(1, position: 40), policy: policy), 0, "switched off")
        policy.resumePlayback = true
        policy.minResumeSeconds = 30
        policy.resumeRewindSeconds = 10
        XCTAssertEqual(PlaylistProgress.resumePosition(item(1, position: 20), policy: policy), 0)
        XCTAssertEqual(PlaylistProgress.resumePosition(item(1, position: 40), policy: policy), 30)
    }

    func testFinishedMatchesTheDesktopsRule() {
        let policy = PlaylistPolicy()
        XCTAssertTrue(PlaylistProgress.isFinished(item(1, position: 90), policy: policy))
        XCTAssertFalse(PlaylistProgress.isFinished(item(1, position: 89), policy: policy))
        XCTAssertTrue(PlaylistProgress.isFinished(item(1, position: 0, watched: true), policy: policy))
        XCTAssertFalse(PlaylistProgress.isFinished(item(1, position: 50, watched: true), policy: policy))
        XCTAssertFalse(PlaylistProgress.isFinished(item(1, duration: 0, position: 50), policy: policy))
    }

    func testPolicyReadsTheKeysAndKeepsDefaults() {
        let values: [String: SchemaValue] = [
            "playlist.autoadvance": .bool(false), "playlist.watched_fraction": .float(0.5),
            "playlist.min_resume_seconds": .int(10), "playlist.resume_playback": .string("bad"),
        ]
        let policy = PlaylistPolicy { values[$0] }
        XCTAssertFalse(policy.autoAdvance)
        XCTAssertEqual(policy.watchedFraction, 0.5)
        XCTAssertEqual(policy.minResumeSeconds, 10)
        XCTAssertTrue(policy.resumePlayback, "a mistyped value keeps the default")
        XCTAssertEqual(policy.positionSaveSeconds, 5)
        XCTAssertEqual(policy.loadTimeoutSeconds, 45)
        XCTAssertEqual(PlaylistPolicy { _ in nil }, PlaylistPolicy())
    }

    func testChangingProgressKeepsTheRest() {
        let changed = item(4, media: "https://e.org/a.mp4", position: 1).with(position: 77, watched: true)
        XCTAssertEqual(changed.id, 4)
        XCTAssertEqual(changed.mediaURL, "https://e.org/a.mp4")
        XCTAssertEqual(changed.position, 77)
        XCTAssertTrue(changed.watched)
    }

    // MARK: Page reports

    func testAPageReportMustBeTheQueuedVideo() {
        let queued = item(1, media: "https://e.org/v.mp4", duration: 600)
        func report(src: String = "", duration: TimeInterval) -> PageVideoReport {
            PageVideoReport(src: src, currentTime: 1, duration: duration, ended: false)
        }
        XCTAssertTrue(report(duration: 601).isVideo(of: queued), "within 5 percent")
        XCTAssertTrue(report(duration: 625).isVideo(of: queued))
        XCTAssertFalse(report(duration: 15).isVideo(of: queued), "an advertisement")
        XCTAssertTrue(report(src: "https://e.org/v.mp4", duration: 15).isVideo(of: queued), "the same address")
        XCTAssertTrue(report(duration: 15).isVideo(of: item(2, duration: 0)), "no saved length: any")
        XCTAssertTrue(report(duration: 11).isVideo(of: item(3, duration: 10)), "at least 2 s of slack")
    }

    func testParsingAPageReport() {
        let body: [String: Any] = ["src": "https://e.org/v", "currentTime": 12.5, "duration": 60, "ended": true]
        let report = PageVideoReport.parse(body)
        XCTAssertEqual(report, PageVideoReport(src: "https://e.org/v", currentTime: 12.5, duration: 60, ended: true))
        XCTAssertNil(PageVideoReport.parse(["duration": Double.infinity, "currentTime": 1]))
        XCTAssertNil(PageVideoReport.parse(["duration": 0, "currentTime": 0]))
        XCTAssertNil(PageVideoReport.parse("nope"))
    }

    // MARK: Cookies

    private func cookie(
        _ domain: String, path: String = "/", secure: Bool = false, expires: Date? = nil, name: String = "c"
    ) -> HTTPCookie {
        var properties: [HTTPCookiePropertyKey: Any] = [
            .domain: domain, .path: path, .name: name, .value: "1",
        ]
        if secure { properties[.secure] = "TRUE" }
        if let expires { properties[.expires] = expires }
        return HTTPCookie(properties: properties)!
    }

    func testCookiesForTheMediaHostOnly() {
        let now = Date(timeIntervalSince1970: 1_000_000)
        let cookies = [
            cookie(".example.org", name: "a"), cookie("cdn.example.org", name: "b"),
            cookie("other.org", name: "c"), cookie("example.org", path: "/private", name: "d"),
            cookie("example.org", secure: true, name: "e"),
            cookie("example.org", expires: now.addingTimeInterval(-10), name: "f"),
            cookie("example.org", expires: now.addingTimeInterval(1000), name: "g"),
            cookie("badexample.org", name: "h"),
        ]
        let sent = PlaybackCookies.relevant(cookies, for: url("https://cdn.example.org/videos/a.mp4"), now: now)
        XCTAssertEqual(sent.map(\.name).sorted(), ["a", "b", "e", "g"])
        let plain = PlaybackCookies.relevant(cookies, for: url("http://cdn.example.org/videos/a.mp4"), now: now)
        XCTAssertEqual(plain.map(\.name).sorted(), ["a", "b", "g"], "a secure cookie never goes over http")
        let privatePath = PlaybackCookies.relevant(cookies, for: url("https://example.org/private/a.mp4"), now: now)
        XCTAssertTrue(privatePath.contains { $0.name == "d" })
    }

    // MARK: Order (playlist.sort, playlist.continue_on_top)

    private func dated(
        _ id: Int64, added: TimeInterval, played: TimeInterval? = nil, position: TimeInterval = 0,
        watched: Bool = false
    ) -> PlaylistItem {
        PlaylistItem(
            id: id, list: "Playlist", title: "Item \(id)", pageURL: "https://example.org/\(id)", mediaURL: nil,
            duration: 100, addedAt: Date(timeIntervalSince1970: added), position: position, watched: watched,
            downloadState: "none", playedAt: played.map { Date(timeIntervalSince1970: $0) })
    }

    private func order(_ items: [PlaylistItem], sort: PlaylistSort, onTop: Bool) -> [Int64] {
        var policy = PlaylistPolicy()
        policy.sort = sort
        policy.continueOnTop = onTop
        return PlaylistOrdering.order(items, policy: policy).map(\.id)
    }

    func testSortingNewestOldestAndCustomOrder() {
        // Stored (manual) order: 3, 1, 2.
        let items = [dated(3, added: 30), dated(1, added: 10), dated(2, added: 20)]
        XCTAssertEqual(order(items, sort: .newest, onTop: false), [3, 2, 1])
        XCTAssertEqual(order(items, sort: .oldest, onTop: false), [1, 2, 3])
        XCTAssertEqual(order(items, sort: .manual, onTop: false), [3, 1, 2], "the stored order")
        // Added in the same second: the later id counts as newer.
        let same = [dated(1, added: 5), dated(2, added: 5)]
        XCTAssertEqual(order(same, sort: .newest, onTop: false), [2, 1])
        XCTAssertEqual(order(same, sort: .oldest, onTop: false), [1, 2])
    }

    func testTheVideoToContinueWatchingGoesOnTop() {
        let items = [
            dated(3, added: 30), dated(2, added: 20, played: 500, position: 40), dated(1, added: 10, played: 900, position: 95),
        ]
        // 1 was played last but is finished (95 of 100 seconds): 2 continues.
        XCTAssertEqual(order(items, sort: .newest, onTop: true), [2, 3, 1])
        XCTAssertEqual(order(items, sort: .newest, onTop: false), [3, 2, 1], "switched off: only the sort")
        // The most recently played unfinished one wins.
        let two = [dated(3, added: 30, played: 100, position: 10), dated(2, added: 20, played: 700, position: 10)]
        XCTAssertEqual(order(two, sort: .newest, onTop: true), [2, 3])
        // Watched and reset to the start counts as finished; never played does not count at all.
        let watched = [dated(2, added: 20), dated(1, added: 10, played: 50, position: 0, watched: true)]
        XCTAssertEqual(order(watched, sort: .newest, onTop: true), [2, 1])
        // It stays where it is when it is first already, and it follows the sort below it.
        XCTAssertEqual(order(items, sort: .oldest, onTop: true), [2, 1, 3])
    }

    func testPolicyReadsSortAndContinueKeys() {
        let policy = PlaylistPolicy {
            switch $0 {
            case "playlist.sort": return .string("oldest")
            case "playlist.continue_on_top": return .bool(false)
            case "playlist.thumbnail_wait_seconds": return .float(3)
            default: return nil
            }
        }
        XCTAssertEqual(policy.sort, .oldest)
        XCTAssertFalse(policy.continueOnTop)
        XCTAssertEqual(policy.thumbnailWaitSeconds, 3)
        let defaults = PlaylistPolicy { _ in .string("sideways") }
        XCTAssertEqual(defaults.sort, .newest, "an unknown sort keeps the default")
        XCTAssertTrue(defaults.continueOnTop)
        XCTAssertEqual(defaults.thumbnailWaitSeconds, 8)
    }

    // MARK: Thumbnails and the final position

    func testThumbnailCandidatesAreTheDesktopsOrder() {
        let page = "https://video.example/watch/1"
        let urls = PlaylistThumbnailSource.candidates(
            poster: " /posters/p.jpg ",
            pageImages: ["https://cdn.example/og.jpg", "https://video.example/posters/p.jpg", "data:image/png;base64,AA", "",
                "ftp://x/y.png", "//cdn.example/twitter.jpg"],
            pageURL: page)
        XCTAssertEqual(
            urls.map(\.absoluteString),
            ["https://video.example/posters/p.jpg", "https://cdn.example/og.jpg", "https://cdn.example/twitter.jpg"],
            "the poster first, relative addresses resolved, no repeats, only http(s)")
        XCTAssertTrue(PlaylistThumbnailSource.candidates(poster: "", pageImages: [], pageURL: page).isEmpty)
    }

    func testOnlyPicturesAreAcceptedAsThumbnails() {
        XCTAssertTrue(PlaylistThumbnailSource.isPicture(status: 200, mimeType: "image/jpeg", byteCount: 5_000))
        XCTAssertTrue(PlaylistThumbnailSource.isPicture(status: 200, mimeType: nil, byteCount: 5_000))
        XCTAssertFalse(PlaylistThumbnailSource.isPicture(status: 404, mimeType: "image/jpeg", byteCount: 5_000))
        XCTAssertFalse(PlaylistThumbnailSource.isPicture(status: 200, mimeType: "text/html; charset=utf-8", byteCount: 5_000))
        XCTAssertFalse(PlaylistThumbnailSource.isPicture(status: 200, mimeType: "image/png", byteCount: 0))
        XCTAssertFalse(
            PlaylistThumbnailSource.isPicture(
                status: 200, mimeType: "image/png", byteCount: PlaylistThumbnailSource.maxBytes + 1))
        XCTAssertEqual(PlaylistThumbnailSource.parsePageImages(["https://a/b.jpg", 3, "x"]), ["https://a/b.jpg", "x"])
        XCTAssertEqual(PlaylistThumbnailSource.parsePageImages(nil), [])
    }

    func testAFinalReportIsReadFromTheScriptMessage() {
        let report = PageVideoReport.parse(
            ["src": "https://e.org/a.mp4", "currentTime": 33.5, "duration": 100.0, "ended": false, "final": true])
        XCTAssertEqual(report?.isFinal, true)
        XCTAssertEqual(report?.currentTime, 33.5)
        let plain = PageVideoReport.parse(["src": "", "currentTime": 1.0, "duration": 100.0])
        XCTAssertEqual(plain?.isFinal, false)
    }
}
