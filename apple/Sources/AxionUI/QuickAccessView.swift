import AxionKit
import SwiftUI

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

/// A Quick Access panel as a sheet: Bookmarks and History list the core's data; Reading List,
/// Playlist, Downloads and Passwords have no data from the core yet (FFI) and show their empty
/// state, with the desktop's texts.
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
                }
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
                        row(bookmark.displayTitle, bookmark.url, "book")
                            .contextMenu {
                                Button(t("Delete")) { model.removeBookmark(bookmark) }
                            }
                    }
                }
            }
        case .readingList:
            // The desktop's Reading List panel is empty until reading list entries exist
            // (browser.rs, Panel::ReadingList).
            empty(t("Nothing here yet"), "eyeglasses", nil)
        case .history:
            if model.history.isEmpty {
                empty(t("No History"), "clock", t("Pages you visit appear here."))
            } else {
                List {
                    ForEach(model.history) { item in
                        row(item.displayTitle, item.url, "clock")
                    }
                }
            }
        case .playlist:
            empty(
                t("No Videos"), "list.and.film",
                t("Save videos with the Playlist button in the address field, then watch them here."))
        case .downloads:
            empty(t("No Downloads"), "arrow.down.circle", t("Files you download appear here."))
        case .passwords:
            empty(
                t("No Passwords Saved"), "key",
                t("Passwords you save when you sign in to websites appear here."))
        }
    }

    private func empty(_ title: String, _ systemImage: String, _ description: String?) -> some View {
        ContentUnavailableView {
            Label(title, systemImage: systemImage)
        } description: {
            if let description { Text(description) }
        }
    }

    /// A page's row: a click opens it in the selected tab and closes the panel.
    private func row(_ title: String, _ address: String, _ systemImage: String) -> some View {
        Button {
            if let url = URL(string: address) { model.open(url) }
            dismiss()
        } label: {
            HStack(spacing: 8) {
                Image(systemName: systemImage)
                    .foregroundStyle(.secondary)
                    .frame(width: 18)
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
}
