#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    enum LibrarySection: Hashable {
        case bookmarks
        case history
    }

    /// Bookmarks and History in one sheet (a segmented control switches), as Safari on iPhone.
    /// A tap opens the page in the current tab; bookmarks are deleted by swiping.
    struct LibrarySheet: View {
        let browser: BrowserModel
        let dismiss: () -> Void
        @State private var section: LibrarySection
        @Environment(\.localizer) private var t

        init(browser: BrowserModel, initialSection: LibrarySection, dismiss: @escaping () -> Void) {
            self.browser = browser
            self.dismiss = dismiss
            _section = State(initialValue: initialSection)
        }

        var body: some View {
            NavigationStack {
                List {
                    switch section {
                    case .bookmarks:
                        if browser.bookmarks.isEmpty {
                            Text(t("No Bookmarks")).foregroundStyle(.secondary)
                        }
                        ForEach(browser.bookmarks) { bookmark in
                            row(title: bookmark.displayTitle, url: bookmark.url, symbol: "book")
                        }
                        .onDelete { offsets in
                            let doomed = offsets.map { browser.bookmarks[$0] }
                            for bookmark in doomed { browser.removeBookmark(bookmark) }
                        }
                    case .history:
                        if browser.history.isEmpty {
                            Text(t("No History")).foregroundStyle(.secondary)
                        }
                        ForEach(browser.history) { item in
                            row(title: item.displayTitle, url: item.url, symbol: "clock")
                        }
                    }
                }
                .listStyle(.insetGrouped)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .principal) {
                        Picker(t("Library"), selection: $section) {
                            Text(t("Bookmarks")).tag(LibrarySection.bookmarks)
                            Text(t("History")).tag(LibrarySection.history)
                        }
                        .pickerStyle(.segmented)
                        .labelsHidden()
                        .frame(maxWidth: 260)
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t("Done"), action: dismiss)
                    }
                }
            }
        }

        private func row(title: String, url: String, symbol: String) -> some View {
            Button {
                if let address = URL(string: url) {
                    browser.open(address)
                    dismiss()
                }
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: symbol)
                        .foregroundStyle(.secondary)
                        .frame(width: 20)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(title)
                            .foregroundStyle(.primary)
                            .lineLimit(1)
                        Text(url)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
            }
        }
    }
#endif
