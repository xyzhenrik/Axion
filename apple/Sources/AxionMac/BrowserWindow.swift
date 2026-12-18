import AxionKit
import AxionUI
import SwiftUI

/// The browser window, after Safari on macOS 26 ("Separate" tab layout): the system's floating
/// glass sidebar with tabs and the library; a unified toolbar without a title whose items sit in
/// glass groups (Back/Forward, the Smart Search field in its own glass capsule with Reload at
/// its end, Bookmark and New Tab, Settings); the glass tab bar under it as a safe-area bar, so
/// the start page scrolls under it with the soft scroll edge effect.
struct BrowserWindow: View {
    let model: BrowserModel
    let openSettingsAtLaunch: Bool
    @Environment(\.localizer) private var t
    @Environment(\.openSettings) private var openSettings
    @State private var columns: NavigationSplitViewVisibility
    /// The detail column's width; the address field is sized from it so the toolbar never has
    /// to move items into its overflow menu.
    @State private var detailWidth: CGFloat = 800

    init(model: BrowserModel, openSettingsAtLaunch: Bool, showsSidebar: Bool = true) {
        self.model = model
        self.openSettingsAtLaunch = openSettingsAtLaunch
        _columns = State(initialValue: showsSidebar ? .all : .detailOnly)
    }

    var body: some View {
        NavigationSplitView(columnVisibility: $columns) {
            LibrarySidebar(model: model, openSettings: { openSettings() })
                .navigationSplitViewColumnWidth(min: 200, ideal: 240, max: 320)
        } detail: {
            page
                .safeAreaBar(edge: .top, spacing: 0) {
                    TabStrip(model: model)
                }
                .overlay(alignment: .top) {
                    if model.showsSuggestions {
                        SuggestionsPanel(model: model)
                            .padding(.top, 4)
                            .padding(.horizontal, 24)
                            .axionPopoverTransition()
                    }
                }
                .axionAnimation(.popover, value: model.showsSuggestions)
                .overlay(alignment: .bottom) {
                    if let message = model.errorMessage {
                        ErrorBanner(message: message) { model.errorMessage = nil }
                            .padding(12)
                    }
                }
                .popupNotice(model)
                .onGeometryChange(for: CGFloat.self) { proxy in
                    proxy.size.width
                } action: { width in
                    detailWidth = width
                }
        }
        .frame(minWidth: 520, minHeight: 360)
        // Covers the private tabs while they are locked (Touch ID or password) or the app is inactive.
        .privateTabLock(model)
        // The window keeps its title (Window menu, Mission Control, VoiceOver); the toolbar
        // shows the Smart Search field instead, as Safari does.
        .navigationTitle(model.selectedTab?.displayTitle(t) ?? "Axion")
        .toolbar(removing: .title)
        .toolbar { toolbar }
        .addBookmarkSheet(model)
        .sheet(
            isPresented: Binding(
                get: { model.showsWebsiteSettings }, set: { model.showsWebsiteSettings = $0 })
        ) {
            WebsiteSettingsView(model: model) { model.showsWebsiteSettings = false }
        }
        // An in-app Settings link (Shields, a denied permission, ...): select its pane, then show
        // the window.
        .onChange(of: model.requestedSettings) {
            guard let destination = model.requestedSettings else { return }
            model.requestedSettings = nil
            AppContext.settings?.open(destination)
            openSettings()
        }
        .task {
            guard openSettingsAtLaunch else { return }
            try? await Task.sleep(nanoseconds: 600_000_000)
            openSettings()
        }
    }

    @ViewBuilder
    private var page: some View {
        if model.selectedTab?.isStartPage == false, let host = model.selectedHost {
            PageHostView(host: host)
        } else {
            StartPage(model: model)
        }
    }

    /// What is left for the field once the other toolbar groups have their room.
    private var addressWidth: CGFloat {
        min(max(detailWidth - 300, 200), 640)
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .navigation) {
            Button {
                model.goBack()
            } label: {
                Label(t("Back"), systemImage: "chevron.backward")
            }
            .disabled(!model.canGoBack)
            .help(t("Back"))
            Button {
                model.goForward()
            } label: {
                Label(t("Forward"), systemImage: "chevron.forward")
            }
            .disabled(!model.canGoForward)
            .help(t("Forward"))
        }
        // The field is its own glass capsule; the item's shared glass background would put
        // glass on glass.
        ToolbarItem(placement: .principal) {
            AddressField(
                model: model, width: addressWidth, style: .glass, showsReload: true,
                openSettings: { openSettings() })
        }
        .sharedBackgroundVisibility(.hidden)
        ToolbarItemGroup(placement: .primaryAction) {
            Button {
                model.beginAddBookmark()
            } label: {
                Label(t("Add Bookmark"), systemImage: model.isSelectedPageBookmarked ? "book.fill" : "book")
            }
            .disabled(!model.canAddBookmark)
            .help(t("Add Bookmark"))
            Button {
                model.addSelectedToReadingList()
            } label: {
                Label(t("Add to Reading List"), systemImage: "eyeglasses")
            }
            .disabled(!model.canAddSelectedToReadingList)
            .help(t("Add to Reading List"))
            Button {
                model.newTab()
            } label: {
                Label(t("New Tab"), systemImage: "plus")
            }
            .help(t("New Tab"))
        }
        // Safari's downloads button: with a progress ring while files come in, from the first
        // download on.
        if !model.downloads.isEmpty {
            ToolbarItem(placement: .primaryAction) {
                DownloadsToolbarButton(model: model)
            }
        }
        ToolbarSpacer(.fixed, placement: .primaryAction)
        ToolbarItem(placement: .primaryAction) {
            Button {
                openSettings()
            } label: {
                Label(t("Settings"), systemImage: "gearshape")
            }
            .help(t("Settings"))
        }
    }
}
