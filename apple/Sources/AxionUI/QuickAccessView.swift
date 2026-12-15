import AxionKit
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
                    if kind == .downloads && !model.downloads.isEmpty {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(t("Clear List")) { model.clearDownloads() }
                        }
                    }
                    if kind == .readingList && model.readingList.contains(where: \.isRead) {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(t("Clear Read Items")) { model.clearReadReadingItems() }
                        }
                    }
                }
                .onAppear { model.reloadLibrary() }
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
            if model.bookmarks.isEmpty {
                empty(t("No Bookmarks"), "book", t("Bookmarks you add appear here."))
            } else {
                List {
                    ForEach(model.bookmarks) { bookmark in
                        row(bookmark.displayTitle, bookmark.url)
                            .contextMenu {
                                Button(t("Delete")) { model.removeBookmark(bookmark) }
                            }
                    }
                }
            }
        case .readingList:
            if model.readingList.isEmpty {
                empty(t("Nothing here yet"), "eyeglasses", nil)
            } else {
                // As on the desktop: the unread pages first, then the read ones.
                let unread = model.readingList.filter { !$0.isRead }
                let read = model.readingList.filter(\.isRead)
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
        case .history:
            if model.history.isEmpty {
                empty(t("No History"), "clock", t("Pages you visit appear here."))
            } else {
                List {
                    ForEach(model.history) { item in
                        row(item.displayTitle, item.url)
                    }
                }
            }
        case .playlist:
            if model.playlist.isEmpty {
                empty(
                    t("No Videos"), "list.and.film",
                    t("Save videos with the Playlist button in the address field, then watch them here."))
            } else {
                List {
                    ForEach(model.playlist) { video in
                        playlistRow(video)
                    }
                }
            }
        case .downloads:
            if model.downloads.isEmpty {
                empty(t("No Downloads"), "arrow.down.circle", t("Files you download appear here."))
            } else {
                List {
                    ForEach(model.downloads) { download in
                        downloadRow(download)
                    }
                }
            }
        case .passwords:
            if let vault = model.vault {
                PasswordsView(store: vault)
            } else {
                // Only when the app made no vault (it always does): nothing to unlock.
                empty(t("Passwords Unavailable"), "key", nil)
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

    /// A page's row (the site's icon, title, address): a click opens it in the selected tab and
    /// closes the panel.
    private func row(_ title: String, _ address: String) -> some View {
        Button {
            if let url = URL(string: address) { model.open(url) }
            dismiss()
        } label: {
            HStack(spacing: 8) {
                FaviconView(address: address, size: 18)
                VStack(alignment: .leading, spacing: 1) {
                    Text(title).lineLimit(1)
                    Text(address)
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
        .help(address)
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

    /// A saved video: a click opens its page in the selected tab and closes the panel.
    private func playlistRow(_ video: PlaylistItem) -> some View {
        Button {
            if let url = URL(string: video.pageURL) { model.open(url) }
            dismiss()
        } label: {
            HStack(spacing: 8) {
                Image(systemName: video.watched ? "checkmark.circle" : "play.rectangle")
                    .foregroundStyle(.secondary)
                    .frame(width: 18)
                VStack(alignment: .leading, spacing: 1) {
                    Text(video.displayTitle).lineLimit(1)
                    Text(playlistDetail(video))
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
        .help(video.pageURL)
        .contextMenu {
            Button(t("Open Page")) {
                if let url = URL(string: video.pageURL) { model.open(url) }
                dismiss()
            }
            Button(t("Copy Address")) { copyToPasteboard(video.pageURL) }
            Button(t("Remove"), role: .destructive) { model.removePlaylistItem(video) }
        }
        .swipeActions {
            Button(t("Remove"), role: .destructive) { model.removePlaylistItem(video) }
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

    // MARK: Downloads

    /// An ended download: the file kind's glyph, the name and the status. On the Mac a double
    /// click opens the file; the menu has Show in Folder, Copy Address and Remove from List.
    private func downloadRow(_ download: DownloadItem) -> some View {
        HStack(spacing: 8) {
            Image(systemName: downloadGlyph(download))
                .foregroundStyle(download.state == .failed ? Color.red : Color.secondary)
                .frame(width: 18)
            VStack(alignment: .leading, spacing: 1) {
                Text(download.displayName).lineLimit(1).truncationMode(.middle)
                Text(downloadStatus(download))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .contentShape(.rect)
        .help(download.url)
        #if os(macOS)
            .onTapGesture(count: 2) { openFile(download) }
        #endif
        .contextMenu {
            #if os(macOS)
                if canOpen(download) {
                    Button(t("Open")) { openFile(download) }
                    Button(t("Show in Folder")) { reveal(download) }
                }
            #endif
            Button(t("Copy Address")) { copyToPasteboard(download.url) }
            Button(t("Remove from List")) { model.removeDownload(download) }
        }
        .swipeActions {
            Button(t("Remove from List"), role: .destructive) { model.removeDownload(download) }
        }
    }

    private func downloadGlyph(_ download: DownloadItem) -> String {
        switch download.state {
        case .complete: "doc"
        case .cancelled: "xmark.circle"
        case .failed: "exclamationmark.triangle"
        }
    }

    /// "Done, 12.3 MB", "Cancelled" or "Failed", with the note after a dash.
    private func downloadStatus(_ download: DownloadItem) -> String {
        let status: String
        switch download.state {
        case .complete:
            let size = ByteCountFormatter.string(fromByteCount: download.size, countStyle: .file)
            status = t("Done, {size}").replacingOccurrences(of: "{size}", with: size)
        case .cancelled: status = t("Cancelled")
        case .failed: status = t("Failed")
        }
        return download.note.isEmpty ? status : "\(status) - \(download.note)"
    }

    private func canOpen(_ download: DownloadItem) -> Bool {
        guard download.state == .complete, let file = download.fileURL else { return false }
        return FileManager.default.fileExists(atPath: file.path)
    }

    #if os(macOS)
        private func openFile(_ download: DownloadItem) {
            guard canOpen(download), let file = download.fileURL else { return }
            NSWorkspace.shared.open(file)
        }

        private func reveal(_ download: DownloadItem) {
            guard let file = download.fileURL else { return }
            NSWorkspace.shared.activateFileViewerSelecting([file])
        }
    #endif

    private func copyToPasteboard(_ text: String) {
        #if os(macOS)
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        #else
            UIPasteboard.general.string = text
        #endif
    }
}
