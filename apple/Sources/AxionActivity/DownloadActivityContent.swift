import Foundation

/// What the download Live Activity shows: the dynamic part of `DownloadActivityAttributes`. A
/// plain value (no ActivityKit), so the app's mapping from the downloads list and its tests
/// build on every platform.
///
/// The texts (`title`, `detail`, `actionTitle`) are made by the app in the interface language,
/// so the widget extension needs no translation catalog of its own.
public struct DownloadActivityContent: Codable, Hashable, Sendable {
    public enum Phase: String, Codable, Hashable, Sendable {
        /// Downloads are running (or all of them are paused: `paused`).
        case downloading
        /// The final state of a finished download; the activity stays a few seconds.
        case finished
        /// The final state when the downloads failed.
        case failed
    }

    /// How many downloads are running.
    public var runningCount: Int
    /// 0...1 over the downloads whose size is known; nil while no size is known.
    public var fraction: Double?
    /// The newest running download's file name.
    public var fileName: String
    public var receivedBytes: Int64
    /// Bytes expected in all (0: unknown).
    public var totalBytes: Int64
    /// Seconds left at the current speed; nil when unknown.
    public var etaSeconds: Double?
    /// Every download is paused: the button resumes.
    public var paused: Bool
    public var phase: Phase
    /// The first line: the file name, or "3 downloads".
    public var title: String
    /// The second line: "12 MB of 45 MB · 4 min left", "Paused · 12 MB of 45 MB".
    public var detail: String
    /// The button's accessibility label ("Pause" or "Resume"); empty: no button.
    public var actionTitle: String

    public init(
        runningCount: Int, fraction: Double?, fileName: String, receivedBytes: Int64, totalBytes: Int64,
        etaSeconds: Double?, paused: Bool, phase: Phase = .downloading, title: String, detail: String,
        actionTitle: String
    ) {
        self.runningCount = runningCount
        self.fraction = fraction
        self.fileName = fileName
        self.receivedBytes = receivedBytes
        self.totalBytes = totalBytes
        self.etaSeconds = etaSeconds
        self.paused = paused
        self.phase = phase
        self.title = title
        self.detail = detail
        self.actionTitle = actionTitle
    }
}

/// How the pause button of the Live Activity reaches the app: its intent (compiled into the app
/// and the widget extension; the system runs a `LiveActivityIntent` in the app's process) posts
/// this notification, and the app's coordinator pauses or resumes the downloads.
public enum DownloadActivityBridge {
    public static let pauseRequested = Notification.Name("org.axionbrowser.downloads.pause-requested")
    /// `userInfo` key: a Bool, true to resume the paused downloads, false to pause the running ones.
    public static let resumeKey = "resume"
}
