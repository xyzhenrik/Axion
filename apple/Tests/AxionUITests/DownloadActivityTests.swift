import AxionActivity
import AxionKit
import AxionUI
import Foundation
import XCTest

private func activityItem(
    _ id: Int64, _ name: String, _ state: DownloadState, size: Int64, received: Int64,
    finished: TimeInterval = 0
) -> DownloadItem {
    DownloadItem(
        id: id, url: "https://example.com/" + name, path: "/tmp/" + name, fileName: name,
        mimeType: "application/octet-stream", size: size, state: state,
        finished: Date(timeIntervalSince1970: finished), note: "", received: received)
}

/// The Live Activity's pure rules: the mapping from the downloads list to the activity's
/// content, how it ends, and the throttling of updates. No ActivityKit.
final class DownloadActivityTests: XCTestCase {
    private let en = Localizer(language: "en")
    private let mb: Int64 = 1_000_000

    // MARK: Mapping

    func testNoRunningOrPausedDownloadMeansNoActivity() {
        let items = [
            activityItem(1, "a.zip", .complete, size: 10 * mb, received: 10 * mb),
            activityItem(2, "b.zip", .failed, size: 10 * mb, received: 2 * mb),
            activityItem(3, "c.zip", .cancelled, size: 10 * mb, received: 0),
        ]
        XCTAssertNil(DownloadActivityMapper.content(items: items, live: [:], en))
        XCTAssertNil(DownloadActivityMapper.content(items: [], live: [:], en))
    }

    func testOneRunningDownloadShowsItsNameFractionAndTimeLeft() throws {
        let items = [activityItem(1, "movie.mp4", .running, size: 100 * mb, received: 25 * mb)]
        let live = [Int64(1): DownloadLive(bytesPerSecond: 1_000_000, secondsLeft: 150)]
        let content = try XCTUnwrap(DownloadActivityMapper.content(items: items, live: live, en))
        XCTAssertEqual(content.title, "movie.mp4")
        XCTAssertEqual(content.fileName, "movie.mp4")
        XCTAssertEqual(content.runningCount, 1)
        XCTAssertEqual(try XCTUnwrap(content.fraction), 0.25, accuracy: 0.0001)
        XCTAssertEqual(content.receivedBytes, 25 * mb)
        XCTAssertEqual(content.totalBytes, 100 * mb)
        XCTAssertEqual(content.etaSeconds, 150)
        XCTAssertFalse(content.paused)
        XCTAssertEqual(content.phase, .downloading)
        XCTAssertEqual(content.actionTitle, "Pause")
        XCTAssertTrue(content.detail.contains("of"), content.detail)
        XCTAssertTrue(content.detail.hasSuffix("3 min left"), content.detail)
    }

    func testSeveralRunningDownloadsAreOneActivityWithACountAndOverallFraction() throws {
        let items = [
            activityItem(1, "a.zip", .running, size: 100 * mb, received: 50 * mb),
            activityItem(2, "b.zip", .running, size: 300 * mb, received: 50 * mb),
            activityItem(3, "done.zip", .complete, size: 10 * mb, received: 10 * mb),
        ]
        let live = [
            Int64(1): DownloadLive(bytesPerSecond: 1_000_000, secondsLeft: 50),
            Int64(2): DownloadLive(bytesPerSecond: 1_000_000, secondsLeft: 250),
        ]
        let content = try XCTUnwrap(DownloadActivityMapper.content(items: items, live: live, en))
        XCTAssertEqual(content.title, "2 downloads")
        XCTAssertEqual(content.runningCount, 2)
        XCTAssertEqual(try XCTUnwrap(content.fraction), 0.25, accuracy: 0.0001)
        XCTAssertEqual(content.fileName, "a.zip")
        // 300 MB left at 2 MB/s in all.
        XCTAssertEqual(try XCTUnwrap(content.etaSeconds), 150, accuracy: 0.001)
    }

