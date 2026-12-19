import AppKit
import AxionKit
import AxionUI
import SwiftUI

/// The Mac's tab overview, the desktop's one (`crates/axion-app/src/browser/screens/overview.rs`)
/// in SwiftUI. It is overlaid on the page inside the window's detail column, so it covers the
/// page's place only: the toolbar, the tab bar and the sidebar stay. Its ground is the window's
/// flat colour.
///
/// - Header: "more" button, the set pill ("Private | N Tabs"), "+" and the accent Done button;
///   under it the full-width Search Tabs field (focused while open). A search also lists the
///   matches of the other sets under their set's name.
/// - Cards: the thumbnail alone (full bleed, large corner radius, the page's shape), a dark
///   close button in its corner, favicon and title centred below; middle click closes, right
///   click opens the tab menu; no frame around the current tab; a tab without a picture shows
///   the page colour with the site's icon (nothing for a blank page).
/// - Zoom: opening, the page's picture (`takeVisibleSnapshot`) shrinks into its card; leaving,
///   the chosen card grows back into the page, both with `motion.overview` (one spring on one
///   value, `OverviewHeroFrame`). While it leaves, the overview shows the frozen content the
///   model kept (`MacOverviewPhase`) and the growing picture is the page. Without a picture,
///   or under Reduce Motion, the grid fades over the page instead.
struct MacTabOverview: View {
    let browser: BrowserModel
    @Environment(\.localizer) private var t
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState private var searchFocused: Bool
    /// The zoom: 0 is the page, 1 the grid.
    @State private var progress: CGFloat = 0
    @State private var showsHero = false
    /// The ground is opaque all along (the picture covers the page); else it fades with the zoom.
    @State private var solidGround = false
    /// The opening zoom has ended.
    @State private var openSettled = false
    @State private var heroTab: UUID?
    @State private var heroFromPlus = false
    @State private var heroImage: PlatformImage?
    @State private var heroImageTab: UUID?
    /// The zoom's target card (or "+") has a place on screen.
    @State private var placed: MacOverviewTarget?
    @State private var pageSize: CGSize = .zero
    /// Counts the zooms, so a finished or replaced one is ignored.
    @State private var run = 0
    @State private var namingGroup = false
    @State private var groupName = ""

    /// The buttons of the header (the desktop's "large" control).
    private static let buttonSize: CGFloat = 36
    private static let maxWaitSteps = 16
    private static let waitStep: Duration = .milliseconds(16)

    init(browser: BrowserModel) {
        self.browser = browser
    }

    @MainActor
    private final class SnapshotBox {
        var image: PlatformImage?
        var done = false
    }

    var body: some View {
        GeometryReader { proxy in
            let bounds = CGRect(origin: .zero, size: proxy.size)
            ZStack(alignment: .topLeading) {
                if browser.overviewPhase.isShown {
                    overview(size: proxy.size)
                }
            }
            .frame(width: proxy.size.width, height: proxy.size.height, alignment: .topLeading)
            .overlayPreferenceValue(MacOverviewAnchors.self) { anchors in
                heroLayer(anchors: anchors, proxy: proxy, bounds: bounds)
            }
            .onGeometryChange(for: CGSize.self) { geometry in
                geometry.size
            } action: { size in
                pageSize = size
            }
        }
        .allowsHitTesting(browser.showsTabOverview)
        .onChange(of: browser.showsTabOverview, initial: true) { _, open in
            if open { begin() } else { leave() }
        }
        .alert(t("New Tab Group"), isPresented: $namingGroup) {
            TextField(t("Group Name"), text: $groupName)
            Button(t("Create")) { browser.newGroup(name: groupName) }
            Button(t("Cancel"), role: .cancel) {}
        }
    }

    // MARK: Layout

    /// The numbers one layout pass needs.
    private struct Metrics {
        let grid: MacOverviewGrid
        let size: CGSize
        let side: CGFloat
        let cardWidth: CGFloat
        let thumbHeight: CGFloat
        let tabs: [UUID: BrowserTab]
    }

