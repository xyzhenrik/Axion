import Foundation

// The Playlist's downloads, pure rules (the desktop's states, `crates/axion-app/src/playlist.rs`):
// which state an item is in, what its context menu offers, which file plays, what the row says.

/// The core's download state of a Playlist item.
public enum PlaylistDownloadState: String, Sendable {
    case none
    case queued
    case downloading
    case merging
    /// Saved while the video plays (the desktop; never set by the Apple apps).
    case recording
    case done
    case failed
    /// A stream that can only be watched online (DRM, live, assembled by the page).
    case streaming

    /// An unknown word is "none" (a newer core may add states).
    public init(core: String) {
        self = Self(rawValue: core) ?? .none
    }

    /// The download is queued or in progress.
    public var isRunning: Bool {
        switch self {
        case .queued, .downloading, .merging, .recording: return true
        default: return false
        }
    }
}

/// What the Playlist row's menu offers for downloads.
public enum PlaylistDownloadAction: Hashable, Sendable {
    case download
    /// A failed download once more (continues where it stopped).
    case retry
    case cancel
    /// Deletes the downloaded file; the video stays on the Playlist.
    case deleteDownload
}

/// What the row says about the download.
public enum PlaylistDownloadStatus: Equatable, Sendable {
    /// Nothing to say (not downloaded).
    case none
    case queued
    case preparing
    /// 0-1 when known.
    case downloading(Double?)
    case merging
    /// The file's size in bytes.
    case done(Int64)
    case failed(String)
    /// Online only, with the reason.
    case onlineOnly(String)
}

public enum PlaylistDownloadLogic {
    /// The state of `item`.
    public static func state(of item: PlaylistItem) -> PlaylistDownloadState {
        PlaylistDownloadState(core: item.downloadState)
    }

    /// The downloaded file of `item`: the path the core stored when the file is there, else the
    /// same file name in `directory` (the app's container can move between updates, which
    /// changes the absolute path), else nil.
    public static func localFile(
        of item: PlaylistItem, directory: URL,
        fileExists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }
    ) -> URL? {
        guard state(of: item) == .done, !item.downloadPath.isEmpty else { return nil }
        if fileExists(item.downloadPath) { return URL(fileURLWithPath: item.downloadPath) }
        let name = (item.downloadPath as NSString).lastPathComponent
        guard !name.isEmpty else { return nil }
        let moved = directory.appendingPathComponent(name)
        return fileExists(moved.path) ? moved : nil
    }

    /// The download entries of the row's menu, in order.
    public static func actions(for item: PlaylistItem, hasLocalFile: Bool) -> [PlaylistDownloadAction] {
        switch state(of: item) {
        case .none: return [.download]
        case .failed: return [.retry]
        case .streaming: return []
        case .queued, .downloading, .merging, .recording: return [.cancel]
        // The file went (cleared by the system, deleted in Files): download it again.
        case .done: return hasLocalFile ? [.deleteDownload] : [.download]
        }
    }

    /// What the row's detail line says. `fraction` is the live progress of a running download.
    public static func status(of item: PlaylistItem, fraction: Double?, hasLocalFile: Bool) -> PlaylistDownloadStatus {
        switch state(of: item) {
        case .none: return .none
        case .queued: return .queued
        case .downloading, .recording: return fraction == nil && item.downloadSize == 0 ? .preparing : .downloading(fraction)
        case .merging: return .merging
        case .done: return hasLocalFile ? .done(item.downloadSize) : .none
        case .failed: return .failed(item.downloadNote)
        case .streaming: return .onlineOnly(item.downloadNote)
        }
    }

    /// The state a failed download leaves the item in: DRM and live streams are online only,
    /// anything else may be tried again.
    public static func stateAfter(_ failure: MediaDownloadFailure) -> PlaylistDownloadState {
        switch failure {
        case .cancelled: return .none
        case .protected, .live: return .streaming
        case .failed: return .failed
        }
    }

    /// Whether AVFoundation plays a downloaded file by its name without a trial (an MPEG-TS
    /// join, `.ts`, is tried first: it often does not play).
    public static func playsNatively(_ file: URL) -> Bool {
        ["mp4", "m4v", "mov", "m4a", "mp3", "aac", "wav", "caf"].contains(file.pathExtension.lowercased())
    }

    /// "12.4 MB" for the row.
    public static func sizeText(_ bytes: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: max(bytes, 0), countStyle: .file)
    }

    /// The `Accept-Language` value for the user's preferred languages ("de-DE,de;q=0.9,en;q=0.8").
    public static func acceptLanguage(_ languages: [String], limit: Int = 3) -> String {
        languages.prefix(limit).enumerated().map { index, tag in
            index == 0 ? tag : "\(tag);q=\(String(format: "%.1f", max(1.0 - Double(index) * 0.1, 0.1)))"
        }.joined(separator: ",")
    }
}
