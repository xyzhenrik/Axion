import AxionKit
import Foundation
import WebKit

/// A tab that plays a Playlist item in the page's own player (an item that is not a plain media
/// file: a YouTube page, a stream the page assembles itself).
public struct PlaylistPageTrack: Equatable, Sendable {
    public var tab: UUID
    public var item: Int64
    /// Where to move the page's video to once it reports itself (0: nowhere).
    public var seekTo: TimeInterval
    /// The first report of the video came (and the seek, if any, was made): from then on reports
    /// count and positions are saved, never before (the start must not overwrite the saved
    /// position, and a late report of the page that was left must not end the new item).
    public var seeked: Bool
    /// The video ended and the queue was told (the page reports an end more than once).
    public var ended = false

    public init(tab: UUID, item: Int64, seekTo: TimeInterval, seeked: Bool, ended: Bool = false) {
        self.tab = tab
        self.item = item
        self.seekTo = seekTo
        self.seeked = seeked
        self.ended = ended
    }
}

// Playing the Playlist. A saved video that is a plain media file or stream goes to the system's
// player (`PlaylistPlayer`: AVKit, Picture in Picture, AirPlay, background audio, Now Playing); any
// other goes to a tab, where the page's own player plays it and the media script reports its end.
// The queue (`PlaylistQueue`) and the rules (`PlaylistPolicy`, `MediaRouting`, `PlaylistProgress`)
// are in AxionKit. The desktop's keys `playlist.resume_playback`, `playlist.autoadvance`,
// `playlist.watched_fraction`, `playlist.position_save_seconds`, `playlist.min_resume_seconds`,
// `playlist.resume_rewind_seconds`, `playlist.load_timeout_seconds`, `playlist.sort`,
// `playlist.continue_on_top` and `playlist.thumbnail_wait_seconds` apply. Shuffle and Repeat are
// per window and not saved, as on the desktop (`Playlist::shuffle` / `repeat` are plain fields).
extension BrowserModel {
    // MARK: Settings and wiring

    /// Reads the `[playlist]` keys through `value`.
    public func applyPlaylistSettings(_ value: (String) -> SchemaValue?) {
        let before = playlistPolicy
        playlistPolicy = PlaylistPolicy(value)
        // A new sort or continue-watching rule shows at once.
        if before.sort != playlistPolicy.sort || before.continueOnTop != playlistPolicy.continueOnTop {
            reloadPlaylist()
        }
    }

    /// Reads the Playlist from the core and puts it in the order the desktop shows it
    /// (`PlaylistOrdering.order`: the sort, the continue-watching item).
    func reloadPlaylistOrThrow() throws {
        guard let profile else { return }
        playlist = PlaylistOrdering.order(try profile.playlist(), policy: playlistPolicy)
    }