    private func overview(size: CGSize) -> some View {
        let grid = MacOverviewGrid()
        let content = browser.overviewDisplayed
        var tabs: [UUID: BrowserTab] = [:]
        for tab in browser.tabs { tabs[tab.id] = tab }
        let metrics = Metrics(
            grid: grid, size: size, side: grid.side(width: size.width),
            cardWidth: grid.cardWidth(width: size.width),
            thumbHeight: grid.thumbHeight(width: size.width, aspect: grid.aspect(page: size)), tabs: tabs)
        return VStack(spacing: 0) {
            header(metrics)
            searchRow(content, metrics)
            cardsScroll(content, metrics)
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
        .background { Color(nsColor: .windowBackgroundColor).opacity(solidGround ? 1 : progress) }
        .clipped()
        .accessibilityAddTraits(.isModal)
    }

    // MARK: Header

    private func header(_ m: Metrics) -> some View {
        let zone = 2 * Self.buttonSize + m.grid.buttonGap
        return HStack(spacing: m.grid.buttonGap) {
            HStack(spacing: 0) { moreMenu }
                .frame(width: zone, alignment: .leading)
            Spacer(minLength: 0)
            setPicker
            Spacer(minLength: 0)
            HStack(spacing: m.grid.buttonGap) {
                plusButton
                doneButton
            }
            .frame(width: zone, alignment: .trailing)
        }
        .padding(.horizontal, m.side)
        .frame(height: m.grid.headerHeight)
        .opacity(progress)
    }

    private var plusButton: some View {
        Button {
            browser.newTabFromOverview()
        } label: {
            Image(systemName: "plus").frame(width: 20, height: 20)
        }
        .buttonStyle(.glass)
        .buttonBorderShape(.circle)
        .controlSize(.large)
        .help(t("New Tab"))
        .accessibilityLabel(t("New Tab"))
        .anchorPreference(key: MacOverviewAnchors.self, value: .bounds) { anchor in
            [MacOverviewTarget.plus: anchor]
        }
    }

    private var doneButton: some View {
        Button {
            browser.closeTabOverview()
        } label: {
            Image(systemName: "checkmark").frame(width: 20, height: 20)
        }
        .buttonStyle(.glassProminent)
        .buttonBorderShape(.circle)
        .controlSize(.large)
        .keyboardShortcut(.cancelAction)
        .help(t("Done"))
        .accessibilityLabel(t("Done"))
    }

    // MARK: Set pill

    private var currentSegment: OverviewSegment { OverviewSets.segment(of: browser.shownSet) }

    /// "Private | N Tabs": the shown set selected; the other segment switches the set.
    private var setPicker: some View {
        let selection = Binding<OverviewSegment>(
            get: { currentSegment },
            set: { browser.show(OverviewSets.set(for: $0, current: browser.shownSet)) })
        return Picker(t("Tabs"), selection: selection) {
            ForEach(OverviewSets.order(isRegular: false), id: \.self) { segment in
                Text(segmentTitle(segment)).tag(segment)
            }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
    }

    private func segmentTitle(_ segment: OverviewSegment) -> String {
        switch segment {
        case .privateTabs: return t("Private")
        case .tabs: return title(of: browser.shownSet == .privateTabs ? .normal : browser.shownSet)
        }
    }

    private func title(of set: TabSet) -> String {
        OverviewTitles.title(
            of: set, normalCount: browser.members(of: .normal).count, groups: browser.groups,
            t: { t($0) })
    }

    // MARK: Search

    private func searchRow(_ content: MacOverviewContent, _ m: Metrics) -> some View {
        let query = Binding<String>(
            get: { browser.overviewQuery },
            set: { browser.overviewQuery = $0 })
        return HStack(spacing: 6) {
            Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
            TextField(t("Search Tabs"), text: query)
                .textFieldStyle(.plain)
                .focused($searchFocused)
                .onSubmit { submit(content) }
        }
        .padding(.horizontal, 14)
        .frame(height: Self.buttonSize)
        .frame(maxWidth: .infinity)
        .glassEffect(.regular, in: Capsule())
        .padding(.horizontal, m.side)
        .frame(height: m.grid.searchHeight)
        .opacity(progress)
        .onAppear { focusSearch() }
    }

    /// Return in the search field: the first match.
    private func submit(_ content: MacOverviewContent) {
        guard let id = content.cards.first ?? content.sections.first?.tabs.first else { return }
        browser.chooseFromOverview(id)
    }

    private func focusSearch() {
        Task { @MainActor in
            searchFocused = true
        }
    }

    // MARK: Cards

    private func cardsScroll(_ content: MacOverviewContent, _ m: Metrics) -> some View {
        let searching = ListFilter.isSearching(content.query)
        return ScrollViewReader { reader in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: m.grid.rowGap) {
                    ForEach(m.grid.rows(content.cards, width: m.size.width), id: \.self) { row in
                        cardRow(row, m)
                    }
                    if searching && content.isEmpty {
                        Text(t("No Results"))
                            .font(.title3)
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity)
                            .frame(height: m.thumbHeight)
                    }
                    ForEach(content.sections, id: \.set) { section in
                        sectionHeader(section.set, m)
                        ForEach(m.grid.rows(section.tabs, width: m.size.width), id: \.self) { row in
                            cardRow(row, m)
                        }
                    }
                    Color.clear.frame(height: m.grid.bottomPadding)
                }
                .padding(.horizontal, m.side)
                .frame(width: m.size.width, alignment: .leading)
            }
            .onAppear {
                Task { @MainActor in
                    if let id = browser.selectedTabID { reader.scrollTo(id, anchor: .center) }
                }
            }
        }
        .opacity(progress)
    }

    private func cardRow(_ row: [UUID], _ m: Metrics) -> some View {
        HStack(alignment: .top, spacing: m.grid.columnGap) {
            ForEach(row, id: \.self) { id in
                if let tab = m.tabs[id] {
                    card(tab, m)
                }
            }
        }
    }

    /// The other set's name above its matches.
    private func sectionHeader(_ set: TabSet, _ m: Metrics) -> some View {
        HStack(spacing: m.grid.faviconGap) {
            if case .group(let id) = set, let group = browser.groups.first(where: { $0.id == id }) {
                Image(systemName: "square.grid.2x2")
                    .font(.system(size: m.grid.faviconSize - 2))
                    .foregroundStyle(swatch(of: group.color))
            }
            Text(sectionTitle(set))
                .font(.headline)
                .foregroundStyle(.secondary)
        }
        .frame(height: m.grid.titleHeight)
    }

    private func swatch(of color: TabGroupColor) -> Color {
        switch color {
        case .blue: .blue
        case .red: .red
        case .orange: .orange
        case .yellow: .yellow
        case .green: .green
        case .purple: .purple
        case .pink: .pink
        case .grey: .gray
        }
    }

    private func sectionTitle(_ set: TabSet) -> String {
        if set == .normal { return t("Tabs") }
        return title(of: set)
    }

    private func card(_ tab: BrowserTab, _ m: Metrics) -> some View {
        let hidden = showsHero && !heroFromPlus && heroTab == tab.id
        return VStack(spacing: m.grid.titleGap) {
            picture(tab, m, hidden: hidden)
            caption(tab, m)
        }
        .frame(width: m.cardWidth)
        .contentShape(Rectangle())
        .onTapGesture { browser.chooseFromOverview(tab.id) }
        .overlay { MiddleClickCatcher { browser.close(tab.id) } }
        .contextMenu { TabMenuItems(model: browser, tab: tab) }
        .id(tab.id)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isButton)
    }

    /// The thumbnail, full bleed, with the close button in its corner. `hidden`: the zoom draws
    /// its picture.
    private func picture(_ tab: BrowserTab, _ m: Metrics, hidden: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: m.grid.cardRadius, style: .continuous)
        return ZStack(alignment: .topTrailing) {
            MacTabPicture(tab: tab, browser: browser, layoutWidth: m.size.width, image: nil)
            closeButton(tab, m)
        }
        .frame(width: m.cardWidth, height: m.thumbHeight)
        .clipShape(shape)
        .shadow(color: .black.opacity(0.16), radius: 5, y: 2)
        .anchorPreference(key: MacOverviewAnchors.self, value: .bounds) { anchor in
            [MacOverviewTarget.card(tab.id): anchor]
        }
        .opacity(hidden ? 0 : 1)
    }

    /// A small dark translucent circle, always there.
    private func closeButton(_ tab: BrowserTab, _ m: Metrics) -> some View {
        Button {
            browser.close(tab.id)
        } label: {
            Image(systemName: "xmark")
                .font(.system(size: m.grid.closeGlyph, weight: .bold))
                .foregroundStyle(.white.opacity(0.92))
                .frame(width: m.grid.closeSize, height: m.grid.closeSize)
                .background(Color.black.opacity(m.grid.closeOpacity), in: Circle())
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .padding(m.grid.closeInset)
        .help(t("Close Tab"))
        .accessibilityLabel(t("Close Tab"))
    }

    /// The favicon and title centred under the picture.
    private func caption(_ tab: BrowserTab, _ m: Metrics) -> some View {
        HStack(spacing: m.grid.faviconGap) {
            if tab.isStartPage {
                Image(systemName: "star.fill")
                    .font(.system(size: m.grid.faviconSize - 4))
                    .foregroundStyle(Color.accentColor)
                    .frame(width: m.grid.faviconSize, height: m.grid.faviconSize)
            } else {
                FaviconView(url: tab.page.url, size: m.grid.faviconSize, isPrivate: tab.isPrivate)
            }
            Text(tab.displayTitle(t))
                .font(.callout)
                .lineLimit(1)
        }
        .frame(height: m.grid.titleHeight)
        .frame(maxWidth: .infinity)
    }

    // MARK: Menu

    private var moreMenu: some View {
        Menu {
            moreMenuContent
        } label: {
            Image(systemName: "ellipsis").frame(width: 20, height: 20)
        }
        .menuStyle(.button)
        .buttonStyle(.glass)
        .buttonBorderShape(.circle)
        .controlSize(.large)
        .fixedSize()
        .help(t("Tab Set Options"))
        .accessibilityLabel(t("More"))
    }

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
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(links.map(\.absoluteString).joined(separator: "\n"), forType: .string)
        } label: {
            Label(copyTitle(links.count), systemImage: "link")
        }
        .disabled(links.isEmpty)
        Button {
            browser.addBookmarks(for: tabs)
        } label: {
            Label(bookmarkTitle(links.count), systemImage: "book")
        }
        .disabled(links.isEmpty)
        Section(t("Tab Groups")) {
            setButton(.normal, systemImage: "square.on.square")
            ForEach(browser.groups) { group in
                setButton(.group(group.id), systemImage: "square.grid.2x2")
            }
        }
    }

    private func copyTitle(_ count: Int) -> String {
        if count == 1 { return t("Copy Link") }
        return t("Copy {n} Links").replacingOccurrences(of: "{n}", with: String(count))
    }

    private func bookmarkTitle(_ count: Int) -> String {
        if count == 1 { return t("Add Bookmark") }
        return t("Add Bookmarks for {n} Tabs").replacingOccurrences(of: "{n}", with: String(count))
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

    // MARK: Zoom layer

    /// The page's picture on its way between the page's place and the card (or "+"), over
    /// everything of the overview.
    @ViewBuilder
    private func heroLayer(anchors: [MacOverviewTarget: Anchor<CGRect>], proxy: GeometryProxy, bounds: CGRect)
        -> some View
    {
        let target = zoomTarget
        let rect = target.flatMap { anchors[$0] }.map { proxy[$0] }
        // A card only counts when it is on screen (a lazy stack builds a few beyond the edge).
        let onScreen = rect.map { $0.intersects(bounds) && $0.width > 1 } ?? false
        ZStack(alignment: .topLeading) {
            Color.clear
            if showsHero, let rect, let id = heroTab, let tab = browser.tabs.first(where: { $0.id == id }) {
                MacTabPicture(
                    tab: tab, browser: browser, layoutWidth: bounds.width,
                    image: heroImageTab == id ? heroImage : nil
                )
                .modifier(
                    OverviewHeroFrame(
                        progress: progress, from: bounds, to: rect, cornerRadius: MacOverviewGrid().cardRadius)
                )
            }
        }
        .frame(width: bounds.width, height: bounds.height, alignment: .topLeading)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .onChange(of: onScreen ? target : nil, initial: true) { _, new in placed = new }
    }

    private var zoomTarget: MacOverviewTarget? {
        if heroFromPlus { return .plus }
        return heroTab.map { MacOverviewTarget.card($0) }
    }

    // MARK: Opening

    private var motion: Animation { AxionMotion.overview.animation(reduceMotion: reduceMotion) }

    /// Sets values without animating them.
    private func instantly(_ change: () -> Void) {
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction, change)
    }

    /// The zoom has something to draw for the tab (the start page is live; a page needs a
    /// picture): never a white rectangle, else the overview just fades.
    private func hasPicture(_ id: UUID) -> Bool {
        guard let tab = browser.tabs.first(where: { $0.id == id }) else { return false }
        return tab.isStartPage || (heroImageTab == id && heroImage != nil) || browser.thumbnail(of: id) != nil
    }

    private func begin() {
        guard let id = browser.selectedTabID else { return }
        run += 1
        let mine = run
        instantly {
            progress = 0
            showsHero = false
            solidGround = false
            openSettled = false
            heroTab = id
            heroFromPlus = false
            heroImage = nil
            heroImageTab = id
            placed = nil
        }
        focusSearch()
        let width = pageSize.width
        Task { @MainActor in
            let box = SnapshotBox()
            let skipsPicture = reduceMotion || width < 2
            if skipsPicture {
                box.done = true
            } else {
                browser.captureHero(width: width) { image in
                    box.image = image
                    box.done = true
                }
            }
            // The overview lays out and scrolls to the card (invisibly) meanwhile.
            var steps = 0
            while (!box.done || placed != .card(id)) && steps < Self.maxWaitSteps {
                try? await Task.sleep(for: Self.waitStep)
                steps += 1
            }
            guard mine == run else { return }
            heroImage = box.image
            if !skipsPicture && placed == .card(id) && hasPicture(id) {
                instantly {
                    solidGround = true
                    showsHero = true
                }
                // One frame with the picture exactly over the page, then it moves.
                try? await Task.sleep(for: Self.waitStep)
                guard mine == run else { return }
            }
            withAnimation(motion, completionCriteria: .logicallyComplete) {
                progress = 1
            } completion: {
                guard mine == run else { return }
                instantly {
                    showsHero = false
                    openSettled = true
                }
            }
        }
    }

    // MARK: Leaving

    private func leave() {
        guard let frozen = browser.overviewPhase.frozen else { return }
        run += 1
        let mine = run
        guard openSettled else {
            // Left before the opening zoom ended: back the way it came.
            withAnimation(motion, completionCriteria: .logicallyComplete) {
                progress = 0
            } completion: {
                if mine == run { finish() }
            }
            return
        }
        let target: MacOverviewTarget? = frozen.fromPlus ? .plus : frozen.focus.map { .card($0) }
        instantly {
            heroFromPlus = frozen.fromPlus
            heroTab = frozen.focus
            if heroImageTab != frozen.focus { heroImage = nil }
            showsHero = false
            progress = 1
            placed = nil
        }
        Task { @MainActor in
            // The card's (or the "+" button's) place is looked up on the next pass.
            var steps = 0
            while placed != target && steps < 4 {
                try? await Task.sleep(for: Self.waitStep)
                steps += 1
            }
            guard mine == run else { return }
            let canZoom = !reduceMotion && target != nil && placed == target
                && (frozen.fromPlus || frozen.focus.map { hasPicture($0) } == true)
            if canZoom {
                instantly {
                    solidGround = true
                    showsHero = true
                }
                try? await Task.sleep(for: Self.waitStep)
                guard mine == run else { return }
            } else {
                instantly { solidGround = false }
            }
            withAnimation(motion, completionCriteria: .logicallyComplete) {
                progress = 0
            } completion: {
                if mine == run { finish() }
            }
        }
    }

    /// The zoom is back in the page: the overview is gone.
    private func finish() {
        instantly {
            showsHero = false
            solidGround = false
            openSettled = false
            progress = 0
            heroTab = nil
            heroFromPlus = false
            heroImage = nil
            heroImageTab = nil
            placed = nil
        }
        browser.overviewSettled()
    }
}

