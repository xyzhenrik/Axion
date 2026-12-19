import AxionKit
import Foundation
import Observation
import WebKit

#if canImport(UIKit)
    import UIKit
#endif

/// Downloads Playlist videos for offline use, as the desktop does (`playlist.auto_download`,
/// `playlist.directory`, `media.download_*`): the core's downloader (`axion-mediadl`: plain files,
/// HLS, DASH) runs off the main thread with the site's cookies, the page as the Referer and the
/// browser's user agent; the item's `dl_*` fields in the core's `playlist` table carry the state
/// (`queued`, `downloading`, `merging`, `done`, `failed`, `streaming`), so a row shows it and a
/// restart keeps it. Progress of the running ones is `fractions`.
///
/// A download ends when the app is suspended by the system (there is a short grace period); the
/// next launch puts it back to "not downloaded" and downloading again continues the pieces
/// already on disk.
@MainActor
@Observable
public final class PlaylistDownloadsController {
    /// 0-1 progress of the downloads that run and know it.
    public private(set) var fractions: [Int64: Double] = [:]
    /// The items that are queued or downloading right now.
    public private(set) var running: Set<Int64> = []

    @ObservationIgnored private let profile: AxionProfile?
    /// The profile's cookies (for sites that want a login).
    @ObservationIgnored public var cookies: () async -> [HTTPCookie] = { [] }
    /// The browser's user agent.
    @ObservationIgnored public var userAgent: () async -> String = { "" }
    /// The Playlist item with this id, as the model has it now (nil: it is gone).
    @ObservationIgnored public var item: (Int64) -> PlaylistItem? = { _ in nil }
    /// The core's state changed: the Playlist is read again.
    @ObservationIgnored public var onChange: () -> Void = {}
    @ObservationIgnored public var onError: (String) -> Void = { _ in }
    /// The languages for `Accept-Language`.
    @ObservationIgnored public var languages: () -> [String] = { Locale.preferredLanguages }
    /// Makes the task for a spec (tests bring their own network).
    @ObservationIgnored public var makeTask: (MediaDownloadSpec) -> MediaDownloadTask = {
        MediaDownloadTask(spec: $0)
    }

    /// A download in flight.
    private final class Flight {
        var task: MediaDownloadTask?
        var cancelled = false
        var watcher: Task<Void, Never>?
        #if canImport(UIKit)
            var background: UIBackgroundTaskIdentifier = .invalid
        #endif
    }

    @ObservationIgnored private var flights: [Int64: Flight] = [:]
    /// How often a running download's progress is read.
    static let progressInterval: Duration = .milliseconds(500)

    public init(profile: AxionProfile?) {
        self.profile = profile
    }

    // MARK: Start-up and rules

    /// At launch: downloads that were running are not any more; downloads that expired go.
    public func startUp() {
        guard let profile else { return }
        do {
            try profile.resetInterruptedPlaylistDownloads()
        } catch {
            onError(error.localizedDescription)
        }
        pruneExpired()
    }

    /// Deletes the downloaded files `playlist.keep_downloads_days` and
    /// `playlist.remove_watched_downloads` let go (the videos stay).
    public func pruneExpired() {
        guard let profile else { return }
        do {
            let expired = try profile.expiredPlaylistDownloads().filter { !running.contains($0) }
            for id in expired { try profile.deletePlaylistDownload(id: id) }
            if !expired.isEmpty { onChange() }
        } catch {
            onError(error.localizedDescription)
        }
    }

    /// A video was just added: it downloads by itself with `playlist.auto_download`.
    public func autoDownloadIfWanted(_ id: Int64) {
        guard let profile, profile.playlistAutoDownload() else { return }
        start(id)
    }

    // MARK: Files

    /// The downloaded file of `item` when it is there.
    public func localFile(of item: PlaylistItem) -> URL? {
        guard let profile else { return nil }
        return PlaylistDownloadLogic.localFile(of: item, directory: profile.playlistDownloadDirectory())
    }

    // MARK: Starting and stopping

    /// Downloads the item (a failed one goes on from its pieces).
    public func start(_ id: Int64) {
        guard let profile, flights[id] == nil else { return }
        let plan: ItemDownloadPlan
        do {
            plan = try profile.playlistDownloadPlan(id: id)
        } catch {
            onError(error.localizedDescription)
            return
        }
        switch plan {
        case .done:
            return
        case .unavailable(let note):
            record(id, state: .streaming, note: note)
            onChange()
        case .start(let spec):
            run(id, spec: spec)
        }
    }

