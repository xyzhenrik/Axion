import AxionKit
import QuickLook
import SwiftUI

#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

/// The panels of the sidebar's Quick Access rows (Settings opens the Settings window instead).
public enum QuickAccessPanel: String, Identifiable, CaseIterable, Sendable {
    case bookmarks
    case readingList
    case history
    case playlist
    case downloads
    case passwords

    public var id: String { rawValue }
}

/// A Quick Access panel as a sheet: Bookmarks, Reading List, History, Playlist and Downloads list
/// the core's data (the tables the desktop's panels and sheets read); Passwords is the vault
/// (`PasswordsView`, unlocked with Face ID, Touch ID or the passcode).
public struct QuickAccessView: View {
    let kind: QuickAccessPanel
    let model: BrowserModel
    let dismiss: () -> Void
    @Environment(\.localizer) private var t
    /// A finished download shown with Quick Look (iPhone and iPad).
    @State private var previewURL: URL?
    /// The search text of the Reading List, Playlist and Downloads (History, Bookmarks and
    /// Passwords keep their own).
    @State private var query = ""

    public init(kind: QuickAccessPanel, model: BrowserModel, dismiss: @escaping () -> Void) {
        self.kind = kind
        self.model = model
        self.dismiss = dismiss
    }

    public var body: some View {
        NavigationStack {
            content
                .navigationTitle(title)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t("Done"), action: dismiss)
                    }
                    if kind == .downloads && model.downloadsController.hasEndedItems {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(t("Clear List")) { model.clearDownloads() }
                        }
                    }
                    if kind == .downloads || kind == .passwords {
                        ToolbarItem(placement: .secondaryAction) {
                            Button(kind == .downloads ? t("Download Settings…") : t("Password Settings…")) {
                                dismiss()
                                if kind == .downloads {
                                    model.openSettings(pane: .general, key: "downloads.ask_where_to_save")
                                } else {
                                    model.openSettings(pane: .passwords, key: "passwords.autofill")
                                }
                            }
                        }
                    }
                    if kind == .playlist && !model.playlist.isEmpty {
                        ToolbarItem(placement: .primaryAction) {
                            Button(t("Play All"), systemImage: "play.fill") {
                                if model.playAllPlaylist(playlistRows) { dismiss() }
                            }
                        }
                        ToolbarItem(placement: .secondaryAction) {
                            Menu(t("Playback"), systemImage: "repeat") {
                                Toggle(t("Shuffle"), systemImage: "shuffle", isOn: shuffleBinding)
                                Picker(t("Repeat"), selection: repeatBinding) {
                                    Text(t("Off")).tag(PlaylistRepeat.off)
                                    Text(t("All")).tag(PlaylistRepeat.all)
                                    Text(t("One")).tag(PlaylistRepeat.one)
                                }
                            }
                        }
                        #if os(iOS)
                            ToolbarItem(placement: .secondaryAction) { EditButton() }
                        #endif
                    }
                    if kind == .readingList && model.readingList.contains(where: \.isRead) {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(t("Clear Read Items")) { model.clearReadReadingItems() }
                        }
                    }
                }
                .onAppear {
                    model.reloadLibrary()
                    if kind == .playlist { model.playlistPanelOpen = true }
                }
                .onDisappear {
                    if kind == .playlist { model.playlistPanelOpen = false }
                }
                // The Playlist's player shows over this sheet while it is open.
                .playlistPlayer(model, inPanel: true)
        }
        #if os(macOS)
            .frame(minWidth: 440, idealWidth: 520, minHeight: 420, idealHeight: 560)
        #endif
    }

    private var title: String {
        switch kind {
        case .bookmarks: t("Bookmarks")
        case .readingList: t("Reading List")
        case .history: t("History")
        case .playlist: t("Playlist")
        case .downloads: t("Downloads")
        case .passwords: t("Passwords")
        }
    }

    @ViewBuilder
    private var content: some View {
        switch kind {
        case .bookmarks:
            BookmarksView(model: model, dismiss: dismiss)
        case .readingList:
            readingListContent
                .listSearchable(text: $query, prompt: t("Search Reading List"))
        case .history:
            HistoryView(model: model, dismiss: dismiss)
        case .playlist:
            playlistContent
                .listSearchable(text: $query, prompt: t("Search Playlist"))
        case .downloads:
            downloadsContent
                .listSearchable(text: $query, prompt: t("Search Downloads"))
        case .passwords:
            if let vault = model.vault {
                PasswordsView(store: vault)
            } else {
                // Only when the app made no vault (it always does): nothing to unlock.
                empty(t("Passwords Unavailable"), "key", nil)
            }
        }
    }

    @ViewBuilder
    private var readingListContent: some View {
        if model.readingList.isEmpty {
            empty(t("Nothing here yet"), "eyeglasses", nil)
        } else {
            let matching = ListFilter.filter(model.readingList, query: query, fields: \.searchFields)
            if matching.isEmpty {
                ContentUnavailableView.search(text: query)
            } else {
                // As on the desktop: the unread pages first, then the read ones.
                let unread = matching.filter { !$0.isRead }
                let read = matching.filter(\.isRead)
                List {
                    if !unread.isEmpty {
                        Section(read.isEmpty ? "" : t("Unread")) {
                            ForEach(unread) { readingRow($0) }
                        }
                    }
                    if !read.isEmpty {
                        Section(unread.isEmpty ? "" : t("Read")) {
                            ForEach(read) { readingRow($0) }
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var playlistContent: some View {
        if model.playlist.isEmpty {
            empty(
                t("No Videos"), "list.and.film",
                t("Save videos with the Playlist button in the address field, then watch them here."))
        } else {
            let matching = ListFilter.filter(model.playlist, query: query, fields: \.searchFields)
            if matching.isEmpty {
                ContentUnavailableView.search(text: query)
            } else {
                List {
                    ForEach(matching) { video in
                        playlistRow(video, in: matching)
                    }
                    // Dragging rows changes the whole list's order, so not while it is filtered.
                    .onMove(perform: query.isEmpty ? { model.movePlaylistItems(from: $0, to: $1) } : nil)
                }
            }
        }
    }

    @ViewBuilder
    private var downloadsContent: some View {
        if model.downloads.isEmpty {
            empty(t("No Downloads"), "arrow.down.circle", t("Files you download appear here."))
        } else {
            let matching = ListFilter.filter(model.downloads, query: query, fields: \.searchFields)
            if matching.isEmpty {
                ContentUnavailableView.search(text: query)
            } else {
                List {
                    ForEach(matching) { download in
                        DownloadRow(item: download, controller: model.downloadsController, preview: $previewURL)
                    }
                }
                .quickLookPreview($previewURL)
            }
        }
    }

    private func empty(_ title: String, _ systemImage: String, _ description: String?) -> some View {
        ContentUnavailableView {
            Label(title, systemImage: systemImage)
        } description: {
            if let description { Text(description) }
        }
    }

    // MARK: Reading List

    /// A saved page: the unread dot, the site's icon, the title and host. A click opens it in
    /// the selected tab (marking it read) and closes the panel; swipes and the menu mark it read
    /// or unread and remove it.
    private func readingRow(_ item: ReadingListItem) -> some View {
        Button {
            model.openReadingItem(item)
            dismiss()
        } label: {
            HStack(spacing: 8) {
                Circle()
                    .fill(item.isRead ? Color.clear : Color.accentColor)
                    .frame(width: 8, height: 8)
                    .accessibilityHidden(true)
                FaviconView(address: item.url, size: 18)
                VStack(alignment: .leading, spacing: 1) {
                    Text(item.displayTitle).lineLimit(1)
                    Text(item.host)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer(minLength: 0)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help(item.url)
        .accessibilityValue(item.isRead ? t("Read") : t("Unread"))
        .contextMenu {
            Button(t("Open")) {
                model.openReadingItem(item)
                dismiss()
            }
            Button(t("Open in New Tab")) {
                if let url = URL(string: item.url) { model.newTab(url: url) }
                dismiss()
            }
            LinkMenuExtras(model: model, address: item.url) { dismiss() }
            Button(item.isRead ? t("Mark as Unread") : t("Mark as Read")) { model.setRead(item, !item.isRead) }
            Button(t("Copy Link")) { copyToPasteboard(item.url) }
            Button(t("Remove from Reading List"), role: .destructive) { model.removeReadingItem(item) }
        }
        .swipeActions(edge: .leading) {
            Button(item.isRead ? t("Mark as Unread") : t("Mark as Read")) { model.setRead(item, !item.isRead) }
                .tint(.accentColor)
        }
        .swipeActions {
            Button(t("Remove"), role: .destructive) { model.removeReadingItem(item) }
        }
    }

    // MARK: Playlist

    /// The rows the Playlist shows (the search applied), which is also the queue Play All plays.
    private var playlistRows: [PlaylistItem] {
        ListFilter.filter(model.playlist, query: query, fields: \.searchFields)
    }

    private var shuffleBinding: Binding<Bool> {
        Binding(get: { model.playlistQueue.shuffle }, set: { model.playlistQueue.shuffle = $0 })
    }

    private var repeatBinding: Binding<PlaylistRepeat> {
        Binding(get: { model.playlistQueue.repeatMode }, set: { model.playlistQueue.repeatMode = $0 })
    }

    /// A saved video: a click plays it (the system's player for a media file, a tab for a page
    /// that plays it itself) with the rows shown as the queue; the menu and the swipes mark it
    /// watched or not and remove it.
    private func playlistRow(_ video: PlaylistItem, in rows: [PlaylistItem]) -> some View {
        Button {
            if model.playPlaylistItem(video, in: rows) { dismiss() }
        } label: {
            HStack(spacing: 8) {
                playlistGlyph(video)
                VStack(alignment: .leading, spacing: 1) {
                    Text(video.displayTitle).lineLimit(1)
                    Text(playlistDetail(video))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    playlistDownloadLine(video)
                }
                Spacer(minLength: 0)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help(video.pageURL)
        .accessibilityValue(video.watched ? t("Watched") : "")
        .contextMenu {
            Button(t("Play")) {
                if model.playPlaylistItem(video, in: rows) { dismiss() }
            }
            Button(video.watched ? t("Mark as Unwatched") : t("Mark as Watched")) {
                model.setPlaylistWatched(video, !video.watched)
            }
            Button(t("Open Page")) {
                if let url = URL(string: video.pageURL) { model.open(url) }
                dismiss()
            }
            Button(t("Open in New Tab")) {
                if let url = URL(string: video.pageURL) { model.newTab(url: url) }
                dismiss()
            }
            ForEach(model.playlistDownloadActions(for: video), id: \.self) { action in
                Button(downloadTitle(action)) { model.perform(action, on: video) }
            }
            LinkMenuExtras(model: model, address: video.pageURL) { dismiss() }
            Button(t("Copy Address")) { copyToPasteboard(video.pageURL) }
            Button(t("Remove"), role: .destructive) { model.removePlaylistItem(video) }
        }
        .swipeActions(edge: .leading) {
            Button(video.watched ? t("Mark as Unwatched") : t("Mark as Watched")) {
                model.setPlaylistWatched(video, !video.watched)
            }
            .tint(.accentColor)
        }
        .swipeActions {
            Button(t("Remove"), role: .destructive) { model.removePlaylistItem(video) }
        }
    }

    /// The row's picture: the thumbnail the core keeps (fetched when the video was added), else the
    /// site's own icon (never a stand-in symbol). A speaker marks the video that plays now, a
    /// checkmark one that was watched.
    private func playlistGlyph(_ video: PlaylistItem) -> some View {
        ZStack(alignment: .bottomTrailing) {
            Group {
                if !video.thumbnailPath.isEmpty, let picture = PlatformImage(contentsOfFile: video.thumbnailPath) {
                    Image(platformImage: picture).resizable().scaledToFill()
                } else {
                    FaviconView(address: video.pageURL, size: 22)
                }
            }
            .frame(width: 48, height: 28)
            .background(.quaternary)
            .clipShape(.rect(cornerRadius: 4))
            if model.playlistPlayingItemID == video.id {
                Image(systemName: "speaker.wave.2.fill")
                    .font(.system(size: 9))
                    .foregroundStyle(.white)
                    .padding(3)
                    .background(Color.accentColor, in: .circle)
                    .offset(x: 3, y: 3)
            } else if video.watched {
                Image(systemName: "checkmark")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundStyle(.white)
                    .padding(3)
                    .background(Color.secondary, in: .circle)
                    .offset(x: 3, y: 3)
            }
        }
        .frame(width: 48, height: 28)
        .accessibilityHidden(true)
    }

    private func downloadTitle(_ action: PlaylistDownloadAction) -> String {
        switch action {
        case .download: return t("Download")
        case .retry: return t("Retry Download")
        case .cancel: return t("Cancel Download")
        case .deleteDownload: return t("Delete Download")
        }
    }

    /// What the row says about the video's download (nothing for one that is not downloaded),
    /// with a bar while it runs and knows how far it is.
    @ViewBuilder
    private func playlistDownloadLine(_ video: PlaylistItem) -> some View {
        let status = model.playlistDownloadStatus(for: video)
        if let text = downloadText(status) {
            VStack(alignment: .leading, spacing: 2) {
                Text(text)
                    .font(.caption2)
                    .foregroundStyle(downloadFailed(status) ? Color.red : Color.secondary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                if case .downloading(let fraction?) = status {
                    ProgressView(value: fraction)
                        .progressViewStyle(.linear)
                }
            }
        }
    }

    private func downloadFailed(_ status: PlaylistDownloadStatus) -> Bool {
        if case .failed = status { return true }
        return false
    }

    private func downloadText(_ status: PlaylistDownloadStatus) -> String? {
        switch status {
        case .none: return nil
        case .queued: return t("Queued")
        case .preparing: return t("Preparing…")
        case .downloading(let fraction):
            guard let fraction else { return t("Downloading") }
            return t("Downloading {percent} %").replacingOccurrences(
                of: "{percent}", with: String(Int((fraction * 100).rounded())))
        case .merging: return t("Merging…")
        case .done(let size):
            return t("Downloaded - {size}").replacingOccurrences(
                of: "{size}", with: PlaylistDownloadLogic.sizeText(size))
        case .failed(let reason):
            return reason.isEmpty
                ? t("Download failed")
                : t("Download failed: {reason}").replacingOccurrences(of: "{reason}", with: reason)
        case .onlineOnly(let reason): return reason.isEmpty ? nil : reason
        }
    }

    /// "12:05 - www.example.org": the length when known, then the page's host.
    private func playlistDetail(_ video: PlaylistItem) -> String {
        let host = URL(string: video.pageURL)?.host ?? video.pageURL
        guard video.duration > 0 else { return host }
        return "\(Self.clock(video.duration)) - \(host)"
    }

    /// `75` as "1:15", `3725` as "1:02:05".
    static func clock(_ seconds: TimeInterval) -> String {
        let total = Int(seconds.rounded())
        let hours = total / 3600
        let minutes = total % 3600 / 60
        let rest = total % 60
        let restText = rest < 10 ? "0\(rest)" : "\(rest)"
        if hours > 0 {
            return "\(hours):\(minutes < 10 ? "0\(minutes)" : "\(minutes)"):\(restText)"
        }
        return "\(minutes):\(restText)"
    }

    private func copyToPasteboard(_ text: String) {
        #if os(macOS)
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        #else
            UIPasteboard.general.string = text
        #endif
    }
}
