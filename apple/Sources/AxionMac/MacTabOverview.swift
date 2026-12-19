import AppKit
import AxionKit
import AxionUI
import SwiftUI

/// The Mac's tab overview (the desktop's `tab_overview`): a grid of the shown set's tabs that
/// covers the window. Landscape cards with the page's picture (`takeSnapshot` thumbnails, the
/// start page live), the site's icon and title under each, a close button on hover (a pin for a
/// pinned tab), the context menu of the tab strip. The top row has the "..." menu (tab groups,
/// New Tab Group, Copy Links, Add Bookmarks), the Tabs | Private switch, the search field, New
/// Tab and Done (Escape). It reuses `TabOverviewLayout`, `OverviewSets`, `OverviewZoom`'s
/// timing and the iPad's card look; the page does not zoom into its card (the cards fade and
/// grow in with `OverviewZoom.cardsStartScale` instead).
struct MacTabOverview: View {
    let browser: BrowserModel
    @Environment(\.localizer) private var t
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var query = ""
    @State private var namingGroup = false
    @State private var groupName = ""

    init(browser: BrowserModel) {
        self.browser = browser
    }

    var body: some View {
        let shown = browser.visibleTabs(matching: query)
        VStack(spacing: 0) {
            topBar
            grid(shown)
        }
        .background(.background)
        .alert(t("New Tab Group"), isPresented: $namingGroup) {
            TextField(t("Group Name"), text: $groupName)
            Button(t("Create")) { browser.newGroup(name: groupName) }
            Button(t("Cancel"), role: .cancel) {}
        }
    }

    // MARK: Grid

    private func grid(_ shown: [BrowserTab]) -> some View {
        GeometryReader { proxy in
            let layout = TabOverviewLayout(isRegular: true)
            let page = CGSize(width: proxy.size.width, height: proxy.size.height)
            OverviewCards(
                browser: browser, tabs: shown, layout: layout, width: proxy.size.width, pageSize: page
            )
            .overlay {
                if !query.isEmpty && shown.isEmpty {
                    ContentUnavailableView.search(text: query)
                }
            }
        }
    }

    // MARK: Top row

