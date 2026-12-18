#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// Safari's iPhone tab overview: a grid of cards of the shown tab set (tap: show the tab,
    /// x: close it; a pinned tab shows a pin instead and comes first; the speaker mutes or
    /// unmutes a tab that plays audio; the context menu has Mute, Pin and Close Tab). The top bar holds the search (a magnifier that grows into a field) and the tab sets as the
    /// desktop sidebar lists them ("N Tabs" in the middle: Private, the Tab Groups, New Tab Group);
    /// the bottom bar holds New Tab and Done. It opens
    /// with the page shrinking into its own card and closes with the chosen card zooming up to the
    /// full page (`OverviewPresenter`; the cards report where their pictures are). Each card shows the page's picture
    /// (`BrowserModel.thumbnails`, top aligned and filled), the start page tab the live start page
    /// scaled down; a page not pictured yet shows its own background colour, blank.
    struct TabOverview: View {
        /// A card's header and picture heights (the zoom lands on the picture).
        static let headerHeight: CGFloat = 32
        static let pictureHeight: CGFloat = 180
        /// A card's corner radius.
        static let cardRadius: CGFloat = 14

        let browser: BrowserModel
        let dismiss: () -> Void
        /// Where the cards' pictures are on screen (`OverviewPresenter` zooms into them).
        let frames: OverviewCardFrames
        /// The card the zoom is drawing instead (it shows after the zoom).
        let hiddenTab: UUID?
        @Environment(\.localizer) private var t
        @State private var namingGroup = false
        @State private var groupName = ""
        @State private var query = ""
        /// The search field is open (otherwise only the magnifier shows).
        @State private var searching = false
        @FocusState private var searchFocused: Bool
        @Environment(\.accessibilityReduceMotion) private var reduceMotion

        private let columns = [GridItem(.adaptive(minimum: 150, maximum: 240), spacing: 14)]

        // Written out: a private `@State` would make the memberwise initializer private.
        init(
            browser: BrowserModel, frames: OverviewCardFrames, hiddenTab: UUID?, dismiss: @escaping () -> Void
        ) {
            self.browser = browser
            self.frames = frames
            self.hiddenTab = hiddenTab
            self.dismiss = dismiss
        }

        var body: some View {
            let shown = browser.visibleTabs(matching: query)
            ScrollViewReader { reader in
            ScrollView {
                LazyVGrid(columns: columns, spacing: 14) {
                    ForEach(shown) { tab in
                        TabCard(
                            tab: tab,
                            browser: browser,
                            title: tab.displayTitle(t),
                            isSelected: tab.id == browser.selectedTabID,
                            closeLabel: t("Close Tab"),
                            isHidden: tab.id == hiddenTab,
                            frames: frames,
                            select: {
                                browser.select(tab.id)
                                dismiss()
                            },
                            close: {
                                withAnimation(AxionMotion.reorder.animation(reduceMotion: reduceMotion)) {
                                    browser.close(tab.id)
                                }
                            })
                        // The grid's body runs again for any change of any tab (`visibleTabs`
                        // reads `tabs`); a card whose own values are the same is not redrawn.
                        .equatable()
                        // Cards pop in (a new tab) and shrink away (a closed one).
                        .transition(
                            reduceMotion ? .opacity : .scale(scale: 0.8).combined(with: .opacity))
                    }
                }
                .padding(16)
                // No implicit animation on the whole grid: it would also run while the overview
                // zooms open. Closing a card and searching animate their own change
                // (`withAnimation` at the call site), so the other cards flow into the gap.
                .overlay {
                    if !query.isEmpty && shown.isEmpty {
                        ContentUnavailableView.search(text: query)
                    }
                }
            }
            .scrollDismissesKeyboard(.interactively)
            // The shown tab's card is in view when the overview opens (the zoom needs its place).
            .onAppear {
                if let id = browser.selectedTabID, shown.contains(where: { $0.id == id }) {
                    reader.scrollTo(id, anchor: .center)
                }
            }
            }
            // Searching blurs the grid (Safari); closing the search brings it back with a spring.
            .blur(radius: searching ? 14 : 0)
            .animation(AxionMotion.overview.animation(reduceMotion: reduceMotion), value: searching)
            .background(Color(uiColor: .systemGroupedBackground))
            .safeAreaInset(edge: .top, spacing: 0) { topBar }
            .safeAreaInset(edge: .bottom, spacing: 0) { bottomBar }
            .alert(t("New Tab Group"), isPresented: $namingGroup) {
                TextField(t("Group Name"), text: $groupName)
                Button(t("Create")) { browser.newGroup(name: groupName) }
                Button(t("Cancel"), role: .cancel) {}
            }
        }

        private var motion: Animation { AxionMotion.selection.animation(reduceMotion: reduceMotion) }

        /// Safari's top row: the magnifier (top left), the tab groups next to it and the "..."
        /// menu (top right). Searching moves the field to the bottom, above the keyboard.
        private var topBar: some View {
            HStack(spacing: 10) {
                circleButton("magnifyingglass", label: t("Search Tabs")) {
                    withAnimation(motion) { searching = true }
                }
                Menu {
                    groupsMenuContent
                } label: {
                    circleLabel("line.3.horizontal.decrease")
                }
                .accessibilityLabel(t("Tab Groups"))
                Spacer()
                Menu {
                    moreMenuContent
                } label: {
                    circleLabel("ellipsis")
                }
                .accessibilityLabel(t("More"))
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            // White (primary), not the accent: the menus' labels are tinted otherwise.
            .tint(.primary)
            .opacity(searching ? 0.4 : 1)
            .disabled(searching)
        }

        private func circleLabel(_ symbol: String) -> some View {
            Image(systemName: symbol)
                .font(.system(size: 17, weight: .medium))
                .foregroundStyle(.primary)
                .frame(width: 44, height: 44)
                .glassEffect(.regular.interactive(), in: Circle())
        }

        private func circleButton(_ symbol: String, label: String, action: @escaping () -> Void) -> some View {
            Button(action: action) { circleLabel(symbol) }
                .buttonStyle(.plain)
                .accessibilityLabel(label)
        }

        /// Safari's bottom row: New Tab, the Private | "N Tabs" switcher and Done (a round
        /// checkmark). While searching, the search field and its close button take its place.
        private var bottomBar: some View {
            Group {
                if searching {
                    searchBar
                        .transition(
                            reduceMotion ? .opacity : .opacity.combined(with: .scale(scale: 0.95, anchor: .bottom)))
                } else {
                    HStack {
                        circleButton("plus", label: t("New Tab")) {
                            browser.newTab()
                            dismiss()
                        }
                        Spacer()
                        setSwitcher
                        Spacer()
                        Button(action: dismiss) {
                            // The same 44 pt circle as the '+', in the accent colour.
                            Image(systemName: "checkmark")
                                .font(.system(size: 17, weight: .bold))
                                .foregroundStyle(.white)
                                .frame(width: 44, height: 44)
                                .glassEffect(.regular.tint(.accentColor).interactive(), in: Circle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(t("Done"))
                    }
                    .transition(.opacity)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
        }

        private var searchBar: some View {
            HStack(spacing: 10) {
                HStack(spacing: 6) {
                    Image(systemName: "magnifyingglass")
                        .foregroundStyle(.secondary)
                    TextField(t("Search Tabs"), text: $query.animation(motion))
                        .focused($searchFocused)
                        // The field exists only now: focusing it earlier did nothing.
                        .onAppear { searchFocused = true }
                        .submitLabel(.search)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                }
                .padding(.horizontal, 12)
                .frame(height: 44)
                .glassEffect(.regular.interactive(), in: Capsule())
                Button(action: endSearch) {
                    Image(systemName: "xmark")
                        .font(.system(size: 15, weight: .semibold))
                        .frame(width: 44, height: 44)
                        .glassEffect(.regular.interactive(), in: Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(t("Close"))
            }
        }

        private func endSearch() {
            searchFocused = false
            withAnimation(AxionMotion.overview.animation(reduceMotion: reduceMotion)) {
                query = ""
                searching = false
            }
        }

        /// Private | "N Tabs" (the name of the group while one is shown).
        private var setSwitcher: some View {
            let isPrivate = browser.shownSet == .privateTabs
            return HStack(spacing: 0) {
                segment(t("Private"), selected: isPrivate) { browser.show(.privateTabs) }
                segment(title(of: isPrivate ? .normal : browser.shownSet), selected: !isPrivate) {
                    if isPrivate { browser.show(.normal) }
                }
            }
            .padding(3)
            .glassEffect(.regular, in: Capsule())
        }

        private func segment(_ text: String, selected: Bool, action: @escaping () -> Void) -> some View {
            Button(action: action) {
                Text(text)
                    .font(.subheadline.weight(selected ? .semibold : .regular))
                    .foregroundStyle(selected ? Color.primary : Color.secondary)
                    .lineLimit(1)
                    .padding(.horizontal, 14)
                    .frame(height: 38)
                    .background {
                        if selected { Capsule().fill(Color.primary.opacity(0.12)) }
                    }
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(selected ? .isSelected : [])
        }

        /// The tab groups, as the desktop sidebar lists them, and New Tab Group.
        @ViewBuilder
        private var groupsMenuContent: some View {
            setButton(.normal, systemImage: "square.on.square")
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
        }

        /// The "..." menu: the actions on every tab of the shown set.
        @ViewBuilder
        private var moreMenuContent: some View {
            let tabs = browser.visibleTabs
            let links = browser.links(of: tabs)
            Button {
                groupName = ""
                namingGroup = true
            } label: {
                Label(t("New Tab Group"), systemImage: "plus.square.on.square")
            }
            Button {
                UIPasteboard.general.string = links.map(\.absoluteString).joined(separator: "\n")
            } label: {
                Label(
                    links.count == 1
                        ? t("Copy Link")
                        : t("Copy {n} Links").replacingOccurrences(of: "{n}", with: String(links.count)),
                    systemImage: "link")
            }
            .disabled(links.isEmpty)
            Button {
                browser.addBookmarks(for: tabs)
            } label: {
                Label(
                    links.count == 1
                        ? t("Add Bookmark")
                        : t("Add Bookmarks for {n} Tabs").replacingOccurrences(of: "{n}", with: String(links.count)),
                    systemImage: "book")
            }
            .disabled(links.isEmpty)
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

    private struct TabCard: View, Equatable {
        let tab: BrowserTab
        let browser: BrowserModel
        let title: String
        let isSelected: Bool
        let closeLabel: String
        /// The zoom draws this card's picture (and the card shows once it is done).
        let isHidden: Bool
        let frames: OverviewCardFrames
        let select: () -> Void
        let close: () -> Void

        /// What the card shows: the closures only act on `tab.id` and the model, so they are not
        /// compared; nor are the page values the card does not show (loading, back and forward,
        /// the Shields counter, the page's media), which change many times while a page loads.
        nonisolated static func == (lhs: TabCard, rhs: TabCard) -> Bool {
            // Written as separate checks: one long `&&` chain is slow to type-check.
            guard lhs.browser === rhs.browser, lhs.frames === rhs.frames else { return false }
            guard sameTab(lhs.tab, rhs.tab) else { return false }
            guard lhs.title == rhs.title, lhs.closeLabel == rhs.closeLabel else { return false }
            return lhs.isSelected == rhs.isSelected && lhs.isHidden == rhs.isHidden
        }

        /// The tab values a card shows (its header, picture and menu).
        nonisolated private static func sameTab(_ a: BrowserTab, _ b: BrowserTab) -> Bool {
            guard a.id == b.id, a.tabSet == b.tabSet, a.isPinned == b.isPinned else { return false }
            guard a.startsAtHome == b.startsAtHome, a.showsHome == b.showsHome else { return false }
            guard a.page.url == b.page.url, a.page.isMuted == b.page.isMuted else { return false }
            return a.page.isPlayingAudio == b.page.isPlayingAudio
        }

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
                .frame(height: TabOverview.headerHeight)
                TabPicture(tab: tab, browser: browser)
                    .frame(height: TabOverview.pictureHeight)
                    .frame(maxWidth: .infinity)
                    .clipped()
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame in
                        frames.pictures[tab.id] = frame
                    }
                    .onDisappear { frames.pictures[tab.id] = nil }
                    .opacity(isHidden ? 0 : 1)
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
    }

    /// A tab's picture: the page's picture, top aligned and filling its frame; the start page
    /// live and scaled down; before the first picture, the page's own background colour (blank,
    /// no stand-in). The cards and the zoom (`OverviewPresenter`) draw the same view.
    struct TabPicture: View {
        let tab: BrowserTab
        let browser: BrowserModel
        /// A sharper picture than the card's (the zoom's, taken at the screen's width).
        var image: PlatformImage?

        var body: some View {
            if tab.isStartPage {
                StartPagePreview(browser: browser, tabID: tab.id, isPrivate: tab.isPrivate)
            } else {
                Rectangle()
                    .fill(pageBackground)
                    .overlay(alignment: .top) {
                        if let image = image ?? browser.thumbnail(of: tab.id) {
                            Image(platformImage: image)
                                .resizable()
                                .interpolation(.high)
                                .aspectRatio(contentMode: .fill)
                                .transition(.opacity)
                        }
                    }
                    .animation(.easeOut(duration: 0.2), value: browser.thumbnail(of: tab.id) != nil)
                    .accessibilityHidden(true)
            }
        }

        private var pageBackground: Color {
            browser.pageBackgroundColor(of: tab.id).map { Color(uiColor: $0) } ?? Color(uiColor: .systemBackground)
        }
    }

    /// Where the cards' pictures are on screen (global coordinates), by tab. A plain reference
    /// type, not state: the places change with every scrolled point.
    @MainActor
    final class OverviewCardFrames {
        var pictures: [UUID: CGRect] = [:]
    }

    /// The start page as it is (the same view, live), laid out at a phone's width and scaled to
    /// the card; it does not take taps (the card does).
    struct StartPagePreview: View {
        let browser: BrowserModel
        let tabID: UUID
        let isPrivate: Bool
        /// The width the start page is laid out at before it is scaled down.
        private let layoutWidth: CGFloat = 400

        var body: some View {
            GeometryReader { proxy in
                let scale = max(proxy.size.width, 1) / layoutWidth
                StartPageContent(model: browser, tabID: tabID, isPrivate: isPrivate)
                    .frame(width: layoutWidth, height: proxy.size.height / scale, alignment: .topLeading)
                    // One flattened layer: the card then scales and moves as a picture while the
                    // overview zooms, instead of laying the start page out again each frame.
                    .drawingGroup()
                    .scaleEffect(scale, anchor: .topLeading)
            }
            .background(Color(uiColor: .systemBackground))
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
#endif
