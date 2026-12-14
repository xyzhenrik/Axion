#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// The iPad layout, like the Mac window: the sidebar with tabs and the library, the toolbar
    /// with back/forward, the Smart Search field and tab actions, the tab bar under it.
    struct PadBrowserView: View {
        let browser: BrowserModel
        @Binding var sheet: MobileSheet?
        @Environment(\.localizer) private var t
        @State private var columns: NavigationSplitViewVisibility = .automatic

        var body: some View {
            NavigationSplitView(columnVisibility: $columns) {
                LibrarySidebar(model: browser, openSettings: { sheet = .settings })
                    .navigationTitle("Axion")
                    .navigationSplitViewColumnWidth(min: 240, ideal: 280, max: 340)
            } detail: {
                VStack(spacing: 0) {
                    TabStrip(model: browser)
                    Divider()
                    BrowserPageView(model: browser)
                }
                .overlay(alignment: .top) {
                    if browser.isEditingAddress && !browser.suggestions.isEmpty {
                        SuggestionsPanel(model: browser)
                            .padding(.top, 4)
                            .padding(.horizontal, 24)
                    }
                }
                .overlay(alignment: .bottom) {
                    if let message = browser.errorMessage {
                        ErrorBanner(message: message) { browser.errorMessage = nil }
                            .padding(12)
                    }
                }
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { padToolbar }
            }
        }

        @ToolbarContentBuilder
        private var padToolbar: some ToolbarContent {
            ToolbarItemGroup(placement: .topBarLeading) {
                Button {
                    browser.goBack()
                } label: {
                    Label(t("Back"), systemImage: "chevron.backward")
                }
                .disabled(!browser.canGoBack)
                Button {
                    browser.goForward()
                } label: {
                    Label(t("Forward"), systemImage: "chevron.forward")
                }
                .disabled(!browser.canGoForward)
                Button {
                    browser.reloadOrStop()
                } label: {
                    if browser.isLoading {
                        Label(t("Stop"), systemImage: "xmark")
                    } else {
                        Label(t("Reload"), systemImage: "arrow.clockwise")
                    }
                }
                .disabled(!browser.canReload)
            }
            ToolbarItem(placement: .principal) {
                AddressField(model: browser, height: 36)
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button {
                    browser.toggleBookmark()
                } label: {
                    Label(
                        t("Add Bookmark"),
                        systemImage: browser.isSelectedPageBookmarked ? "book.fill" : "book")
                }
                .disabled(browser.selectedTab?.isStartPage != false)
                Button {
                    browser.newTab()
                } label: {
                    Label(t("New Tab"), systemImage: "plus")
                }
                Button {
                    sheet = .settings
                } label: {
                    Label(t("Settings"), systemImage: "gearshape")
                }
            }
        }
    }
#endif
