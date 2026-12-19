import AVFoundation
import AxionKit
import Foundation
import MediaPlayer
import Observation

/// Plays Playlist items that are plain media files or streams in the system's player: one
/// `AVPlayer`, shown by `AVPlayerViewController` (iPhone, iPad) or `AVPlayerView` (Mac) with the
/// system controls, Picture in Picture and AirPlay (`PlaylistPlayerViews.swift`). It follows the
/// `[playlist]` rules (`PlaylistPolicy`): saves the position while playing, reports the end, gives up on a
/// video that does not load. On the iPhone and iPad the audio session is `.playback` (with
/// `UIBackgroundModes: audio` the sound goes on with the screen off), and the lock screen's and
/// Control Center's Now Playing card has Play, Pause, Next and Previous.
///
/// The queue is not here: `BrowserModel` (`BrowserModel+Playlist.swift`) owns it, and answers
/// `onEnded` and `onSkip`.
@MainActor
@Observable
public final class PlaylistPlayer {
    /// The one player (the views show it).
    @ObservationIgnored public let player = AVPlayer()
    /// The item loaded or playing now; nil when nothing is.
    public private(set) var item: PlaylistItem?
    /// The player's window (sheet or full screen cover) is shown.
    public var isPresented = false
    /// The item has a picture (an audio file shows the system's audio controls only).
    public private(set) var hasVideo = false
    /// Picture in Picture is on (set by the views): closing the window then keeps the video playing.
    public var isPictureInPictureActive = false
    /// The playlist keys, set by the model.
    @ObservationIgnored public var policy = PlaylistPolicy()

    /// Where playback stopped (item id, seconds, watched): the model writes it to the profile.
    @ObservationIgnored public var onProgress: ((Int64, TimeInterval, Bool) -> Void)?
    /// The item played to its end (its progress is saved): the model starts the next one.
    @ObservationIgnored public var onEnded: (() -> Void)?
    /// The item could not be loaded (or timed out): the model opens its page instead.
    @ObservationIgnored public var onFailed: ((PlaylistItem) -> Void)?
    /// Next (`true`) or Previous (`false`) from the Now Playing card.
    @ObservationIgnored public var onSkip: ((Bool) -> Void)?

    /// Bumped by every `play` and `stop`; a late callback of an older load is ignored.
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var isReady = false
    @ObservationIgnored private var statusObservation: NSKeyValueObservation?
    @ObservationIgnored private var rateObservation: NSKeyValueObservation?
    @ObservationIgnored private var endObserver: NSObjectProtocol?
    @ObservationIgnored private var timeObserver: Any?
    @ObservationIgnored private var timeoutTask: Task<Void, Never>?
    @ObservationIgnored private var remoteTargets: [(command: MPRemoteCommand, token: Any)] = []
    @ObservationIgnored private var artwork: MPMediaItemArtwork?

    public init() {}

    // MARK: Playing

    /// Plays `item`'s media at `url`, from `start` seconds. `probe`: the address may not be
    /// playable (checked first). `referer` and `cookies` (the site's, from the web view) go with
    /// the requests. `canSkipForward` / `canSkipBack` enable the Now Playing card's buttons.
    public func play(
        _ item: PlaylistItem, url: URL, probe: Bool, referer: URL?, cookies: [HTTPCookie], start: TimeInterval,
        canSkipForward: Bool, canSkipBack: Bool
    ) {
        saveProgress()
        cancelLoad()
        generation += 1
        let current = generation
        self.item = item
        isPresented = true
        hasVideo = false
        isReady = false
        artwork = Self.artwork(of: item)
        configureAudioSession()
        installRemoteCommands()
        setSkipAvailability(forward: canSkipForward, back: canSkipBack)
        publishNowPlaying()

        var options: [String: Any] = [:]
        if let referer {
            // The key is not in the headers of the SDK but AVFoundation reads it.
            options["AVURLAssetHTTPHeaderFieldsKey"] = ["Referer": referer.absoluteString]
        }
        let relevant = PlaybackCookies.relevant(cookies, for: url)
        if !relevant.isEmpty { options[AVURLAssetHTTPCookiesKey] = relevant }
        let asset = AVURLAsset(url: url, options: options.isEmpty ? nil : options)

        if policy.loadTimeoutSeconds > 0 {
            let seconds = policy.loadTimeoutSeconds
            timeoutTask = Task { [weak self] in
                try? await Task.sleep(for: .seconds(seconds))
                guard !Task.isCancelled else { return }
                self?.timedOut(current)
            }
        }
        Task { [weak self] in
            if probe {
                let playable = (try? await asset.load(.isPlayable)) ?? false
                guard let self, self.generation == current else { return }
                if !playable {
                    self.fail(current)
                    return
                }
            }
            guard let self, self.generation == current else { return }
            self.begin(asset, start: start, generation: current)
        }
    }