    func reloadPlaylist() {
        do {
            try reloadPlaylistOrThrow()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func wirePlaylistPlayer() {
        playlistPlayer.policy = playlistPolicy
        playlistPlayer.onProgress = { [weak self] id, position, watched in
            self?.savePlaylistProgress(id: id, position: position, watched: watched)
        }
        playlistPlayer.onEnded = { [weak self] in self?.playlistItemEnded() }
        playlistPlayer.onFailed = { [weak self] item in self?.playlistPlayerFailed(item) }
        playlistPlayer.onSkip = { [weak self] forward in
            if forward { self?.playNextInPlaylist() } else { self?.playPreviousInPlaylist() }
        }
    }

    // MARK: Playing

    /// Plays `item`; the queue is `list` (the rows shown), else the whole Playlist. Returns true
    /// when the item plays in a tab (the caller closes its panel so the page shows); false when the
    /// system's player shows it.
    @discardableResult
    public func playPlaylistItem(_ item: PlaylistItem, in list: [PlaylistItem]? = nil) -> Bool {
        let items = list ?? playlist
        var queue = PlaylistQueue(
            ids: items.map(\.id), shuffle: playlistQueue.shuffle, repeatMode: playlistQueue.repeatMode)
        queue.play(item.id)
        playlistQueue = queue
        // The item that plays already: show its player again.
        if playlistPlayer.item?.id == item.id {
            playlistPlayer.isPresented = true
            return false
        }
        return startPlaylistItem(item, presents: true)
    }

    /// Plays the rows in order (a random one first while shuffling).
    @discardableResult
    public func playAllPlaylist(_ list: [PlaylistItem]? = nil) -> Bool {
        let items = list ?? playlist
        guard let first = playlistQueue.shuffle ? items.randomElement() : items.first else { return false }
        return playPlaylistItem(first, in: items)
    }

    /// Next in the queue (Shuffle and Repeat All apply); nothing at the end of the list.
    public func playNextInPlaylist() {
        advancePlaylist(ended: false)
    }

    public func playPreviousInPlaylist() {
        guard let id = playlistQueue.preceding(random: UInt64.random(in: 0...UInt64.max)),
            let previous = playlist.first(where: { $0.id == id }) else { return }
        startPlaylistItem(previous, presents: playlistPlayer.isPresented || playlistPageTrack != nil)
    }

    public func togglePlaylistShuffle() {
        playlistQueue.shuffle.toggle()
    }

    public func cyclePlaylistRepeat() {
        let all = PlaylistRepeat.allCases
        let index = all.firstIndex(of: playlistQueue.repeatMode) ?? 0
        playlistQueue.repeatMode = all[(index + 1) % all.count]
    }

    /// Starts `item` by its route. True when it opened a tab.
    @discardableResult
    func startPlaylistItem(_ item: PlaylistItem, presents: Bool) -> Bool {
        playlistQueue.play(item.id)
        try? profile?.markPlaylistPlayed(id: item.id)
        // The video to continue watching: the list shows it on top the next time it is read.
        if let index = playlist.firstIndex(where: { $0.id == item.id }) {
            playlist[index] = playlist[index].with(playedAt: Date())
        }
        // A downloaded video plays from its file (offline, no cookies or Referer needed).
        if let file = downloadedFile(of: item) {
            playInPlayer(item, url: file, probe: !PlaylistDownloadLogic.playsNatively(file), presents: presents)
            return false
        }
        switch MediaRouting.route(mediaURL: item.mediaURL, pageURL: item.pageURL) {
        case .page(let url):
            playInPage(item, url: url)
            return true
        case .player(let url):
            playInPlayer(item, url: url, probe: false, presents: presents)
            return false
        case .probe(let url):
            playInPlayer(item, url: url, probe: true, presents: presents)
            return false
        }
    }

    private func playInPlayer(_ item: PlaylistItem, url: URL, probe: Bool, presents: Bool) {
        clearPlaylistPageTrack()
        playlistLoadTask?.cancel()
        if presents { playlistPlayer.isPresented = true }
        let start = PlaylistProgress.resumePosition(item, policy: playlistPolicy)
        let referer = URL(string: item.pageURL)
        let forward = playlistQueue.hasNext
        let back = playlistQueue.hasPrevious
        playlistLoadTask = Task { [weak self] in
            guard let self else { return }
            let cookies = await self.playlistCookies()
            guard !Task.isCancelled else { return }
            self.playlistPlayer.play(
                item, url: url, probe: probe, referer: referer, cookies: cookies, start: start,
                canSkipForward: forward, canSkipBack: back)
        }
    }

    /// The account's cookies, for media that needs the site's login (AVPlayer has no access to the
    /// web views' storage).
    func playlistCookies() async -> [HTTPCookie] {
        if let provider = playlistCookieProvider { return await provider() }
        return await websiteData.normalStore.httpCookieStore.allCookies()
    }

    /// The system's player could not play the item (or took too long): its page plays it.
    func playlistPlayerFailed(_ item: PlaylistItem) {
        playlistPlayer.isPresented = false
        guard let url = URL(string: item.pageURL) else { return }
        playInPage(item, url: url)
    }

    /// Opens the item's page in a tab (the tab of the last page item, else a new one) and
    /// follows its video.
    private func playInPage(_ item: PlaylistItem, url: URL) {
        playlistLoadTask?.cancel()
        if playlistPlayer.item != nil { playlistPlayer.stop() }
        playlistPlayer.isPresented = false
        let seek = PlaylistProgress.resumePosition(item, policy: playlistPolicy)
        if let track = playlistPageTrack, tabs.contains(where: { $0.id == track.tab }) {
            select(track.tab)
            open(url)
        } else {
            newTab(url: url)
        }
        guard let tab = selectedTabID else { return }
        playlistPageTrack = PlaylistPageTrack(tab: tab, item: item.id, seekTo: seek, seeked: false)
        setReportsVideo(true, in: tab)
    }

    private func setReportsVideo(_ on: Bool, in tab: UUID) {
        guard tabs.contains(where: { $0.id == tab }), let web = host(for: tab) as? WebKitPageHost else { return }
        web.videoReportInterval = playlistPolicy.positionSaveSeconds
        web.reportsVideo = on
    }

    func clearPlaylistPageTrack() {
        guard let track = playlistPageTrack else { return }
        playlistPageTrack = nil
        if let web = existingHost(for: track.tab) as? WebKitPageHost { web.reportsVideo = false }
    }

    /// The page's video of tab `tab` reported (position, pause, end). Only the tracked tab's
    /// video that fits the item counts (not an advertisement).
    public func handlePageVideo(_ report: PageVideoReport, in tab: UUID) {
        guard var track = playlistPageTrack, track.tab == tab, !track.ended,
            let item = playlist.first(where: { $0.id == track.item }), report.isVideo(of: item)
        else { return }
        if report.isFinal {
            saveFinalPosition(report, of: track)
            return
        }
        if !track.seeked {
            track.seeked = true
            playlistPageTrack = track
            if track.seekTo > 0, let web = existingHost(for: tab) as? WebKitPageHost {
                web.seekMedia(to: track.seekTo)
            }
            return
        }
        let time = report.ended ? report.duration : report.currentTime
        let result = PlaylistProgress.progress(time: time, duration: report.duration, policy: playlistPolicy)
        savePlaylistProgress(id: item.id, position: result.position, watched: result.watched)
        if report.ended {
            track.ended = true
            playlistPageTrack = track
            playlistItemEnded()
        }
    }

    /// The page of a tracked video is left (its document unloads) or its tab closes: the position
    /// it had then is saved, so the last seconds before leaving are not lost. Nothing is saved
    /// before the video has reported itself once (the start must not overwrite the saved position).
    func saveFinalPosition(_ report: PageVideoReport, of track: PlaylistPageTrack) {
        guard track.seeked, !track.ended else { return }
        let result = PlaylistProgress.progress(
            time: report.currentTime, duration: report.duration, policy: playlistPolicy)
        savePlaylistProgress(id: track.item, position: result.position, watched: result.watched)
    }

    /// The tracked tab closes: ask its page for the video's position right now, save it, and stop
    /// following the tab.
    func savePlaylistPositionBeforeClosing(_ tab: UUID) {
        guard let track = playlistPageTrack, track.tab == tab else { return }
        if track.seeked, !track.ended, let web = existingHost(for: tab) as? WebKitPageHost {
            web.currentVideoReport { [weak self] report in
                guard let self, let report,
                    let item = self.playlist.first(where: { $0.id == track.item }), report.isVideo(of: item)
                else { return }
                self.saveFinalPosition(report, of: track)
            }
        }
        clearPlaylistPageTrack()
    }

    // MARK: The queue

    /// An item ended (in the system's player or a page): the next one starts when
    /// `playlist.autoadvance` is on.
    func playlistItemEnded() {
        // Repeat One plays the video again even with autoadvance off (the desktop does too).
        guard playlistPolicy.autoAdvance || playlistQueue.repeatMode == .one else { return }
        advancePlaylist(ended: true)
    }

    private func advancePlaylist(ended: Bool) {
        guard let id = playlistQueue.following(ended: ended, random: UInt64.random(in: 0...UInt64.max)),
            let next = playlist.first(where: { $0.id == id })
        else {
            if ended { finishPlaylistPlayback() }
            return
        }
        startPlaylistItem(next, presents: playlistPlayer.isPresented || playlistPageTrack != nil)
    }

    /// The queue ran out: the player closes (a page tab stays as it is).
    private func finishPlaylistPlayback() {
        playlistPlayer.stop(savesProgress: false)
        playlistPlayer.isPresented = false
        playlistQueue.stop()
        clearPlaylistPageTrack()
    }

    /// The Playlist changed: the queue keeps its items in the list's (new) order, without those
    /// that are gone.
    func syncPlaylistQueue() {
        guard !playlistQueue.ids.isEmpty else { return }
        let known = Set(playlistQueue.ids)
        let ids = playlist.map(\.id).filter { known.contains($0) }
        if ids != playlistQueue.ids { playlistQueue.update(ids: ids) }
    }

    /// An item was removed from the Playlist: if it plays, playback ends.
    func stopPlaylistPlayback(ifPlaying id: Int64) {
        if playlistPlayer.item?.id == id {
            playlistPlayer.stop(savesProgress: false)
            playlistPlayer.isPresented = false
        }
        if playlistPageTrack?.item == id { clearPlaylistPageTrack() }
    }

    // MARK: Progress, watched, order

    /// Saves where an item stopped; the list shows it at once.
    func savePlaylistProgress(id: Int64, position: TimeInterval, watched: Bool) {
        guard let profile else { return }
        do {
            try profile.setPlaylistProgress(id: id, position: position, watched: watched)
        } catch {
            errorMessage = error.localizedDescription
            return
        }
        if let index = playlist.firstIndex(where: { $0.id == id }) {
            let item = playlist[index]
            if item.position != position || item.watched != watched {
                playlist[index] = item.with(position: position, watched: watched)
            }
        }
        // `playlist.remove_watched_downloads`: the file of a video that was watched goes.
        if watched { playlistDownloads.pruneExpired() }
    }

    /// Marks an item watched (it starts over next time) or not watched (from the start).
    public func setPlaylistWatched(_ item: PlaylistItem, _ watched: Bool) {
        savePlaylistProgress(id: item.id, position: 0, watched: watched)
    }

    /// Moves rows of the list (`onMove`); the new order is saved.
    public func movePlaylistItems(from offsets: IndexSet, to destination: Int) {
        guard let profile else { return }
        let ids = PlaylistOrdering.moving(playlist.map(\.id), from: offsets, to: destination)
        do {
            // Arranging by hand: what is shown now becomes the stored order, and the sort turns
            // to Custom Order (the desktop does the same).
            try profile.setPlaylistOrder(ids)
            if playlistPolicy.sort != .manual {
                playlistPolicy.sort = .manual
                onPlaylistBecameManual?()
            }
            try reloadPlaylistOrThrow()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// The item that plays now, in the system's player or in a tab (the list marks it).
    public var playlistPlayingItemID: Int64? {
        playlistPlayer.item?.id ?? playlistPageTrack?.item
    }
}
