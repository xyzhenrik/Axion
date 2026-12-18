#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// The iPad layout: the Mac window (`AxionMac/BrowserWindow.swift`) with the system's own
    /// iPadOS components. The floating glass sidebar with the desktop sidebar's content
    /// (`LibrarySidebar`: tab sets, Private, Tab Groups, Quick Access, Settings); toolbar items in
    /// system glass groups (Back/Forward, the Smart Search field in its own glass capsule with
    /// Reload at its end, Bookmark and New Tab, Settings); the glass tab bar as a safe-area bar
    /// at the top of the detail column. A web page lays out below the tab bar; the start page
    /// scrolls under it with the soft scroll edge effect.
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
                    .safeAreaBar(edge: .top, spacing: 0) {
                        // Safari: no tab bar for a single tab; it slides in with the second tab.
                        if showsTabBar {
                            TabStrip(model: browser)
                                .transition(.move(edge: .top).combined(with: .opacity))
                        }
                    }
                    .animation(
                        AxionMotion.popover.animation(reduceMotion: reduceMotion), value: showsTabBar)
                    .overlay(alignment: .top) {
                        if browser.showsSuggestions {
                            SuggestionsPanel(model: browser)
                                .padding(.top, 4)
                                .padding(.horizontal, 24)
                                .axionPopoverTransition()
                        }
                    }
                    .axionAnimation(.popover, value: browser.showsSuggestions)
                    .overlay(alignment: .bottom) {
                        if let message = browser.errorMessage {
                            ErrorBanner(message: message) { browser.errorMessage = nil }
                                .padding(12)
                        }
                    }
                    .popupNotice(browser)
                    .onGeometryChange(for: CGFloat.self) { proxy in
                        proxy.size.width
                    } action: { width in
                        detailWidth = width
                    }
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar { padToolbar }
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
            }
            // The field is its own glass capsule; the item's shared glass background would put
            // glass on glass.
            ToolbarItem(placement: .principal) {
                AddressField(
                    model: browser, height: PadToolbarLayout.capsuleHeight, width: addressWidth, style: .glass, showsReload: true,
                    openSettings: { sheet = .settings })
            }
            .sharedBackgroundVisibility(.hidden)
            ToolbarItemGroup(placement: .topBarTrailing) {
                if tier == .wide {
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
                }
                if tier != .narrow {
                    Button {
                        browser.newTab()
                    } label: {
                        Label(t("New Tab"), systemImage: "plus")
                    }
                }
                // The tab overview (as the iPhone's tabs button); Settings is in the More menu
                // and the sidebar.
                Button {
                    openOverview()
                } label: {
                    Label(t("Show All Tabs"), systemImage: "square.on.square")
                }
            }
            ToolbarSpacer(.fixed, placement: .topBarTrailing)
            ToolbarItem(placement: .topBarTrailing) {
                moreMenu
            }
        }

        /// What the toolbar has no room for at the current width, and Settings.
        private var moreMenu: some View {
            Menu {
                if tier != .wide {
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
                }
                Button {
                    browser.addSelectedToPlaylist()
                } label: {
                    Label(t("Add to Playlist"), systemImage: "text.badge.plus")
                }
                .disabled(!browser.canAddSelectedToPlaylist)
                if tier == .narrow {
                    Button {
                        browser.newTab()
                    } label: {
                        Label(t("New Tab"), systemImage: "plus")
                    }
                }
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
#endif