/// What the zoom lands on: a card's picture, or the "+" button (a new tab).
private enum MacOverviewTarget: Hashable {
    case card(UUID)
    case plus
}

/// Where the cards' pictures (by tab) and the "+" button are, as anchors: resolved by the
/// overview's own geometry, so both ends of the zoom are in one coordinate space.
private struct MacOverviewAnchors: PreferenceKey {
    static let defaultValue: [MacOverviewTarget: Anchor<CGRect>] = [:]

    static func reduce(value: inout [MacOverviewTarget: Anchor<CGRect>], nextValue: () -> [MacOverviewTarget: Anchor<CGRect>]) {
        value.merge(nextValue()) { _, new in new }
    }
}

/// A tab's picture: the page's picture drawn at the frame's width, its aspect kept, top aligned
/// and cropped below; the start page live and scaled down; before the first picture the page's
/// own colour with the site's icon in the middle (nothing for a blank page).
private struct MacTabPicture: View {
    let tab: BrowserTab
    let browser: BrowserModel
    let layoutWidth: CGFloat
    /// A picture to draw instead of the tab's thumbnail (the zoom's sharp one).
    let image: PlatformImage?

    init(tab: BrowserTab, browser: BrowserModel, layoutWidth: CGFloat, image: PlatformImage?) {
        self.tab = tab
        self.browser = browser
        self.layoutWidth = layoutWidth
        self.image = image
    }