    func testUnknownSizeGivesNoFractionAndNoRemainingTime() throws {
        let items = [activityItem(1, "stream.bin", .running, size: 0, received: 3 * mb)]
        let live = [Int64(1): DownloadLive(bytesPerSecond: 500_000, secondsLeft: nil)]
        let content = try XCTUnwrap(DownloadActivityMapper.content(items: items, live: live, en))
        XCTAssertNil(content.fraction)
        XCTAssertNil(content.etaSeconds)
        XCTAssertEqual(content.totalBytes, 0)
        XCTAssertEqual(content.receivedBytes, 3 * mb)
        XCTAssertFalse(content.detail.contains(" of "), content.detail)
    }

    func testOnlyPausedDownloadsShowAsPausedWithAResumeButton() throws {
        let items = [
            activityItem(1, "a.zip", .paused, size: 100 * mb, received: 40 * mb),
            activityItem(2, "done.zip", .complete, size: 10 * mb, received: 10 * mb),
        ]
        let content = try XCTUnwrap(DownloadActivityMapper.content(items: items, live: [:], en))
        XCTAssertTrue(content.paused)
        XCTAssertEqual(content.runningCount, 0)
        XCTAssertEqual(content.actionTitle, "Resume")
        XCTAssertNil(content.etaSeconds)
        XCTAssertEqual(try XCTUnwrap(content.fraction), 0.4, accuracy: 0.0001)
        XCTAssertTrue(content.detail.hasPrefix("Paused"), content.detail)
    }

    func testRunningDownloadsWinOverPausedOnes() throws {
        let items = [
            activityItem(1, "paused.zip", .paused, size: 100 * mb, received: 90 * mb),
            activityItem(2, "go.zip", .running, size: 100 * mb, received: 10 * mb),
        ]
        let content = try XCTUnwrap(DownloadActivityMapper.content(items: items, live: [:], en))
        XCTAssertFalse(content.paused)
        XCTAssertEqual(content.title, "go.zip")
        XCTAssertEqual(try XCTUnwrap(content.fraction), 0.1, accuracy: 0.0001)
    }

    func testContentSurvivesAnEncodeDecodeRound() throws {
        let items = [activityItem(1, "a.zip", .running, size: 10 * mb, received: 2 * mb)]
        let content = try XCTUnwrap(DownloadActivityMapper.content(items: items, live: [:], en))
        let data = try JSONEncoder().encode(content)
        XCTAssertEqual(try JSONDecoder().decode(DownloadActivityContent.self, from: data), content)
    }

    // MARK: Ending

    func testAFinishedDownloadEndsWithTheFinishedState() throws {
        let items = [
            activityItem(1, "a.zip", .complete, size: 10 * mb, received: 10 * mb, finished: 100),
            activityItem(9, "old.zip", .complete, size: 5 * mb, received: 5 * mb, finished: 1),
        ]
        let outcome = DownloadActivityMapper.outcome(tracked: [1], items: items)
        XCTAssertEqual(outcome, .completed(count: 1, name: "a.zip", bytes: 10 * mb))
        let final = try XCTUnwrap(DownloadActivityMapper.finalContent(outcome, en))
        XCTAssertEqual(final.phase, .finished)
        XCTAssertEqual(final.title, "a.zip")
        XCTAssertEqual(final.fraction, 1)
        XCTAssertTrue(final.detail.hasPrefix("Download Complete"), final.detail)
        XCTAssertTrue(final.actionTitle.isEmpty)
    }

    func testSeveralFinishedDownloadsAreCounted() throws {
        let items = [
            activityItem(1, "a.zip", .complete, size: 10 * mb, received: 10 * mb, finished: 100),
            activityItem(2, "b.zip", .complete, size: 20 * mb, received: 20 * mb, finished: 200),
        ]
        let outcome = DownloadActivityMapper.outcome(tracked: [1, 2], items: items)
        XCTAssertEqual(outcome, .completed(count: 2, name: "b.zip", bytes: 30 * mb))
        XCTAssertEqual(DownloadActivityMapper.finalContent(outcome, en)?.title, "2 downloads")
    }

