import AxionActivity
import AxionKit
import Foundation

/// Pure rules behind the download Live Activity (iOS): which downloads count, the numbers and
/// lines the activity shows, how it ends, and when an update is worth sending. No ActivityKit
/// here, so it builds and is tested on every platform; `DownloadLiveActivity` (AxionMobile)
/// feeds the results to ActivityKit.
public enum DownloadActivityMapper {
    /// ActivityKit throttles updates; one a second is within its budget.
    public static let minimumInterval: TimeInterval = 1
    /// How long the final state ("Download Complete") stays on the Lock Screen.
    public static let finalLinger: TimeInterval = 4

    // MARK: Running state

    /// The content for the downloads now: nil when none is running or paused (the activity ends).
    /// Running downloads are counted; when only paused ones are left, those are shown as paused.
    public static func content(
        items: [DownloadItem], live: [Int64: DownloadLive], _ t: Localizer
    ) -> DownloadActivityContent? {
        let running = items.filter { $0.state == .running }
        let paused = items.filter { $0.state == .paused }
        let counted = running.isEmpty ? paused : running
        guard let newest = counted.first else { return nil }
        let isPaused = running.isEmpty

        let sized = counted.filter { $0.size > 0 }
        let total = sized.reduce(Int64(0)) { $0 + $1.size }
        let received = sized.reduce(Int64(0)) { $0 + min(max($1.received, 0), $1.size) }
        let fraction: Double? = total > 0 ? min(max(Double(received) / Double(total), 0), 1) : nil
        // Bytes shown when no size is known: what came in so far.
        let shownReceived = total > 0 ? received : counted.reduce(Int64(0)) { $0 + max($1.received, 0) }

        var eta: Double?
        if counted.count == 1, let seconds = live[newest.id]?.secondsLeft {
            eta = seconds
        } else if !isPaused {
            let speed = counted.reduce(0.0) { $0 + (live[$1.id]?.bytesPerSecond ?? 0) }
            let remaining = sized.reduce(Int64(0)) { $0 + max($1.size - $1.received, 0) }
            if speed > 1, remaining > 0 { eta = Double(remaining) / speed }
        }
        if isPaused { eta = nil }

        let title =
            counted.count == 1
            ? newest.fileName
            : t("{n} downloads").replacingOccurrences(of: "{n}", with: String(counted.count))

        let progress =
            total > 0
            ? t("{received} of {total}")
                .replacingOccurrences(of: "{received}", with: DownloadText.bytes(received))
                .replacingOccurrences(of: "{total}", with: DownloadText.bytes(total))
            : DownloadText.bytes(shownReceived)
        var parts: [String] = []
        if isPaused { parts.append(t("Paused")) }
        parts.append(progress)
        if let eta { parts.append(DownloadText.timeLeft(eta, t)) }

        return DownloadActivityContent(
            runningCount: running.count, fraction: fraction, fileName: newest.fileName,
            receivedBytes: shownReceived, totalBytes: total, etaSeconds: eta, paused: isPaused,
            phase: .downloading, title: title, detail: parts.joined(separator: " \u{00B7} "),
            actionTitle: isPaused ? t("Resume") : t("Pause"))
    }

    // MARK: Ending

    /// How the downloads the activity followed ended.
    public enum Outcome: Equatable, Sendable {
        case completed(count: Int, name: String, bytes: Int64)
        case failed(count: Int, name: String)
        /// Cancelled or removed: the activity disappears at once.
        case cancelled
    }

    /// The outcome of the downloads with these ids (the ones that ran while the activity was
    /// up), read from the list. One that finished wins over failed ones; one that is gone from
    /// the list counts as cancelled.
    public static func outcome(tracked: Set<Int64>, items: [DownloadItem]) -> Outcome {
        let ended = items.filter { tracked.contains($0.id) }
        let complete = ended.filter { $0.state == .complete }
        if let latest = complete.max(by: { $0.finished < $1.finished }) {
            let bytes = complete.reduce(Int64(0)) { $0 + max($1.size, 0) }
            return .completed(count: complete.count, name: latest.fileName, bytes: bytes)
        }
        let failed = ended.filter { $0.state == .failed }
        if let latest = failed.max(by: { $0.finished < $1.finished }) {
            return .failed(count: failed.count, name: latest.fileName)
        }
        return .cancelled
    }

    /// The last content the activity shows before it goes away; nil for `.cancelled`.
    public static func finalContent(_ outcome: Outcome, _ t: Localizer) -> DownloadActivityContent? {
        switch outcome {
        case .cancelled:
            return nil
        case .completed(let count, let name, let bytes):
            return DownloadActivityContent(
                runningCount: 0, fraction: 1, fileName: name, receivedBytes: bytes, totalBytes: bytes,
                etaSeconds: nil, paused: false, phase: .finished,
                title: count == 1 ? name : countTitle(count, t),
                detail: t("Download Complete") + " \u{00B7} " + DownloadText.bytes(bytes), actionTitle: "")
        case .failed(let count, let name):
            return DownloadActivityContent(
                runningCount: 0, fraction: nil, fileName: name, receivedBytes: 0, totalBytes: 0,
                etaSeconds: nil, paused: false, phase: .failed,
                title: count == 1 ? name : countTitle(count, t), detail: t("Download Failed"),
                actionTitle: "")
        }
    }

    private static func countTitle(_ count: Int, _ t: Localizer) -> String {
        t("{n} downloads").replacingOccurrences(of: "{n}", with: String(count))
    }

    // MARK: Throttling

    /// Whether `next` should be sent to the activity now. Identical content never; a change of
    /// what the layout shows (count, paused, file, phase, button) at once; progress alone at
    /// most every `minimumInterval` seconds, since ActivityKit throttles updates.
    public static func shouldUpdate(
        previous: DownloadActivityContent?, next: DownloadActivityContent, lastUpdate: Date?, now: Date,
        minimumInterval: TimeInterval = DownloadActivityMapper.minimumInterval
    ) -> Bool {
        guard let previous, let lastUpdate else { return true }
        if previous == next { return false }
        if previous.runningCount != next.runningCount || previous.paused != next.paused
            || previous.phase != next.phase || previous.title != next.title
            || previous.actionTitle != next.actionTitle
        {
            return true
        }
        return now.timeIntervalSince(lastUpdate) >= minimumInterval
    }
}
