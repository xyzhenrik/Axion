import AxionKit
import Foundation

// The picture of a new Playlist item, as the desktop gets it (`start_thumbnail` in
// `crates/axion-app/src/browser/playlist.rs`): the page's own picture (the video's poster, else
// the page's `og:image` / `twitter:image`) is downloaded with the account's cookies, and the core
// keeps it (`AxionProfile.setPlaylistThumbnail`: scaled to `playlist.thumbnail_max_px`, a PNG in
// the profile). A row without a picture shows the site's icon, never a stand-in symbol.
extension BrowserModel {
    /// Fetches the thumbnail of the item `id` that was just added from the page `pageURL`
    /// (`tab`: the tab it was on, asked for the page's pictures; `poster`: the video's own).
    /// An item that has a picture already, or whose download runs, is left alone.
    func fetchPlaylistThumbnail(of id: Int64, pageURL: String, poster: String, tab: UUID?) {
        guard let profile, playlistThumbnailTasks[id] == nil,
            playlist.first(where: { $0.id == id })?.thumbnailPath.isEmpty ?? false
        else { return }
        let wait = max(playlistPolicy.thumbnailWaitSeconds, 0.5)
        let fetch = playlistImageFetcher
        playlistThumbnailTasks[id] = Task { [weak self] in
            guard let self else { return }
            defer { self.playlistThumbnailTasks[id] = nil }
            let pageImages = await self.pageImages(of: tab)
            let referer = URL(string: pageURL)
            let addresses = PlaylistThumbnailSource.candidates(
                poster: poster, pageImages: pageImages, pageURL: pageURL)
            guard !addresses.isEmpty else { return }
            let cookies = await self.playlistCookies()
            for address in addresses {
                if Task.isCancelled { return }
                let relevant = PlaybackCookies.relevant(cookies, for: address)
                let data: Data?
                if let fetch {
                    data = await fetch(address, referer, relevant)
                } else {
                    data = await Self.downloadPlaylistImage(address, referer: referer, cookies: relevant, timeout: wait)
                }
                guard let data, !Task.isCancelled else { continue }
                do {
                    try profile.setPlaylistThumbnail(id: id, image: data)
                    self.reloadPlaylist()
                    return
                } catch {
                    // Not a picture the core can read: the next address.
                    continue
                }
            }
        }
    }

    /// The pictures the page of `tab` offers for itself (none when the tab is gone or its page is
    /// not a web view's).
    private func pageImages(of tab: UUID?) async -> [String] {
        guard let tab, let web = existingHost(for: tab) as? WebKitPageHost else { return [] }
        return await withCheckedContinuation { continuation in
            web.pageImages { continuation.resume(returning: $0) }
        }
    }

    /// Downloads a picture: the page as referer, the site's cookies, no cookie storage of its own.
    /// nil for an error or a response that is no picture (`PlaylistThumbnailSource.isPicture`).
    static func downloadPlaylistImage(
        _ url: URL, referer: URL?, cookies: [HTTPCookie], timeout: TimeInterval
    ) async -> Data? {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpCookieStorage = nil
        configuration.httpShouldSetCookies = false
        configuration.timeoutIntervalForRequest = timeout
        let session = URLSession(configuration: configuration)
        defer { session.finishTasksAndInvalidate() }
        var request = URLRequest(url: url, timeoutInterval: timeout)
        if let referer { request.setValue(referer.absoluteString, forHTTPHeaderField: "Referer") }
        for (name, value) in HTTPCookie.requestHeaderFields(with: cookies) {
            request.setValue(value, forHTTPHeaderField: name)
        }
        guard let (data, response) = try? await session.data(for: request),
            let http = response as? HTTPURLResponse,
            PlaylistThumbnailSource.isPicture(status: http.statusCode, mimeType: http.mimeType, byteCount: data.count)
        else { return nil }
        return data
    }
}
