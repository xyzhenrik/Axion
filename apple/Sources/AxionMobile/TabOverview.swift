#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// Safari's iPhone tab overview: a grid of cards of the shown tab set (tap: show the tab,
    /// x: close it; a pinned tab shows a pin instead and comes first; the speaker mutes or
    /// unmutes a tab that plays audio; the context menu has Mute, Pin and Close Tab). The bottom bar holds New Tab, the tab sets as the desktop
    /// sidebar lists them ("N Tabs", Private, the Tab Groups, New Tab Group) and Done. It opens
    /// with a zoom out of the page (`zoomSource`). Each card shows the page's picture
    /// (`BrowserModel.thumbnails`, top aligned and filled), the start page tab the live start page
    /// scaled down; a page not pictured yet shows its own background colour, blank.
    struct TabOverview: View {
        /// The zoom transition's source: the page view of the iPhone layout.
        static let zoomSource = "page"

        let browser: BrowserModel
        let dismiss: () -> Void
        @Environment(\.localizer) private var t
        @State private var namingGroup = false
        @State private var groupName = ""
        @State private var query = ""
        @Environment(\.accessibilityReduceMotion) private var reduceMotion

        private let columns = [GridItem(.adaptive(minimum: 150, maximum: 240), spacing: 14)]

        // Written out: a private `@State` would make the memberwise initializer private.
        init(browser: BrowserModel, dismiss: @escaping () -> Void) {
            self.browser = browser
            self.dismiss = dismiss
        }

        var body: some View {
            let shown = browser.visibleTabs(matching: query)
            NavigationStack {
                ScrollView {
                    LazyVGrid(columns: columns, spacing: 14) {
                        ForEach(shown) { tab in
                            TabCard(
                                tab: tab,
                                browser: browser,
                                title: tab.displayTitle(t),
                                isSelected: tab.id == browser.selectedTabID,
                                closeLabel: t("Close Tab"),
                                select: {
                                    browser.select(tab.id)
                                    dismiss()
                                },
                                close: {
                                    withAnimation(AxionMotion.swap.animation(reduceMotion: reduceMotion)) {
                                        browser.close(tab.id)
                                    }
                                })
                            // Cards pop in (a new tab) and shrink away (a closed one).
                            .transition(
                                reduceMotion ? .opacity : .scale(scale: 0.8).combined(with: .opacity))
                        }
                    }
                    .padding(16)
                    // The other cards flow into the gap with the desktop's reorder spring.
                    .axionAnimation(.reorder, value: shown.map(\.id))
                    .overlay {
                        if !query.isEmpty && shown.isEmpty {
                            ContentUnavailableView.search(text: query)
                        }
                    }
                }
                .scrollDismissesKeyboard(.interactively)
                .background(Color(uiColor: .systemGroupedBackground))
                .navigationTitle(title(of: browser.shownSet))
                .navigationBarTitleDisplayMode(.inline)
                // Safari's tab search: the system search field in the bottom bar.
                .searchable(text: $query, prompt: Text(t("Search Tabs")))
                .toolbar {
                    // Done is always one tap away at the top, never inside a menu.
                    ToolbarItem(placement: .topBarTrailing) {
                        Button(t("Done"), action: dismiss)
                            .fontWeight(.semibold)
                            .buttonStyle(.glassProminent)
                    }
                    ToolbarItem(placement: .bottomBar) {
                        Button {
                            browser.newTab()
                            dismiss()
                        } label: {
                            Label(t("New Tab"), systemImage: "plus")
                        }
                    }
                    ToolbarSpacer(.flexible, placement: .bottomBar)
                    DefaultToolbarItem(kind: .search, placement: .bottomBar)
                    ToolbarSpacer(.flexible, placement: .bottomBar)
                    ToolbarItem(placement: .bottomBar) {
                        setMenu
                    }
                }
                .alert(t("New Tab Group"), isPresented: $namingGroup) {
                    TextField(t("Group Name"), text: $groupName)
                    Button(t("Create")) { browser.newGroup(name: groupName) }
                    Button(t("Cancel"), role: .cancel) {}
                }
            }
        }

        /// The tab sets, as the desktop sidebar lists them.
        private var setMenu: some View {
            Menu {
                setButton(.normal, systemImage: "square.on.square")
                if browser.shownSet == .normal || browser.shownSet == .privateTabs
                    || !browser.members(of: .privateTabs).isEmpty
                {
                    setButton(.privateTabs, systemImage: "hand.raised.fill")
                }
                if !browser.groups.isEmpty {
                    Section(t("Tab Groups")) {
                        ForEach(browser.groups) { group in
                            setButton(.group(group.id), systemImage: "square.grid.2x2")
                        }
                    }
                }
                Divider()
                Button {
                    groupName = ""
                    namingGroup = true
                } label: {
                    Label(t("New Tab Group"), systemImage: "plus.square.on.square")
                }
            } label: {
                HStack(spacing: 4) {
                    Text(title(of: browser.shownSet))
                        .fontWeight(.semibold)
                        .lineLimit(1)
                    Image(systemName: "chevron.down")
                        .imageScale(.small)
                }
            }
        }

        private func setButton(_ set: TabSet, systemImage: String) -> some View {
            Button {
                browser.show(set)
            } label: {
                if browser.shownSet == set {
                    Label(title(of: set), systemImage: "checkmark")
                } else {
                    Label(title(of: set), systemImage: systemImage)
                }
            }
        }

        /// "N Tabs", "Private" or the group's name.
        private func title(of set: TabSet) -> String {
            switch set {
            case .normal:
                let count = browser.members(of: .normal).count
                let format = count == 1 ? t("{n} Tab") : t("{n} Tabs")
                return format.replacingOccurrences(of: "{n}", with: String(count))
            case .privateTabs:
                return t("Private")
            case .group(let id):
                let name = browser.groups.first { $0.id == id }?.name ?? ""
                return name.isEmpty ? t("Untitled Group") : name
            }
        }
    }

    private struct TabCard: View {
        let tab: BrowserTab
        let browser: BrowserModel
        let title: String
        let isSelected: Bool
        let closeLabel: String
        let select: () -> Void
        let close: () -> Void

        var body: some View {
            VStack(spacing: 0) {
                HStack(spacing: 6) {
                    if tab.isStartPage {
                        Image(systemName: "star.fill")
                            .font(.system(size: 11))
                            .foregroundStyle(.tint)
                            .frame(width: 16, height: 16)
                    } else {
                        FaviconView(url: tab.page.url, size: 16, isPrivate: tab.isPrivate)
                    }
                    Text(title)
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    if browser.showsAudioIndicator && tab.showsSpeaker {
                        TabSpeakerButton(isMuted: tab.page.isMuted, glyphSize: 11, side: 28) {
                            browser.toggleMute(tab.id)
                        }
                    }
                    if tab.isPinned {
                        // Pinned: no close button (Unpin or Close Tab in the menu).
                        Image(systemName: "pin.fill")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(.secondary)
                            .frame(width: 28, height: 28)
                            .accessibilityHidden(true)
                    } else {
                        Button(action: close) {
                            Image(systemName: "xmark")
                                .font(.system(size: 11, weight: .bold))
                                .frame(width: 28, height: 28)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(.secondary)
                        .accessibilityLabel(closeLabel)
                    }
                }
                .padding(.leading, 10)
                .padding(.trailing, 2)
                .frame(height: 32)
                picture
                    .frame(height: 180)
                    .frame(maxWidth: .infinity)
                    .clipped()
            }
            .background(Color(uiColor: .tertiarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .strokeBorder(
                        isSelected ? Color.accentColor : Color.primary.opacity(0.08), lineWidth: isSelected ? 3 : 1)
            }
            .contentShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .onTapGesture(perform: select)
            .contextMenu {
                TabMenuItems(model: browser, tab: tab)
            }
            .accessibilityElement(children: .contain)
            .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
        }

        /// The page's picture, top aligned and filling the card; the start page live and scaled
        /// down; before the first picture, the page's own background colour (blank, no stand-in).
        @ViewBuilder
        private var picture: some View {
            if tab.isStartPage {
                StartPagePreview(browser: browser)
            } else {
                Rectangle()
                    .fill(pageBackground)
                    .overlay(alignment: .top) {
                        if let image = browser.thumbnail(of: tab.id) {
                            Image(platformImage: image)
                                .resizable()
                                .interpolation(.high)
                                .aspectRatio(contentMode: .fill)
                        }
                    }
                    .accessibilityHidden(true)
            }
        }

        private var pageBackground: Color {
            browser.pageBackgroundColor(of: tab.id).map { Color(uiColor: $0) } ?? Color(uiColor: .systemBackground)
        }
    }

    /// The start page as it is (the same view, live), laid out at a phone's width and scaled to
    /// the card; it does not take taps (the card does).
    private struct StartPagePreview: View {
        let browser: BrowserModel
        /// The width the start page is laid out at before it is scaled down.
        private let layoutWidth: CGFloat = 400

        var body: some View {
            GeometryReader { proxy in
                let scale = max(proxy.size.width, 1) / layoutWidth
                StartPageContent(model: browser)
                    .frame(width: layoutWidth, height: proxy.size.height / scale, alignment: .topLeading)
                    .scaleEffect(scale, anchor: .topLeading)
            }
            .background(Color(uiColor: .systemBackground))
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
#endif