    func testAFailureEndsWithTheFailedStateUnlessSomethingFinished() throws {
        let failedOnly = [activityItem(1, "a.zip", .failed, size: 10 * mb, received: 1 * mb, finished: 5)]
        let outcome = DownloadActivityMapper.outcome(tracked: [1], items: failedOnly)
        XCTAssertEqual(outcome, .failed(count: 1, name: "a.zip"))
        XCTAssertEqual(DownloadActivityMapper.finalContent(outcome, en)?.phase, .failed)

        let mixed =
            failedOnly + [activityItem(2, "b.zip", .complete, size: 1 * mb, received: 1 * mb, finished: 6)]
        XCTAssertEqual(
            DownloadActivityMapper.outcome(tracked: [1, 2], items: mixed),
            .completed(count: 1, name: "b.zip", bytes: 1 * mb))
    }

    func testCancelledOrRemovedDownloadsEndTheActivityAtOnce() {
        let cancelled = [activityItem(1, "a.zip", .cancelled, size: 10 * mb, received: 0, finished: 5)]
        XCTAssertEqual(DownloadActivityMapper.outcome(tracked: [1], items: cancelled), .cancelled)
        XCTAssertEqual(DownloadActivityMapper.outcome(tracked: [1], items: []), .cancelled)
        XCTAssertNil(DownloadActivityMapper.finalContent(.cancelled, en))
        // A finished download that the activity never followed does not count.
        let other = [activityItem(7, "x.zip", .complete, size: 1 * mb, received: 1 * mb, finished: 9)]
        XCTAssertEqual(DownloadActivityMapper.outcome(tracked: [1], items: other), .cancelled)
    }

    // MARK: Throttling

    private func progress(_ received: Int64, running: Int = 1, paused: Bool = false) -> DownloadActivityContent {
        DownloadActivityContent(
            runningCount: running, fraction: Double(received) / 100, fileName: "a.zip",
            receivedBytes: received, totalBytes: 100, etaSeconds: nil, paused: paused,
            title: "a.zip", detail: "\(received) of 100", actionTitle: paused ? "Resume" : "Pause")
    }

    func testTheFirstContentIsAlwaysSent() {
        XCTAssertTrue(
            DownloadActivityMapper.shouldUpdate(
                previous: nil, next: progress(1), lastUpdate: nil, now: Date()))
    }

    func testIdenticalContentIsNeverSent() {
        let now = Date()
        XCTAssertFalse(
            DownloadActivityMapper.shouldUpdate(
                previous: progress(5), next: progress(5), lastUpdate: now.addingTimeInterval(-60), now: now))
    }

    func testProgressAloneIsSentAtMostOncePerInterval() {
        let now = Date()
        XCTAssertFalse(
            DownloadActivityMapper.shouldUpdate(
                previous: progress(5), next: progress(6), lastUpdate: now.addingTimeInterval(-0.4), now: now))
        XCTAssertTrue(
            DownloadActivityMapper.shouldUpdate(
                previous: progress(5), next: progress(6), lastUpdate: now.addingTimeInterval(-1.1), now: now))
        XCTAssertTrue(
            DownloadActivityMapper.shouldUpdate(
                previous: progress(5), next: progress(6), lastUpdate: now.addingTimeInterval(-3), now: now,
                minimumInterval: 2))
        XCTAssertFalse(
            DownloadActivityMapper.shouldUpdate(
                previous: progress(5), next: progress(6), lastUpdate: now.addingTimeInterval(-1.5), now: now,
                minimumInterval: 2))
    }

    func testAChangeOfTheLayoutIsSentAtOnce() {
        let now = Date()
        let justNow = now.addingTimeInterval(-0.1)
        XCTAssertTrue(
            DownloadActivityMapper.shouldUpdate(
                previous: progress(5), next: progress(5, paused: true), lastUpdate: justNow, now: now))
        XCTAssertTrue(
            DownloadActivityMapper.shouldUpdate(
                previous: progress(5), next: progress(5, running: 2), lastUpdate: justNow, now: now))
    }
}
