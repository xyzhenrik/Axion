#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// Safari's iPhone layout on iOS 26, built from the system's own adaptive components: the page
    /// fills the screen above a bottom toolbar (Back, the system search field as the Smart Search
    /// field, the tab overview and a More menu). The toolbar is a real `.bottomBar`, so the page
    /// lays out above it (a web page never sits under it; the start page scrolls under it with
    /// the system's scroll edge effect).
    ///
    /// Scrolling a page down minimizes the bar to a small glass capsule with the site's name
    /// (`BrowserModel.barsMinimized`); scrolling up, the top of the page or a tap brings it back.
    /// The desktop sidebar's content is here too: the tab sets (normal, Private, Tab Groups) in
    /// the tab overview, Quick Access and Settings in the More menu, each opening the same sheet
    /// as the sidebar's row.
    struct PhoneBrowserView: View {
        @Bindable var browser: BrowserModel
        @Binding var sheet: MobileSheet?
        @Binding var showsOverview: Bool
        let zoom: Namespace.ID
        @Environment(\.localizer) private var t
        @Environment(\.accessibilityReduceMotion) private var reduceMotion
        @State private var searching = false

        // Written out: a private `@State` would make the memberwise initializer private.
        init(browser: BrowserModel, sheet: Binding<MobileSheet?>, showsOverview: Binding<Bool>, zoom: Namespace.ID) {
            self.browser = browser
            _sheet = sheet
            _showsOverview = showsOverview
            self.zoom = zoom
        }

        var body: some View {
            NavigationStack {
                BrowserPageView(model: browser)
                    .matchedTransitionSource(id: TabOverview.zoomSource, in: zoom)
                    .overlay(alignment: .top) {
                        if let message = browser.errorMessage {
                            ErrorBanner(message: message) { browser.errorMessage = nil }
                                .padding(12)
                        }
                    }
                    .toolbarVisibility(.hidden, for: .navigationBar)
                    .toolbarVisibility(minimized ? .hidden : .automatic, for: .bottomBar)
                    .toolbar { bottomBar }
                    .safeAreaBar(edge: .bottom, spacing: 0) {
                        if minimized { minimizedBar }
                    }
                    .searchable(
                        text: addressBinding, isPresented: $searching,
                        prompt: Text(t("Search or enter website name"))
                    )
                    .searchSuggestions { suggestions }
                    .onSubmit(of: .search) {
                        browser.submitAddress()
                        searching = false
                    }
                    .onChange(of: searching) {
                        if searching {
                            browser.isEditingAddress = true
                            browser.barsMinimized = false
                            browser.syncAddress()
                        } else {
                            browser.endEditing()
                        }
                    }
                    .onChange(of: browser.addressText) {
                        if searching { browser.addressEdited() }
                    }
                    .onChange(of: browser.isEditingAddress) {
                        // A suggestion or a bookmark opened a page.
                        if !browser.isEditingAddress && searching { searching = false }
                    }
                    .onChange(of: browser.addressFocusRequest) {
                        searching = true
                    }
                    .animation(reduceMotion ? nil : .smooth(duration: 0.25), value: minimized)
            }
        }

        private var minimized: Bool {
            browser.barsMinimized && !searching
        }

        /// The search field shows the site's name until it is tapped, then the whole address.
        private var addressBinding: Binding<String> {
            Binding(
                get: { searching ? browser.addressText : displayAddress },
                set: { browser.addressText = $0 })
        }

        /// The host without `www.` (empty on the start page, so the field shows its prompt).
        private var displayAddress: String {
            guard let host = browser.selectedTab?.page.url?.host() else { return "" }
            return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
        }

        @ToolbarContentBuilder
        private var bottomBar: some ToolbarContent {
            ToolbarItem(placement: .bottomBar) {
                Button {
                    browser.goBack()
                } label: {
                    Label(t("Back"), systemImage: "chevron.backward")
                }
                .disabled(!browser.canGoBack)
            }
            ToolbarSpacer(.fixed, placement: .bottomBar)
            DefaultToolbarItem(kind: .search, placement: .bottomBar)
            ToolbarSpacer(.fixed, placement: .bottomBar)
            ToolbarItemGroup(placement: .bottomBar) {
                // A tap shows the overview; a long press offers new tabs (as in Safari).
                Menu {
                    Button {
                        browser.newTab()
                    } label: {
                        Label(t("New Tab"), systemImage: "plus.square.on.square")
                    }
                    Button {
                        browser.newPrivateTab()
                    } label: {
                        Label(t("New Private Tab"), systemImage: "hand.raised")
                    }
                    Divider()
                    Button(role: .destructive) {
                        browser.closeSelectedTab()
                    } label: {
                        Label(t("Close Tab"), systemImage: "xmark")
                    }
                } label: {
                    Label(t("Show All Tabs"), systemImage: "square.on.square")
                } primaryAction: {
                    browser.endEditing()
                    // The shown page is pictured as it is now, for its card.
                    browser.prepareOverview()
                    showsOverview = true
                }
                moreMenu
            }
        }

        /// Page actions, then the desktop sidebar's Quick Access rows.
        private var moreMenu: some View {
            Menu {
                Section {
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
                    Button {
                        browser.toggleBookmark()
                    } label: {
                        if browser.isSelectedPageBookmarked {
                            Label(t("Remove Bookmark"), systemImage: "book.fill")
                        } else {
                            Label(t("Add Bookmark"), systemImage: "book")
                        }
                    }
                    .disabled(browser.selectedTab?.isStartPage != false)
                    Button {
                        browser.addSelectedToReadingList()
                    } label: {
                        Label(t("Add to Reading List"), systemImage: "eyeglasses")
                    }
                    .disabled(!browser.canAddSelectedToReadingList)
                    Button {
                        browser.showStartPage()
                    } label: {
                        Label(t("Start Page"), systemImage: "star")
                    }
                }
                Section(t("Quick Access")) {
                    quickAccess(t("Bookmarks"), "book", .bookmarks)
                    quickAccess(t("Reading List"), "eyeglasses", .readingList)
                    quickAccess(t("History"), "clock", .history)
                    quickAccess(t("Playlist"), "list.and.film", .playlist)
                    quickAccess(t("Downloads"), "arrow.down.circle", .downloads)
                    quickAccess(t("Passwords"), "key", .passwords)
                    Button {
                        sheet = .settings
                    } label: {
                        Label(t("Settings"), systemImage: "gearshape")
                    }
                }
            } label: {
                Label(t("More"), systemImage: "ellipsis")
            }
        }

        private func quickAccess(_ title: String, _ systemImage: String, _ panel: QuickAccessPanel) -> some View {
            Button {
                sheet = .quickAccess(panel)
            } label: {
                Label(title, systemImage: systemImage)
            }
        }

        /// The search hits of the core's "search everything" while typing.
        @ViewBuilder
        private var suggestions: some View {
            ForEach(browser.suggestions) { hit in
                Button {
                    browser.open(hit)
                    searching = false
                } label: {
                    Label {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(hit.displayTitle).lineLimit(1)
                            Text(hit.url)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                    } icon: {
                        FaviconView(address: hit.url, size: 20)
                    }
                }
            }
        }

        /// The minimized bar: the site's name in a small glass capsule; a tap brings the bar back.
        private var minimizedBar: some View {
            Button {
                browser.barsMinimized = false
            } label: {
                HStack(spacing: 4) {
                    if browser.selectedTab?.page.url?.scheme == "https" {
                        Image(systemName: "lock.fill").imageScale(.small)
                    }
                    Text(displayAddress.isEmpty ? t("Start Page") : displayAddress)
                        .font(.footnote.weight(.medium))
                        .lineLimit(1)
                }
                .padding(.horizontal, 14)
                .frame(height: 30)
                .contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .glassEffect(.regular.interactive(), in: .capsule)
            .frame(maxWidth: .infinity)
            .padding(.bottom, 4)
            .accessibilityHint(t("Shows the toolbar"))
        }
    }
#endif