    var body: some View {
        if tab.isStartPage {
            startPage
        } else {
            thumbnail
        }
    }

    private var isBlank: Bool {
        tab.page.url?.absoluteString == "about:blank"
    }

    private var thumbnail: some View {
        GeometryReader { proxy in
            if let picture = image ?? browser.thumbnail(of: tab.id) {
                Image(platformImage: picture)
                    .resizable()
                    .interpolation(.high)
                    .frame(
                        width: proxy.size.width,
                        height: OverviewZoom.fittedHeight(imageSize: picture.size, width: proxy.size.width))
            } else if !isBlank {
                FaviconView(url: tab.page.url, size: 32, isPrivate: tab.isPrivate)
                    .frame(width: proxy.size.width, height: proxy.size.height)
            }
        }
        .background(pageBackground)
        .clipped()
        .accessibilityHidden(true)
    }

    private var pageBackground: Color {
        browser.pageBackgroundColor(of: tab.id).map { Color(nsColor: $0) } ?? Color(nsColor: .windowBackgroundColor)
    }

    /// The start page as it is (the same view, live), laid out at the window's width and scaled
    /// to the card; it does not take clicks (the card does).
    private var startPage: some View {
        GeometryReader { proxy in
            let width = max(layoutWidth, 1)
            let scale = max(proxy.size.width, 1) / width
            StartPageContent(model: browser, tabID: tab.id, isPrivate: tab.isPrivate)
                .frame(width: width, height: proxy.size.height / scale, alignment: .topLeading)
                .drawingGroup()
                .scaleEffect(scale, anchor: .topLeading)
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .clipped()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Catches the middle mouse button over a card (SwiftUI has no such gesture). Every other
/// event passes through to the card (the view is only hit for the middle button).
private struct MiddleClickCatcher: NSViewRepresentable {
    let action: () -> Void

    func makeNSView(context: Context) -> MiddleClickView {
        let view = MiddleClickView()
        view.action = action
        return view
    }

    func updateNSView(_ view: MiddleClickView, context: Context) {
        view.action = action
    }
}

private final class MiddleClickView: NSView {
    var action: (() -> Void)?

    override func hitTest(_ point: NSPoint) -> NSView? {
        guard let event = NSApp.currentEvent, event.buttonNumber == 2,
            event.type == .otherMouseDown || event.type == .otherMouseUp
        else { return nil }
        return super.hitTest(point)
    }

    override func otherMouseDown(with event: NSEvent) {}

    override func otherMouseUp(with event: NSEvent) {
        if event.buttonNumber == 2 { action?() }
    }
}