    private var topBar: some View {
        HStack(spacing: 10) {
            moreMenu
            Spacer(minLength: 0)
            setPicker
            Spacer(minLength: 0)
            searchField
            Button {
                browser.newTabFromOverview()
            } label: {
                Image(systemName: "plus").frame(width: 24, height: 24)
            }
            .buttonStyle(.glass)
            .buttonBorderShape(.circle)
            .help(t("New Tab"))
            .accessibilityLabel(t("New Tab"))
            Button(t("Done")) { browser.closeTabOverview() }
                .buttonStyle(.glassProminent)
                .keyboardShortcut(.cancelAction)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
    }

    private var searchField: some View {
        HStack(spacing: 6) {
            Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
            TextField(t("Search Tabs"), text: $query)
                .textFieldStyle(.plain)
        }
        .padding(.horizontal, 12)
        .frame(width: 220, height: 30)
        .glassEffect(.regular, in: Capsule())
    }

    // MARK: Tabs | Private

    private var currentSegment: OverviewSegment { OverviewSets.segment(of: browser.shownSet) }

    private var setPicker: some View {
        let selection = Binding<OverviewSegment>(
            get: { currentSegment },
            set: { browser.show(OverviewSets.set(for: $0, current: browser.shownSet)) })
        return Picker(t("Tabs"), selection: selection) {
            ForEach(OverviewSets.order(isRegular: true), id: \.self) { segment in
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

    // MARK: Menu

    private var moreMenu: some View {
        Menu {
            moreMenuContent
        } label: {
            Image(systemName: "ellipsis").frame(width: 24, height: 24)
        }
        .menuStyle(.button)
        .buttonStyle(.glass)
        .buttonBorderShape(.circle)
        .fixedSize()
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
}

/// The cards of one set, laid out from the width they are given and scrolled to the shown tab.
private struct OverviewCards: View {
    let browser: BrowserModel
    let tabs: [BrowserTab]
    let layout: TabOverviewLayout
    let width: CGFloat
    let pageSize: CGSize
    @Environment(\.localizer) private var t

    init(browser: BrowserModel, tabs: [BrowserTab], layout: TabOverviewLayout, width: CGFloat, pageSize: CGSize) {
        self.browser = browser
        self.tabs = tabs
        self.layout = layout
        self.width = width
        self.pageSize = pageSize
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
            .onAppear {
                if let id = browser.selectedTabID, tabs.contains(where: { $0.id == id }) {
                    reader.scrollTo(id, anchor: .center)
                }
            }
        }
    }

    private func card(_ tab: BrowserTab, pictureHeight: CGFloat) -> some View {
        OverviewCard(
            tab: tab, browser: browser, title: tab.displayTitle(t), isSelected: tab.id == browser.selectedTabID,
            pictureHeight: pictureHeight, layoutWidth: pageSize.width, layout: layout
        )
        .id(tab.id)
    }
}

/// One tab's card: its picture (selected: an accent border), the close button or pin in the
/// corner, the site's icon and title below.
private struct OverviewCard: View {
    let tab: BrowserTab
    let browser: BrowserModel
    let title: String
    let isSelected: Bool
    let pictureHeight: CGFloat
    let layoutWidth: CGFloat
    let layout: TabOverviewLayout
    @Environment(\.localizer) private var t
    @State private var hovering = false

    init(
        tab: BrowserTab, browser: BrowserModel, title: String, isSelected: Bool, pictureHeight: CGFloat,
        layoutWidth: CGFloat, layout: TabOverviewLayout
    ) {
        self.tab = tab
        self.browser = browser
        self.title = title
        self.isSelected = isSelected
        self.pictureHeight = pictureHeight
        self.layoutWidth = layoutWidth
        self.layout = layout
    }

    private var shape: RoundedRectangle {
        RoundedRectangle(cornerRadius: layout.cornerRadius, style: .continuous)
    }

    var body: some View {
        VStack(spacing: layout.titleGap) {
            picture
            titleRow
        }
        .contentShape(Rectangle())
        .onTapGesture { browser.chooseFromOverview(tab.id) }
        .onHover { hovering = $0 }
        .contextMenu { TabMenuItems(model: browser, tab: tab) }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
    }

    private var picture: some View {
        MacTabPicture(tab: tab, browser: browser, layoutWidth: layoutWidth)
            .frame(height: pictureHeight)
            .frame(maxWidth: .infinity)
            .clipShape(shape)
            .overlay {
                shape.strokeBorder(
                    isSelected ? Color.accentColor : Color.primary.opacity(0.1), lineWidth: isSelected ? 3 : 1)
            }
            .overlay(alignment: .topTrailing) { cornerButton }
    }

    /// Close (x, on hover), or a pin for a pinned tab (Unpin or Close Tab in the menu).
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
            Button {
                browser.close(tab.id)
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .bold))
                    .foregroundStyle(.secondary)
                    .frame(width: 24, height: 24)
                    .background(.ultraThinMaterial, in: Circle())
                    .padding(6)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .opacity(hovering || isSelected ? 1 : 0)
            .accessibilityLabel(t("Close Tab"))
        }
    }

    /// The site's icon and title under the picture, the speaker for a tab with sound.
    private var titleRow: some View {
        HStack(spacing: 5) {
            if tab.isStartPage {
                Image(systemName: "star.fill")
                    .font(.system(size: 10))
                    .foregroundStyle(Color.accentColor)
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
        .frame(height: layout.titleHeight)
        .frame(maxWidth: .infinity)
    }
}

/// A tab's picture: the page's thumbnail drawn at the frame's width, its aspect kept, top
/// aligned and cropped below; the start page live and scaled down; before the first picture the
/// page's own background colour (blank, no stand-in).
private struct MacTabPicture: View {
    let tab: BrowserTab
    let browser: BrowserModel
    let layoutWidth: CGFloat

    init(tab: BrowserTab, browser: BrowserModel, layoutWidth: CGFloat) {
        self.tab = tab
        self.browser = browser
        self.layoutWidth = layoutWidth
    }

    var body: some View {
        if tab.isStartPage {
            startPage
        } else {
            thumbnail
        }
    }

    private var thumbnail: some View {
        GeometryReader { proxy in
            if let picture = browser.thumbnail(of: tab.id) {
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