    private func run(_ id: Int64, spec: MediaDownloadSpec) {
        let flight = Flight()
        flights[id] = flight
        running.insert(id)
        record(id, state: .queued)
        onChange()
        beginBackgroundGrace(flight)
        flight.watcher = Task { @MainActor [weak self] in
            guard let self else { return }
            var spec = spec
            spec.cookies = await self.cookies()
            spec.userAgent = await self.userAgent()
            spec.acceptLanguage = PlaylistDownloadLogic.acceptLanguage(self.languages())
            // Stopped while the cookies were fetched.
            if flight.cancelled {
                self.finish(id, flight, result: .failure(.cancelled))
                return
            }
            let task = self.makeTask(spec)
            flight.task = task
            let ticker = Task { @MainActor [weak self] in
                var shown = PlaylistDownloadState.queued
                while !Task.isCancelled {
                    try? await Task.sleep(for: Self.progressInterval)
                    guard let self, !Task.isCancelled else { return }
                    shown = self.follow(id, task.progress, shown: shown)
                }
            }
            // The download blocks its thread for as long as it runs: a thread of its own, not one
            // of the cooperative pool.
            let result = await withCheckedContinuation {
                (continuation: CheckedContinuation<Result<MediaDownloadResult, MediaDownloadFailure>, Never>) in
                DispatchQueue.global(qos: .utility).async {
                    do {
                        continuation.resume(returning: .success(try task.run()))
                    } catch let failure as MediaDownloadFailure {
                        continuation.resume(returning: .failure(failure))
                    } catch {
                        continuation.resume(returning: .failure(.failed(error.localizedDescription)))
                    }
                }
            }
            ticker.cancel()
            self.finish(id, flight, result: result)
        }
    }

    /// Takes a running download's progress over: the fraction, and the state when the phase
    /// changed (only then is the core written to). Returns the state shown now.
    func follow(_ id: Int64, _ progress: MediaDownloadProgress, shown: PlaylistDownloadState)
        -> PlaylistDownloadState
    {
        if let fraction = progress.fraction { fractions[id] = min(max(fraction, 0), 1) }
        let state: PlaylistDownloadState = progress.phase == .merging ? .merging : .downloading
        guard state != shown, progress.phase != .idle else { return shown }
        record(id, state: state)
        onChange()
        return state
    }

    private func finish(_ id: Int64, _ flight: Flight, result: Result<MediaDownloadResult, MediaDownloadFailure>) {
        flights[id] = nil
        running.remove(id)
        fractions[id] = nil
        endBackgroundGrace(flight)
        switch result {
        case .success(let out):
            if item(id) == nil {
                // Removed while it ran: its file is not wanted.
                try? FileManager.default.removeItem(atPath: out.path)
                return
            }
            record(id, state: .done, path: out.path, size: out.size, note: out.note)
        case .failure(let failure):
            record(id, state: PlaylistDownloadLogic.stateAfter(failure), note: failure.message)
        }
        onChange()
    }

    /// Stops the download of an item (one that still waits for the cookies too).
    public func cancel(_ id: Int64) {
        guard let flight = flights[id] else { return }
        flight.cancelled = true
        flight.task?.cancel()
    }

    /// Deletes the downloaded file of an item; it stays on the Playlist.
    public func deleteDownload(_ id: Int64) {
        cancel(id)
        guard let profile else { return }
        do {
            try profile.deletePlaylistDownload(id: id)
            onChange()
        } catch {
            onError(error.localizedDescription)
        }
    }

    private func record(_ id: Int64, state: PlaylistDownloadState, path: String = "", size: Int64 = 0, note: String = "") {
        do {
            try profile?.setPlaylistDownload(id: id, state: state.rawValue, path: path, size: size, note: note)
        } catch {
            onError(error.localizedDescription)
        }
    }

    // MARK: Staying alive a little in the background (iOS)

    private func beginBackgroundGrace(_ flight: Flight) {
        #if canImport(UIKit)
            flight.background = UIApplication.shared.beginBackgroundTask(withName: "AxionPlaylistDownload") {
                [weak flight] in
                // The system takes the time back: the download goes on only while the app runs.
                if let flight, flight.background != .invalid {
                    UIApplication.shared.endBackgroundTask(flight.background)
                    flight.background = .invalid
                }
            }
        #endif
    }

    private func endBackgroundGrace(_ flight: Flight) {
        #if canImport(UIKit)
            if flight.background != .invalid {
                UIApplication.shared.endBackgroundTask(flight.background)
                flight.background = .invalid
            }
        #endif
    }
}

/// The user agent of the pages (WebKit's own: a request for a video should look like the page's).
@MainActor
enum PageUserAgent {
    private static var cached: String?
    private static var probe: WKWebView?

    static func current() async -> String {
        if let cached { return cached }
        let web = probe ?? WKWebView(frame: .zero)
        probe = web
        let value = (try? await web.evaluateJavaScript("navigator.userAgent")) as? String ?? ""
        if !value.isEmpty {
            cached = value
            probe = nil
        }
        return value
    }
}