    /// Starts the player item once the asset is known to be playable.
    private func begin(_ asset: AVURLAsset, start: TimeInterval, generation current: Int) {
        let playerItem = AVPlayerItem(asset: asset)
        statusObservation = playerItem.observe(\.status, options: [.new]) { [weak self] observed, _ in
            let status = observed.status
            Task { @MainActor in self?.statusChanged(status, asset: asset, generation: current) }
        }
        endObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemDidPlayToEndTime, object: playerItem, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.didEnd(current) }
        }
        rateObservation = player.observe(\.timeControlStatus, options: [.new]) { [weak self] _, _ in
            Task { @MainActor in self?.publishNowPlaying() }
        }
        let interval = CMTime(seconds: max(policy.positionSaveSeconds, 1), preferredTimescale: 600)
        timeObserver = player.addPeriodicTimeObserver(forInterval: interval, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.saveProgress() }
        }
        player.replaceCurrentItem(with: playerItem)
        if start > 0 { player.seek(to: CMTime(seconds: start, preferredTimescale: 600)) }
        player.play()
    }

    private func statusChanged(_ status: AVPlayerItem.Status, asset: AVURLAsset, generation current: Int) {
        guard current == generation else { return }
        switch status {
        case .readyToPlay:
            isReady = true
            timeoutTask?.cancel()
            Task { [weak self] in
                let tracks = (try? await asset.loadTracks(withMediaType: .video)) ?? []
                guard let self, self.generation == current else { return }
                self.hasVideo = !tracks.isEmpty
                self.publishNowPlaying()
            }
            publishNowPlaying()
        case .failed:
            fail(current)
        default:
            break
        }
    }

    private func timedOut(_ current: Int) {
        guard current == generation, !isReady else { return }
        fail(current)
    }

    /// The item cannot play here: stops and tells the model (it opens the item's page).
    private func fail(_ current: Int) {
        guard current == generation, let failed = item else { return }
        stop(savesProgress: false)
        onFailed?(failed)
    }

    private func didEnd(_ current: Int) {
        guard current == generation, let finished = item else { return }
        let duration = playedDuration(of: finished)
        let result = PlaylistProgress.progress(time: duration, duration: duration, policy: policy)
        onProgress?(finished.id, result.position, result.watched)
        onEnded?()
    }

    // MARK: Controls

    public func pause() { player.pause() }
    public func resume() { player.play() }

    public func togglePlayPause() {
        if player.timeControlStatus == .paused { player.play() } else { player.pause() }
    }

    public func seek(to seconds: TimeInterval) {
        player.seek(to: CMTime(seconds: max(seconds, 0), preferredTimescale: 600)) { [weak self] _ in
            Task { @MainActor in self?.publishNowPlaying() }
        }
    }

    /// Stops and forgets the item (its position is saved first unless `savesProgress` is off).
    public func stop(savesProgress: Bool = true) {
        if savesProgress { saveProgress() }
        generation += 1
        cancelLoad()
        player.pause()
        player.replaceCurrentItem(with: nil)
        item = nil
        hasVideo = false
        isReady = false
        isPictureInPictureActive = false
        artwork = nil
        removeRemoteCommands()
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        #if os(iOS)
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }

    /// The player's window went away. A video stops with its window unless it plays in Picture in
    /// Picture; a sound goes on (the Now Playing card controls it).
    public func presentationEnded() {
        isPresented = false
        if item != nil, hasVideo, !isPictureInPictureActive { stop() }
    }

    // MARK: Progress

    private func playedDuration(of item: PlaylistItem) -> TimeInterval {
        let seconds = player.currentItem?.duration.seconds ?? 0
        return seconds.isFinite && seconds > 0 ? seconds : item.duration
    }

    /// Reports the position to save (nothing before the item is ready: the start must not
    /// overwrite the saved position).
    private func saveProgress() {
        guard let item, isReady else { return }
        let time = player.currentTime().seconds
        let result = PlaylistProgress.progress(
            time: time, duration: playedDuration(of: item), policy: policy)
        onProgress?(item.id, result.position, result.watched)
    }

    private func cancelLoad() {
        timeoutTask?.cancel()
        timeoutTask = nil
        statusObservation = nil
        rateObservation = nil
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
        endObserver = nil
        if let timeObserver { player.removeTimeObserver(timeObserver) }
        timeObserver = nil
    }

    // MARK: Audio session, Now Playing, remote commands

    private func configureAudioSession() {
        #if os(iOS)
            let session = AVAudioSession.sharedInstance()
            try? session.setCategory(.playback, mode: .moviePlayback)
            try? session.setActive(true)
        #endif
    }

    private static func artwork(of item: PlaylistItem) -> MPMediaItemArtwork? {
        guard !item.thumbnailPath.isEmpty, let image = PlatformImage(contentsOfFile: item.thumbnailPath) else {
            return nil
        }
        return MPMediaItemArtwork(boundsSize: image.size) { _ in image }
    }

    private func publishNowPlaying() {
        guard let item else { return }
        let duration = playedDuration(of: item)
        let playing = player.timeControlStatus != .paused
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: item.displayTitle,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: max(player.currentTime().seconds, 0),
            MPNowPlayingInfoPropertyPlaybackRate: playing ? Double(max(player.rate, 1)) : 0.0,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: 1.0,
            MPNowPlayingInfoPropertyMediaType: (hasVideo ? MPNowPlayingInfoMediaType.video : .audio).rawValue,
        ]
        if duration > 0 { info[MPMediaItemPropertyPlaybackDuration] = duration }
        if let artwork { info[MPMediaItemPropertyArtwork] = artwork }
        let center = MPNowPlayingInfoCenter.default()
        center.nowPlayingInfo = info
        center.playbackState = playing ? .playing : .paused
    }

    private func setSkipAvailability(forward: Bool, back: Bool) {
        let center = MPRemoteCommandCenter.shared()
        center.nextTrackCommand.isEnabled = forward
        center.previousTrackCommand.isEnabled = back
    }

    /// Tells the Now Playing card whether Next and Previous exist (the queue changed).
    public func updateSkipAvailability(forward: Bool, back: Bool) {
        guard item != nil else { return }
        setSkipAvailability(forward: forward, back: back)
    }

    private func installRemoteCommands() {
        guard remoteTargets.isEmpty else { return }
        let center = MPRemoteCommandCenter.shared()
        func add(_ command: MPRemoteCommand, _ action: @escaping @MainActor (PlaylistPlayer) -> Void) {
            let token = command.addTarget { [weak self] _ in
                Task { @MainActor in
                    if let self { action(self) }
                }
                return .success
            }
            command.isEnabled = true
            remoteTargets.append((command, token))
        }
        add(center.playCommand) { $0.resume() }
        add(center.pauseCommand) { $0.pause() }
        add(center.togglePlayPauseCommand) { $0.togglePlayPause() }
        add(center.nextTrackCommand) { $0.onSkip?(true) }
        add(center.previousTrackCommand) { $0.onSkip?(false) }
        let seek = center.changePlaybackPositionCommand.addTarget { [weak self] event in
            let position = (event as? MPChangePlaybackPositionCommandEvent)?.positionTime ?? 0
            Task { @MainActor in self?.seek(to: position) }
            return .success
        }
        center.changePlaybackPositionCommand.isEnabled = true
        remoteTargets.append((center.changePlaybackPositionCommand, seek))
    }

    private func removeRemoteCommands() {
        for target in remoteTargets { target.command.removeTarget(target.token) }
        remoteTargets = []
    }
}
