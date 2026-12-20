#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// Safari's tab overview: a grid of cards of the shown tab set (tap: show the tab, x: close
    /// it; a pinned tab shows a pin instead and comes first; the context menu has Mute, Pin and
    /// Close Tab), the title under each card. iPad (regular width): landscape cards with the
    /// page's aspect and every control at the top (the sidebar toggle while the sidebar is
    /// hidden, "...", the Tabs | Private switch in the middle, New Tab, the search that grows into
    /// a field, Done); iPhone: portrait cards, the search and the tab groups at the top, New Tab,
    /// Private | N Tabs and Done at the bottom. The switch is the system's segmented control on
    /// the iPhone and a glass capsule as tall as the round buttons on the iPad; the grid slides
    /// to the other set (a horizontal swipe on the grid switches too).
    ///
    /// `OverviewPresenter` opens and closes it: it zooms the page into its card (the cards
    /// report where their pictures are through `OverviewCardAnchors`) and fades the bars, the
    /// other cards and the titles in with Safari's timing (`chromeOpacity`, `cardsShown`,
    /// `titlesShown`).
    struct TabOverview: View {
        let browser: BrowserModel
        let accent: Color
        /// The page's area: the cards take its aspect.
        let pageSize: CGSize?
        /// The card the zoom is drawing instead (it shows after the zoom).
        let hiddenTab: UUID?
        /// The card the zoom landed on (shown whatever the other cards do).
        let landedTab: UUID?
        /// The page's picture taken on opening, for its own card (the zoom showed the same one).
        let heroImage: PlatformImage?
        let heroImageTab: UUID?
        let chromeOpacity: CGFloat
        let cardsShown: Bool
        let titlesShown: Bool
        /// iPad with the sidebar hidden: a sidebar button at the top left.
        let showsSidebarToggle: Bool
        let toggleSidebar: () -> Void
        let dismiss: () -> Void

        @Environment(\.localizer) private var t
        @Environment(\.horizontalSizeClass) private var sizeClass
        @Environment(\.accessibilityReduceMotion) private var reduceMotion
        @State private var namingGroup = false
        @State private var groupName = ""
        @State private var query = ""
        /// The search field is open (otherwise only the magnifier shows).
        @State private var searching = false
        @FocusState private var searchFocused: Bool
        /// The segment just picked, until the model shows its set (the control never jumps back).
        @State private var pickedSegment: OverviewSegment?
        /// The next set's grid comes in from the trailing edge (else from the leading one).
        @State private var slidesForward = true
        /// The height of the iPad top bar's round glass buttons: its Tabs | Private switch takes it.
        @State private var padControlHeight: CGFloat = 44
        @Namespace private var switchNamespace

        // Written out: the private state would make the memberwise initializer private.
        init(
            browser: BrowserModel, accent: Color, pageSize: CGSize?, hiddenTab: UUID?, landedTab: UUID?,
            heroImage: PlatformImage?, heroImageTab: UUID?, chromeOpacity: CGFloat, cardsShown: Bool,
            titlesShown: Bool, showsSidebarToggle: Bool, toggleSidebar: @escaping () -> Void,
            dismiss: @escaping () -> Void
        ) {
            self.browser = browser
            self.accent = accent
            self.pageSize = pageSize
            self.hiddenTab = hiddenTab
            self.landedTab = landedTab
            self.heroImage = heroImage
            self.heroImageTab = heroImageTab
            self.chromeOpacity = chromeOpacity
            self.cardsShown = cardsShown
            self.titlesShown = titlesShown
            self.showsSidebarToggle = showsSidebarToggle
            self.toggleSidebar = toggleSidebar
            self.dismiss = dismiss
        }

        var body: some View {
            let layout = TabOverviewLayout(isRegular: sizeClass == .regular)
            let shown = browser.visibleTabs(matching: query)
            GeometryReader { proxy in
                gridStack(shown: shown, layout: layout, width: proxy.size.width)
            }
            // iPhone: an empty search blurs the grid (Safari); typing shows the matches sharp.
            .blur(radius: searching && query.isEmpty && !layout.isRegular ? 14 : 0)
            .animation(motion, value: searching)
            .background {
                backdrop
                    .opacity(chromeOpacity)
                    .ignoresSafeArea()
            }
            .safeAreaInset(edge: .top, spacing: 0) {
                topBar(layout)
                    .opacity(chromeOpacity)
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if !layout.isRegular {
                    bottomBar(layout)
                        .opacity(chromeOpacity)
                }
            }
            .alert(t("New Tab Group"), isPresented: $namingGroup) {
                TextField(t("Group Name"), text: $groupName)
                Button(t("Create")) { browser.newGroup(name: groupName) }
                Button(t("Cancel"), role: .cancel) {}
            }
        }

        private var motion: Animation { AxionMotion.selection.animation(reduceMotion: reduceMotion) }

        /// The overview's own background: the page's picture, blurred and dimmed, over the
        /// grouped background (Safari's dark backdrop).
        private var backdrop: some View {
            ZStack {
                Color(uiColor: .systemGroupedBackground)
                if let heroImage {
                    Image(platformImage: heroImage)
                        .resizable()
                        .scaledToFill()
                        .blur(radius: 50)
                        .opacity(0.5)
                }
            }
            .clipped()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }

        // MARK: Grid

        private func gridStack(shown: [BrowserTab], layout: TabOverviewLayout, width: CGFloat) -> some View {
            ZStack {
                OverviewGrid(
                    browser: browser,
                    tabs: shown,
                    layout: layout,
                    width: width,
                    pageSize: pageSize,
                    accent: accent,
                    hiddenTab: hiddenTab,
                    landedTab: landedTab,
                    heroImage: heroImage,
                    heroImageTab: heroImageTab,
                    cardsShown: cardsShown,
                    titlesShown: titlesShown,
                    select: { id in
                        browser.select(id)
                        dismiss()
                    },
                    close: { id in
                        withAnimation(AxionMotion.reorder.animation(reduceMotion: reduceMotion)) {
                            browser.close(id)
                        }
                    }
                )
                .id(browser.shownSet)
                .transition(gridTransition)
            }
            .frame(width: width)
            .simultaneousGesture(swipeGesture(layout))
            .overlay {
                if !query.isEmpty && shown.isEmpty {
                    ContentUnavailableView.search(text: query)
                }
            }
        }

        private var gridTransition: AnyTransition {
            reduceMotion ? .opacity : .push(from: slidesForward ? .trailing : .leading)
        }

        /// A horizontal swipe on the grid shows the neighbouring set.
        private func swipeGesture(_ layout: TabOverviewLayout) -> some Gesture {
            DragGesture(minimumDistance: 30)
                .onEnded { value in
                    guard !searching else { return }
                    let swipe = BarSwipe.decide(translation: value.translation, velocityX: value.velocity.width)
                    guard let swipe else { return }
                    let order = OverviewSets.order(isRegular: layout.isRegular)
                    if let target = OverviewSets.segment(after: swipe, from: currentSegment, order: order) {
                        switchTo(target, order: order)
                    }
                }
        }

        // MARK: Bars

        @ViewBuilder
        private func topBar(_ layout: TabOverviewLayout) -> some View {
            if layout.isRegular {
                padTopBar(layout)
            } else {
                phoneTopBar
            }
        }

        /// iPad, Safari's row: sidebar, "..." | Tabs | Private | New Tab, search, Done. The switch
        /// is centred while there is room and moves aside otherwise; the search field shrinks
        /// before anything overlaps (`CentredRowLayout`).
        private func padTopBar(_ layout: TabOverviewLayout) -> some View {
            CentredRowLayout(spacing: 10) {
                HStack(spacing: 10) {
                    if showsSidebarToggle {
                        glassButton("sidebar.left", label: t("Show Sidebar"), action: toggleSidebar)
                    }
                    Menu {
                        padMoreMenuContent
                    } label: {
                        symbolLabel("ellipsis")
                    }
                    .menuStyle(.button)
                    .buttonStyle(.glass)
                    .buttonBorderShape(.circle)
                    .accessibilityLabel(t("More"))
                    .onGeometryChange(for: CGFloat.self) { proxy in
                        proxy.size.height
                    } action: { height in
                        padControlHeight = height
                    }
                }
                padSetSwitch
                HStack(spacing: 10) {
                    glassButton("plus", label: t("New Tab"), action: newTab)
                    if searching {
                        padSearchField
                            .transition(
                                reduceMotion
                                    ? .opacity : .opacity.combined(with: .scale(scale: 0.5, anchor: .trailing)))
                    } else {
                        glassButton("magnifyingglass", label: t("Search Tabs"), action: startSearch)
                            .transition(.opacity)
                    }
                    doneButton
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            // White (primary), not the accent: Done sets its own tint.
            .tint(.primary)
        }

        /// iPhone, Safari's top row: the magnifier, the tab groups; "..." on the right.
        private var phoneTopBar: some View {
            HStack(spacing: 10) {
                glassButton("magnifyingglass", label: t("Search Tabs"), action: startSearch)
                Menu {
                    groupsMenuContent
                } label: {
                    symbolLabel("line.3.horizontal.decrease")
                }
                .menuStyle(.button)
                .buttonStyle(.glass)
                .buttonBorderShape(.circle)
                .accessibilityLabel(t("Tab Groups"))
                Spacer()
                Menu {
                    moreMenuContent
                } label: {
                    symbolLabel("ellipsis")
                }
                .menuStyle(.button)
                .buttonStyle(.glass)
                .buttonBorderShape(.circle)
                .accessibilityLabel(t("More"))
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .tint(.primary)
            .opacity(searching ? 0.4 : 1)
            .disabled(searching)
        }

        /// iPhone, Safari's bottom row: New Tab, Private | N Tabs and Done. While searching the
        /// search field and its close button take its place (above the keyboard).
        private func bottomBar(_ layout: TabOverviewLayout) -> some View {
            Group {
                if searching {
                    phoneSearchBar
                        .transition(
                            reduceMotion ? .opacity : .opacity.combined(with: .scale(scale: 0.95, anchor: .bottom)))
                } else {
                    HStack {
                        glassButton("plus", label: t("New Tab"), action: newTab)
                        Spacer(minLength: 8)
                        setPicker(layout)
                        Spacer(minLength: 8)
                        doneButton
                    }
                    .transition(.opacity)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .tint(.primary)
        }

        private func symbolLabel(_ symbol: String) -> some View {
            Image(systemName: symbol)
                .font(.system(size: 17, weight: .medium))
                .frame(width: 30, height: 30)
        }

        /// A round glass button (the system's glass style: its own touch handling, no second
        /// gesture on top of the button's).
        private func glassButton(_ symbol: String, label: String, action: @escaping () -> Void) -> some View {
            Button(action: action) { symbolLabel(symbol) }
                .buttonStyle(.glass)
                .buttonBorderShape(.circle)
                .accessibilityLabel(label)
        }

        /// The round checkmark in the app's accent colour.
        private var doneButton: some View {
            Button(action: dismiss) {
                Image(systemName: "checkmark")
                    .font(.system(size: 17, weight: .bold))
                    .frame(width: 30, height: 30)
            }
            .buttonStyle(.glassProminent)
            .buttonBorderShape(.circle)
            .tint(accent)
            .accessibilityLabel(t("Done"))
        }

        private func newTab() {
            browser.newTab()
            dismiss()
        }

        // MARK: Search

        private var searchTextField: some View {
            TextField(t("Search Tabs"), text: $query.animation(motion))
                .focused($searchFocused)
                .submitLabel(.search)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .task {
                    // The field must be on screen before it can take the focus.
                    try? await Task.sleep(for: .milliseconds(80))
                    searchFocused = true
                }
        }

        /// iPad: the magnifier grown into a field in a glass bubble.
        private var padSearchField: some View {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                searchTextField
                Button(action: endSearch) {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(.secondary)
                        .frame(width: 28, height: 28)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(t("Close"))
            }
            .padding(.leading, 14)
            .padding(.trailing, 6)
            // Narrower when the row has less room (the switch keeps its place).
            .frame(minWidth: 150, idealWidth: 280, maxWidth: 280)
            .frame(height: padControlHeight)
            .glassEffect(.regular, in: Capsule())
        }

        /// iPhone: the field and a close button, in place of the bottom row.
        private var phoneSearchBar: some View {
            HStack(spacing: 10) {
                HStack(spacing: 6) {
                    Image(systemName: "magnifyingglass")
                        .foregroundStyle(.secondary)
                    searchTextField
                }
                .padding(.horizontal, 14)
                .frame(height: 44)
                .glassEffect(.regular, in: Capsule())
                glassButton("xmark", label: t("Close"), action: endSearch)
            }
        }

        private func startSearch() {
            withAnimation(motion) { searching = true }
        }

        private func endSearch() {
            searchFocused = false
            withAnimation(AxionMotion.overview.animation(reduceMotion: reduceMotion)) {
                query = ""
                searching = false
            }
        }

        // MARK: Tabs | Private

        private var currentSegment: OverviewSegment { OverviewSets.segment(of: browser.shownSet) }

        /// iPad: the switch as a glass capsule as tall as the round buttons beside it (the
        /// system's segmented control is lower); the selection slides between the segments.
        private var padSetSwitch: some View {
            let order = OverviewSets.order(isRegular: true)
            let selected = pickedSegment ?? currentSegment
            return HStack(spacing: 0) {
                ForEach(order, id: \.self) { segment in
                    padSegment(segment, selected: segment == selected, order: order)
                }
            }
            .padding(4)
            .frame(height: padControlHeight)
            .fixedSize(horizontal: true, vertical: false)
            .glassEffect(.regular, in: Capsule())
            .animation(motion, value: selected)
            .accessibilityElement(children: .contain)
            .accessibilityLabel(t("Tabs"))
        }

        private func padSegment(_ segment: OverviewSegment, selected: Bool, order: [OverviewSegment]) -> some View {
            Button {
                switchTo(segment, order: order)
            } label: {
                Text(segmentTitle(segment))
                    .font(.body.weight(selected ? .semibold : .regular))
                    .lineLimit(1)
                    .padding(.horizontal, 16)
                    .frame(maxHeight: .infinity)
                    .background {
                        if selected {
                            Capsule()
                                .fill(Color.primary.opacity(0.14))
                                .matchedGeometryEffect(id: "selection", in: switchNamespace)
                        }
                    }
                    .contentShape(Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(selected ? .isSelected : [])
        }

        /// The system's segmented control: its selection slides across by itself.
        private func setPicker(_ layout: TabOverviewLayout) -> some View {
            let order = OverviewSets.order(isRegular: layout.isRegular)
            let selection = Binding<OverviewSegment>(
                get: { pickedSegment ?? currentSegment },
                set: { switchTo($0, order: order) })
            return Picker(t("Tabs"), selection: selection) {
                ForEach(order, id: \.self) { segment in
                    Text(segmentTitle(segment)).tag(segment)
                }
            }
            .pickerStyle(.segmented)
            .controlAccent()
            .labelsHidden()
            .fixedSize()
        }

        private func segmentTitle(_ segment: OverviewSegment) -> String {
            switch segment {
            case .privateTabs: return t("Private")
            case .tabs: return title(of: browser.shownSet == .privateTabs ? .normal : browser.shownSet)
            }
        }

        /// Shows the segment's set; the grid slides in from the side the segment lies on.
        private func switchTo(_ segment: OverviewSegment, order: [OverviewSegment]) {
            let current = currentSegment
            guard segment != current else { return }
            pickedSegment = segment
            slidesForward = OverviewSets.isForward(from: current, to: segment, order: order)
            let target = OverviewSets.set(for: segment, current: browser.shownSet)
            // The leaving grid keeps the transition it was last drawn with: the direction is set
            // one pass before the set changes.
            Task { @MainActor in
                withAnimation(.spring(duration: OverviewZoom.openDuration + 0.07, bounce: 0)) {
                    browser.show(target)
                }
                pickedSegment = nil
            }
        }

        // MARK: Menus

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
            newGroupButton
        }

        /// iPad: the actions on every tab of the shown set, then the tab groups.
        @ViewBuilder
        private var padMoreMenuContent: some View {
            moreMenuContent
            if !browser.groups.isEmpty {
                Section(t("Tab Groups")) {
                    setButton(.normal, systemImage: "square.on.square")
                    ForEach(browser.groups) { group in
                        setButton(.group(group.id), systemImage: "square.grid.2x2")
                    }
                }
            }
        }

        private var newGroupButton: some View {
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
            newGroupButton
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
                let order = OverviewSets.order(isRegular: sizeClass == .regular)
                let from = OverviewSets.segment(of: browser.shownSet)
                slidesForward = OverviewSets.isForward(from: from, to: OverviewSets.segment(of: set), order: order)
                Task { @MainActor in
                    withAnimation(.spring(duration: OverviewZoom.openDuration + 0.07, bounce: 0)) {
                        browser.show(set)
                    }
                }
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

    /// One set's cards. Laid out from the width it is given (no second pass to find the
    /// columns), scrolled to the shown tab's card as it appears (before the zoom starts).
    private struct OverviewGrid: View {
        let browser: BrowserModel
        let tabs: [BrowserTab]
        let layout: TabOverviewLayout
        let width: CGFloat
        let pageSize: CGSize?
        let accent: Color
        let hiddenTab: UUID?
        let landedTab: UUID?
        let heroImage: PlatformImage?
        let heroImageTab: UUID?
        let cardsShown: Bool
        let titlesShown: Bool
        let select: (UUID) -> Void
        let close: (UUID) -> Void
        @Environment(\.localizer) private var t
        @Environment(\.accessibilityReduceMotion) private var reduceMotion

        init(
            browser: BrowserModel, tabs: [BrowserTab], layout: TabOverviewLayout, width: CGFloat, pageSize: CGSize?,
            accent: Color, hiddenTab: UUID?, landedTab: UUID?, heroImage: PlatformImage?, heroImageTab: UUID?,
            cardsShown: Bool, titlesShown: Bool, select: @escaping (UUID) -> Void, close: @escaping (UUID) -> Void
        ) {
            self.browser = browser
            self.tabs = tabs
            self.layout = layout
            self.width = width
            self.pageSize = pageSize
            self.accent = accent
            self.hiddenTab = hiddenTab
            self.landedTab = landedTab
            self.heroImage = heroImage
            self.heroImageTab = heroImageTab
            self.cardsShown = cardsShown
            self.titlesShown = titlesShown
            self.select = select
            self.close = close
        }

        var body: some View {
            let cardWidth = layout.cardWidth(width: width)
            let pictureHeight = layout.pictureHeight(cardWidth: cardWidth, pageSize: pageSize)
            let count = layout.columns(width: width)
            let items = Array(repeating: GridItem(.fixed(cardWidth), spacing: layout.spacing), count: count)
            ScrollViewReader { reader in
                ScrollView {
                    LazyVGrid(columns: items, spacing: layout.spacing) {
                        ForEach(tabs) { tab in
                            card(tab, pictureHeight: pictureHeight)
                        }
                    }
                    .padding(layout.padding)
                }
                .scrollDismissesKeyboard(.interactively)
                .onAppear {
                    if let id = browser.selectedTabID, tabs.contains(where: { $0.id == id }) {
                        reader.scrollTo(id, anchor: .center)
                    }
                }
            }
        }

        private func card(_ tab: BrowserTab, pictureHeight: CGFloat) -> some View {
            let isHero = tab.id == hiddenTab
            return TabCard(
                tab: tab,
                browser: browser,
                title: tab.displayTitle(t),
                isSelected: tab.id == browser.selectedTabID,
                closeLabel: t("Close Tab"),
                pictureHeight: pictureHeight,
                layoutWidth: pageSize?.width ?? StartPagePreview.defaultLayoutWidth,
                image: tab.id == heroImageTab ? heroImage : nil,
                isHidden: isHero,
                // The zoom's own card is never scaled (its place is the zoom's target).
                revealed: cardsShown || isHero || tab.id == landedTab,
                titleShown: titlesShown,
                accent: accent,
                cornerRadius: layout.cornerRadius,
                titleHeight: layout.titleHeight,
                titleGap: layout.titleGap,
                select: { select(tab.id) },
                close: { close(tab.id) }
            )
            // The grid's body runs again for any change of any tab (`visibleTabs` reads
            // `tabs`); a card whose own values are the same is not redrawn.
            .equatable()
            .id(tab.id)
            // Cards pop in (a new tab) and shrink away (a closed one).
            .transition(reduceMotion ? .opacity : .scale(scale: 0.8).combined(with: .opacity))
        }
    }

    private struct TabCard: View, Equatable {
        let tab: BrowserTab
        let browser: BrowserModel
        let title: String
        let isSelected: Bool
        let closeLabel: String
        let pictureHeight: CGFloat
        /// The width the start page is laid out at before it is scaled into the card.
        let layoutWidth: CGFloat
        /// A sharper picture than the thumbnail (the one the zoom showed).
        let image: PlatformImage?
        /// The zoom draws this card's picture (it shows once the zoom has landed).
        let isHidden: Bool
        /// Faded and a little small until the overview's cards join in.
        let revealed: Bool
        let titleShown: Bool
        let accent: Color
        let cornerRadius: CGFloat
        let titleHeight: CGFloat
        let titleGap: CGFloat
        let select: () -> Void
        let close: () -> Void

        /// What the card shows: the closures only act on `tab.id` and the model, so they are not
        /// compared; nor are the page values the card does not show (loading, back and forward,
        /// the Shields counter, the page's media), which change many times while a page loads.
        nonisolated static func == (lhs: TabCard, rhs: TabCard) -> Bool {
            // Written as separate checks: one long `&&` chain is slow to type-check.
            guard lhs.browser === rhs.browser, lhs.image === rhs.image else { return false }
            guard sameTab(lhs.tab, rhs.tab) else { return false }
            guard lhs.title == rhs.title, lhs.closeLabel == rhs.closeLabel else { return false }
            guard lhs.pictureHeight == rhs.pictureHeight, lhs.layoutWidth == rhs.layoutWidth else { return false }
            guard lhs.isSelected == rhs.isSelected, lhs.isHidden == rhs.isHidden else { return false }
            guard lhs.revealed == rhs.revealed, lhs.titleShown == rhs.titleShown else { return false }
            guard lhs.cornerRadius == rhs.cornerRadius, lhs.titleHeight == rhs.titleHeight else { return false }
            return lhs.titleGap == rhs.titleGap && lhs.accent == rhs.accent
        }

        /// The tab values a card shows (its title, picture and menu).
        nonisolated private static func sameTab(_ a: BrowserTab, _ b: BrowserTab) -> Bool {
            guard a.id == b.id, a.tabSet == b.tabSet, a.isPinned == b.isPinned else { return false }
            guard a.startsAtHome == b.startsAtHome, a.showsHome == b.showsHome else { return false }
            guard a.page.url == b.page.url, a.page.isMuted == b.page.isMuted else { return false }
            return a.page.isPlayingAudio == b.page.isPlayingAudio
        }

        var body: some View {
            VStack(spacing: titleGap) {
                picture
                titleRow
                    .opacity(titleShown ? 1 : 0)
            }
            .scaleEffect(revealed ? 1 : OverviewZoom.cardsStartScale)
            .opacity(revealed ? 1 : 0)
            .contentShape(Rectangle())
            .onTapGesture(perform: select)
            .contextMenu {
                TabMenuItems(model: browser, tab: tab)
            }
            .accessibilityElement(children: .contain)
            .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
        }

        private var shape: RoundedRectangle {
            RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
        }

        private var picture: some View {
            TabPicture(tab: tab, browser: browser, image: image, layoutWidth: layoutWidth)
                .frame(height: pictureHeight)
                .frame(maxWidth: .infinity)
                .clipShape(shape)
                .overlay {
                    shape.strokeBorder(
                        isSelected ? accent : Color.primary.opacity(0.1), lineWidth: isSelected ? 3 : 1)
                }
                .overlay(alignment: .topTrailing) { cornerButton }
                // The zoom lands exactly here (`OverviewPresenter` resolves the anchor).
                .anchorPreference(key: OverviewCardAnchors.self, value: .bounds) { [tab.id: $0] }
                .opacity(isHidden ? 0 : 1)
        }

        /// Close (x), or a pin for a pinned tab (Unpin or Close Tab in the menu).
        @ViewBuilder
        private var cornerButton: some View {
            if tab.isPinned {
                Image(systemName: "pin.fill")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 24, height: 24)
                    .background(.ultraThinMaterial, in: Circle())
                    .padding(6)
                    .accessibilityHidden(true)
            } else {
                Button(action: close) {
                    Image(systemName: "xmark")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(.secondary)
                        .frame(width: 24, height: 24)
                        .background(.ultraThinMaterial, in: Circle())
                        .padding(6)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(closeLabel)
            }
        }

        /// The site's icon and title under the picture (Safari), the speaker for a tab with sound.
        private var titleRow: some View {
            HStack(spacing: 5) {
                if tab.isStartPage {
                    Image(systemName: "star.fill")
                        .font(.system(size: 10))
                        .foregroundStyle(accent)
                        .frame(width: 14, height: 14)
                } else {
                    FaviconView(url: tab.page.url, size: 14, isPrivate: tab.isPrivate)
                }
                Text(title)
                    .font(.caption.weight(.medium))
                    .lineLimit(1)
                if browser.showsAudioIndicator && tab.showsSpeaker {
                    TabSpeakerButton(isMuted: tab.page.isMuted, glyphSize: 10, side: 22) {
                        browser.toggleMute(tab.id)
                    }
                }
            }
            .frame(height: titleHeight)
            .frame(maxWidth: .infinity)
        }
    }

    /// A tab's picture: the page's picture drawn at the frame's width, its aspect kept, top
    /// aligned and cropped below (never stretched, never scaled past the width); the start page
    /// live and scaled down; before the first picture, the page's own background colour (blank,
    /// no stand-in). The cards and the zoom (`OverviewPresenter`) draw the same view.
    struct TabPicture: View {
        let tab: BrowserTab
        let browser: BrowserModel
        /// A sharper picture than the card's thumbnail (the zoom's, of the whole visible page).
        var image: PlatformImage?
        /// The width the start page is laid out at before it is scaled down.
        var layoutWidth: CGFloat = StartPagePreview.defaultLayoutWidth

        var body: some View {
            if tab.isStartPage {
                StartPagePreview(browser: browser, tabID: tab.id, isPrivate: tab.isPrivate, layoutWidth: layoutWidth)
            } else {
                GeometryReader { proxy in
                    if let picture = image ?? browser.thumbnail(of: tab.id) {
                        Image(platformImage: picture)
                            .resizable()
                            .interpolation(.high)
                            .frame(
                                width: proxy.size.width,
                                height: OverviewZoom.fittedHeight(imageSize: picture.size, width: proxy.size.width))
                    }
                }
                .background(pageBackground)
                .clipped()
                .accessibilityHidden(true)
            }
        }

        private var pageBackground: Color {
            browser.pageBackgroundColor(of: tab.id).map { Color(uiColor: $0) } ?? Color(uiColor: .systemBackground)
        }
    }

    /// The start page as it is (the same view, live), laid out at the page's width and scaled to
    /// the card; it does not take taps (the card does).
    struct StartPagePreview: View {
        static let defaultLayoutWidth: CGFloat = 400

        let browser: BrowserModel
        let tabID: UUID
        let isPrivate: Bool
        /// The width the start page is laid out at before it is scaled down.
        var layoutWidth: CGFloat = StartPagePreview.defaultLayoutWidth

        var body: some View {
            GeometryReader { proxy in
                let width = max(layoutWidth, 1)
                let scale = max(proxy.size.width, 1) / width
                StartPageContent(model: browser, tabID: tabID, isPrivate: isPrivate)
                    .frame(width: width, height: proxy.size.height / scale, alignment: .topLeading)
                    // One flattened layer: the card then scales and moves as a picture while the
                    // overview zooms, instead of laying the start page out again each frame.
                    .drawingGroup()
                    .scaleEffect(scale, anchor: .topLeading)
            }
            .background(Color(uiColor: .systemBackground))
            .clipped()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
#endif
