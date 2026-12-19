import AxionKit
import Foundation

// Playlist downloads in the model: the controller's wiring, what a row's menu and detail line say
// about the download of an item, and the local file that plays instead of the address.
extension BrowserModel {
    /// Builds the controller (the lazy `playlistDownloads`): the site's cookies come from the same
    /// place the system player's do, and every state change of the core reloads the Playlist.
    func makePlaylistDownloads() -> PlaylistDownloadsController {
        let controller = PlaylistDownloadsController(profile: profile)
        controller.cookies = { [weak self] in await self?.playlistCookies() ?? [] }
        controller.userAgent = { await PageUserAgent.current() }
        controller.item = { [weak self] id in self?.playlist.first { $0.id == id } }
        controller.onChange = { [weak self] in self?.reloadPlaylist() }
        controller.onError = { [weak self] message in self?.errorMessage = message }
        return controller
    }

    /// At launch: downloads that were running are reset, expired ones go.
    func startPlaylistDownloads() {
        playlistDownloads.startUp()
    }

    /// The downloaded file of `item` when it is there.
    public func downloadedFile(of item: PlaylistItem) -> URL? {
        playlistDownloads.localFile(of: item)
    }

    /// The download entries of the row's menu.
    public func playlistDownloadActions(for item: PlaylistItem) -> [PlaylistDownloadAction] {
        PlaylistDownloadLogic.actions(for: item, hasLocalFile: downloadedFile(of: item) != nil)
    }

    /// What the row says about the download.
    public func playlistDownloadStatus(for item: PlaylistItem) -> PlaylistDownloadStatus {
        PlaylistDownloadLogic.status(
            of: item, fraction: playlistDownloads.fractions[item.id],
            hasLocalFile: downloadedFile(of: item) != nil)
    }

    /// Does what a menu entry says.
    public func perform(_ action: PlaylistDownloadAction, on item: PlaylistItem) {
        switch action {
        case .download, .retry: playlistDownloads.start(item.id)
        case .cancel: playlistDownloads.cancel(item.id)
        case .deleteDownload: playlistDownloads.deleteDownload(item.id)
        }
    }
}
