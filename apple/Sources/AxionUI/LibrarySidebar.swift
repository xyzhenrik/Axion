import AxionKit
import SwiftUI

/// A row of the browser sidebar.
public enum SidebarItem: Hashable, Sendable {
    case tab(UUID)
    case bookmark(Int64)
    case history(String)
}

/// The browser sidebar: open tabs, Bookmarks (from the core) and History (recent visits).
public struct LibrarySidebar: View {
    let model: BrowserModel
    @Environment(\.localizer) private var t
    @State private var selection: SidebarItem?

    public init(model: BrowserModel) {
        self.model = model
    }

    public var body: some View {
        List(selection: $selection) {
            Section(t("Tabs")) {
                ForEach(model.tabs) { tab in
                    Label(tab.displayTitle(t), systemImage: tab.isStartPage ? "star" : "globe")
                        .lineLimit(1)
                        .tag(SidebarItem.tab(tab.id))
                }
            }
            Section(t("Bookmarks")) {
                if model.bookmarks.isEmpty {
                    Text(t("No Bookmarks")).foregroundStyle(.secondary)
                }
                ForEach(model.bookmarks) { bookmark in
                    Label(bookmark.displayTitle, systemImage: "book")
                        .lineLimit(1)
                        .help(bookmark.folderPath.isEmpty ? bookmark.url : "\(bookmark.folderPath): \(bookmark.url)")
                        .tag(SidebarItem.bookmark(bookmark.id))
                        .contextMenu {
                            Button(t("Delete")) { model.removeBookmark(bookmark) }
                        }
                }
            }
            Section(t("History")) {
                ForEach(model.history.prefix(30)) { item in
                    Label(item.displayTitle, systemImage: "clock")
                        .lineLimit(1)
                        .help(item.url)
                        .tag(SidebarItem.history(item.url))
                }
            }
        }
        .listStyle(.sidebar)
        // The rows fade out under the floating glass sidebar's edges instead of being cut off,
        // and the last row clears the panel's rounded bottom corners.
        .scrollEdgeEffectStyle(.soft, for: .all)
        #if os(macOS)
            .contentMargins(.bottom, 12, for: .scrollContent)
        #endif
        .onChange(of: selection) {
            open(selection)
        }
        .onChange(of: model.selectedTabID) {
            if let id = model.selectedTabID { selection = .tab(id) }
        }
        .onAppear {
            if let id = model.selectedTabID { selection = .tab(id) }
        }
    }

    private func open(_ item: SidebarItem?) {
        switch item {
        case .tab(let id):
            model.select(id)
        case .bookmark(let id):
            if let bookmark = model.bookmarks.first(where: { $0.id == id }),
                let url = URL(string: bookmark.url)
            {
                model.open(url)
            }
        case .history(let address):
            if let url = URL(string: address) { model.open(url) }
        case nil:
            break
        }
    }
}
