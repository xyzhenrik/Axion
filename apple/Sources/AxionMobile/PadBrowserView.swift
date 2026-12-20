#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// The iPad layout: the Mac window (`AxionMac/BrowserWindow.swift`) with the system's own
    /// iPadOS components. The floating glass sidebar with the desktop sidebar's content
    /// (`LibrarySidebar`: tab sets, Private, Tab Groups, Quick Access, Settings); toolbar items in
    /// system glass groups (Home, Back/Forward, the Smart Search field centred in its own glass
    /// capsule showing the site's host with Reload at its end, one bubble with Share, New Tab and
    /// the tab overview); the neutral flat tab bar as a safe-area bar at the top of the detail
    /// column. Toolbar and tab bar sit on one solid chrome surface, so the page (a web page lays
    /// out below the bars) and the start page never show through them.
    struct PadBrowserView: View {
        let browser: BrowserModel
        @Binding var sheet: MobileSheet?
        /// The tab overview (the toolbar's trailing button; `OverviewPresenter` draws it).
        @Binding var showsOverview: Bool
        @Environment(\.localizer) private var t
        @State private var columns: NavigationSplitViewVisibility
        /// The detail column's width; the address field is sized from it so the toolbar never
        /// moves items into its overflow menu.
        @State private var detailWidth: CGFloat = 800
        /// The toolbar field's frame (window coordinates): the address panel opens over it.
        @State private var fieldFrame: CGRect?
        /// The page's area (window coordinates), below the toolbar and the tab bar: the
        /// "Pop-up blocked" notice shows at its top.
        @State private var pageFrame: CGRect?
        /// The tab overview's sidebar button asks for the sidebar here.
        @Environment(\.overviewGeometry) private var overviewGeometry

        init(
            browser: BrowserModel, sheet: Binding<MobileSheet?>, showsOverview: Binding<Bool>, showsSidebar: Bool
        ) {
            self.browser = browser
            _sheet = sheet
            _showsOverview = showsOverview
            _columns = State(initialValue: showsSidebar ? .all : .detailOnly)
        }

        var body: some View {
            NavigationSplitView(columnVisibility: $columns) {
                LibrarySidebar(model: browser, openSettings: { sheet = .settings })
                    .navigationSplitViewColumnWidth(min: 240, ideal: 280, max: 340)
            } detail: {
                BrowserPageView(model: browser)
                    .onGeometryChange(for: CGRect.self) { proxy in
                        proxy.frame(in: .global)
                    } action: { frame in
                        pageFrame = frame
                    }
                    // The tab overview's zoom starts from (and ends on) this area; the overview
                    // covers this column only, so the sidebar stays beside it.
                    .reportsOverviewPage()
                    .safeAreaBar(edge: .top, spacing: 0) {
                        // Safari: no tab bar for a single tab; it slides in with the second tab.
                        // The bar sits on the same solid chrome surface as the toolbar above it
                        // (the desktop's bar background): the page never shows through.
                        VStack(spacing: 0) {
                            if showsTabBar {
                                TabStrip(model: browser, flat: true)
                                    .privateBarAppearance(isPrivate)
                                    .transition(.move(edge: .top).combined(with: .opacity))
                            }
                        }
                        .frame(maxWidth: .infinity)
                        .background(chrome)
                    }
                    .animation(
                        AxionMotion.popover.animation(reduceMotion: reduceMotion), value: showsTabBar)
                    .overlay(alignment: .bottom) {
                        if let message = browser.errorMessage {
                            ErrorBanner(message: message) { browser.errorMessage = nil }
                                .padding(12)
                        }
                    }
                    .onGeometryChange(for: CGFloat.self) { proxy in
                        proxy.size.width
                    } action: { width in
                        detailWidth = width
                    }
                    .navigationBarTitleDisplayMode(.inline)
                    // A solid bar behind the toolbar (not the page or the start page showing
                    // through); iPhone keeps its floating glass.
                    .toolbarBackground(chrome, for: .navigationBar)
                    .toolbarBackgroundVisibility(.visible, for: .navigationBar)
                    // A private tab: the toolbar's icons and glass groups draw dark (white icons).
                    .toolbarColorScheme(isPrivate ? .dark : nil, for: .navigationBar)
                    .animation(.smooth(duration: PrivateGlass.switchDuration), value: isPrivate)
                    .toolbar { padToolbar }
            }
            // The notice lies over the whole split view, so nothing of the toolbar or the
            // detail column is above it (in the detail column its buttons got no touches).
            .overlay {
                PadPopupNoticeLayer(browser: browser, page: pageFrame)
            }
            // Safari's address panel over the toolbar field while the address is edited.
            .overlay {
                if browser.isEditingAddress {
                    PadAddressPanel(browser: browser, field: fieldFrame, openSettings: { sheet = .settings })
                        .axionPopoverTransition()
                }
            }
            .axionAnimation(.popover, value: browser.isEditingAddress)
            .onChange(of: overviewGeometry?.sidebarRequests ?? 0) {
                withAnimation(.spring(duration: OverviewZoom.openDuration, bounce: 0)) { columns = .all }
            }
        }

        @Environment(\.accessibilityReduceMotion) private var reduceMotion

        private var showsTabBar: Bool {
            PadToolbarLayout.showsTabBar(tabCount: browser.visibleTabs.count)
        }

        private var tier: PadToolbarLayout.Tier { PadToolbarLayout.tier(detailWidth: detailWidth) }

        /// What is left for the field once the other toolbar groups have their room.
        private var addressWidth: CGFloat {
            PadToolbarLayout.addressWidth(detailWidth: detailWidth)
        }

        private func openOverview() {
            browser.endEditing()
            // The shown page is pictured as it is now, for its card.
            browser.prepareOverview()
            showsOverview = true
        }

        /// The chrome surface behind the toolbar and the tab bar: opaque, neutral, light and dark.
        static let chrome = Color(uiColor: .secondarySystemBackground)

        /// The shown tab is private: black bars.
        private var isPrivate: Bool { browser.showsPrivateChrome }

        /// The surface behind the toolbar and the tab bar: black for a private tab.
        private var chrome: Color { isPrivate ? PrivateGlass.surface : Self.chrome }

        /// The address of the shown web page, for Share (nil on the start page).
        private var shareURL: URL? {
            browser.selectedTabID.flatMap { browser.tabMenuPlan(for: $0)?.link }
        }

        private var homeButton: some View {
            Button {
                browser.showStartPage()
            } label: {
                Label(t("Home"), systemImage: "house")
            }
            .disabled(browser.selectedTab?.isStartPage != false)
        }

        private var backButton: some View {
            Button {
                browser.goBack()
            } label: {
                Label(t("Back"), systemImage: "chevron.backward")
            }
            .disabled(!browser.canGoBack)
        }

        private var forwardButton: some View {
            Button {
                browser.goForward()
            } label: {
                Label(t("Forward"), systemImage: "chevron.forward")
            }
            .disabled(!browser.canGoForward)
        }

        private var newTabButton: some View {
            Button {
                browser.newTab()
            } label: {
                Label(t("New Tab"), systemImage: "plus")
            }
        }

        /// The tab overview (as the iPhone's tabs button), always the right-most button.
        private var overviewButton: some View {
            Button {
                openOverview()
            } label: {
                Label(t("Show All Tabs"), systemImage: "square.on.square")
            }
        }

        /// Wide windows: sidebar toggle (the system's), Back/Forward, Home | the field, centred |
        /// one bubble with Share, New Tab and the tab overview. Narrow windows: Back/Forward, the
        /// field, the tab overview and More.
        @ToolbarContentBuilder
        private var padToolbar: some ToolbarContent {
            if tier == .full {
                ToolbarItemGroup(placement: .topBarLeading) {
                    backButton
                    forwardButton
                }
                ToolbarSpacer(.fixed, placement: .topBarLeading)
                ToolbarItem(placement: .topBarLeading) {
                    homeButton
                }
            } else {
                ToolbarItemGroup(placement: .topBarLeading) {
                    backButton
                    forwardButton
                }
            }
            // The field is its own glass capsule; the item's shared glass background would put
            // glass on glass. It asks for the whole column's width: the bar sizes it from its
            // ideal width (an address's text width alone left it short until a longer address
            // came) and gives it all the room between the button groups, centred.
            // It only shows the site: a tap opens the address panel (`PadAddressPanel`), which
            // covers it while the address is edited.
            ToolbarItem(placement: .principal) {
                AddressField(
                    model: browser, height: PadToolbarLayout.capsuleHeight, style: .glass,
                    showsReload: true, fillsWidth: true, collapsesToHost: true, openSettings: { sheet = .settings },
                    preferredWidth: detailWidth, editing: .opensPanel,
                    reportsFrame: { frame in
                        if fieldFrame != frame { fieldFrame = frame }
                    })
                .opacity(browser.isEditingAddress ? 0 : 1)
            }
            .sharedBackgroundVisibility(.hidden)
            if tier == .full {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    if let url = shareURL {
                        ShareLink(item: url) {
                            Label(t("Share"), systemImage: "square.and.arrow.up")
                        }
                    } else {
                        Button {
                        } label: {
                            Label(t("Share"), systemImage: "square.and.arrow.up")
                        }
                        .disabled(true)
                    }
                    newTabButton
                    overviewButton
                }
            } else {
                ToolbarItem(placement: .topBarTrailing) {
                    overviewButton
                }
                ToolbarSpacer(.fixed, placement: .topBarTrailing)
                ToolbarItem(placement: .topBarTrailing) {
                    moreMenu
                }
            }
        }

        /// What the narrow toolbar has no room for, and Settings.
        private var moreMenu: some View {
            Menu {
                Button {
                    browser.showStartPage()
                } label: {
                    Label(t("Home"), systemImage: "house")
                }
                .disabled(browser.selectedTab?.isStartPage != false)
                if let url = shareURL {
                    ShareLink(item: url) {
                        Label(t("Share"), systemImage: "square.and.arrow.up")
                    }
                }
                newTabButton
                Divider()
                Button {
                    browser.beginAddBookmark()
                } label: {
                    Label(
                        t("Add Bookmark"),
                        systemImage: browser.isSelectedPageBookmarked ? "book.fill" : "book")
                }
                .disabled(!browser.canAddBookmark)
                Button {
                    browser.addSelectedToReadingList()
                } label: {
                    Label(t("Add to Reading List"), systemImage: "eyeglasses")
                }
                .disabled(!browser.canAddSelectedToReadingList)
                Button {
                    browser.addSelectedToPlaylist()
                } label: {
                    Label(t("Add to Playlist"), systemImage: "text.badge.plus")
                }
                .disabled(!browser.canAddSelectedToPlaylist)
                PageTranslationMenuItems(controller: browser.translation)
                Button {
                    sheet = .websiteSettings
                } label: {
                    Label(t("Website Settings"), systemImage: "slider.horizontal.3")
                }
                .disabled(browser.websiteSettingsSite == nil)
                Divider()
                Button {
                    sheet = .settings
                } label: {
                    Label(t("Settings"), systemImage: "gearshape")
                }
            } label: {
                Label(t("More"), systemImage: "ellipsis")
            }
        }
    }

    /// The "Pop-up blocked" notice at the top of the page's area (`page`, window coordinates),
    /// drawn over the whole split view.
    private struct PadPopupNoticeLayer: View {
        let browser: BrowserModel
        let page: CGRect?

        var body: some View {
            GeometryReader { proxy in
                let origin = proxy.frame(in: .global).origin
                let area = page.map { $0.offsetBy(dx: -origin.x, dy: -origin.y) } ?? CGRect(origin: .zero, size: proxy.size)
                PopupNotice(model: browser)
                    .frame(width: max(area.width, 0))
                    .padding(.leading, max(area.minX, 0))
                    .padding(.top, max(area.minY, 0))
            }
        }
    }
#endif
