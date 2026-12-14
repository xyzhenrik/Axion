import AxionKit
import Foundation
import Observation

/// A set of tabs, as the desktop sidebar lists them: the tabs outside every group, a tab
/// group's, or the window's private tabs. The tab bar shows the tabs of one set at a time.
public enum TabSet: Hashable, Sendable {
    case normal
    case group(UUID)
    case privateTabs
}

/// A tab group's colour (the desktop's `GroupColor`, in the same order).
public enum TabGroupColor: Int, CaseIterable, Sendable {
    case blue, red, orange, yellow, green, purple, pink, grey
}

/// A tab group. The tab model is local to the app until the core has tabs (FFI).
public struct TabGroup: Identifiable, Hashable, Sendable {
    public let id: UUID
    public var name: String
    public var color: TabGroupColor

    public init(id: UUID = UUID(), name: String, color: TabGroupColor) {
        self.id = id
        self.name = name
        self.color = color
    }
}

/// A tab as the chrome shows it. `url == nil` is the start page.
public struct BrowserTab: Identifiable, Hashable, Sendable {
    public let id: UUID
    public var page: PageState
    /// The set the tab belongs to.
    public var tabSet: TabSet

    public init(id: UUID = UUID(), page: PageState = PageState(), tabSet: TabSet = .normal) {
        self.id = id
        self.page = page
        self.tabSet = tabSet
    }

    public var isStartPage: Bool { page.url == nil }
    /// Private tabs leave no history.
    public var isPrivate: Bool { tabSet == .privateTabs }

    public func displayTitle(_ t: Localizer) -> String {
        if !page.title.isEmpty { return page.title }
        if let host = page.url?.host { return host }
        return t("Start Page")
    }
}

/// One browser window's state: tabs, the address field, the library lists. Platform-neutral so
/// the later iOS/iPadOS app reuses it.
@MainActor
@Observable
public final class BrowserModel {
    /// Every tab of the window, of all sets (`visibleTabs`: the shown set's).
    public private(set) var tabs: [BrowserTab] = []
    public var selectedTabID: UUID? = nil
    public private(set) var groups: [TabGroup] = []
    /// The set the tab bar shows.
    public private(set) var shownSet: TabSet = .normal
    /// Sets whose tabs the sidebar does not list (folded with their row's chevron).
    public private(set) var foldedSets: Set<TabSet> = []
    /// The selected tab of each set, so showing a set again selects where it was left.
    @ObservationIgnored private var selectedInSet: [TabSet: UUID] = [:]
    /// What the address field shows or the user is typing.
    public var addressText = ""
    public var isEditingAddress = false
    public private(set) var suggestions: [SearchResult] = []
    public private(set) var bookmarks: [Bookmark] = []
    public private(set) var history: [HistoryItem] = []
    /// The download list (ended downloads), newest first.
    public private(set) var downloads: [DownloadItem] = []
    /// The Playlist's videos.
    public private(set) var playlist: [PlaylistItem] = []
    /// A Quick Access panel the sidebar shows once it appears (`--quick-access` on the Mac);
    /// the sidebar takes it (sets it to nil) when it opens the panel.
    public var requestedPanel: QuickAccessPanel? = nil
    /// The last error from the core, shown in the window (nil when everything worked).
    public var errorMessage: String? = nil
    /// Goes up each time something asks for the address field (the "focus address bar"
    /// shortcut); the field takes the focus when it changes.
    public private(set) var addressFocusRequest = 0
    /// Addresses of closed tabs, the last closed last ("reopen closed tab").
    public private(set) var closedTabs: [URL] = []
    /// The iPhone's bottom bar is minimized: the page was scrolled down (Safari's behaviour);
    /// scrolling back up, reaching the top or switching tabs brings it back.
    public var barsMinimized = false
    /// Goes up each time something asks the shown page to scroll down (`--scroll-demo`).
    public private(set) var scrollDemoRequest = 0
    /// Where the scroll direction last turned (the bars change after `ScrollMetrics.distance`).
    @ObservationIgnored private var scrollAnchor: CGFloat = 0

    public let profile: AxionProfile?
    /// The search URL (`general.search_url`; `{}` is the query).
    public var searchTemplate: String
    @ObservationIgnored private var hosts: [UUID: any PageHost] = [:]
    private let makeHost: @MainActor () -> any PageHost

    /// `profile` is nil when it could not be opened (`errorMessage` says why).
    public init(
        profile: AxionProfile?, searchTemplate: String = AddressInput.defaultSearchTemplate,
        makeHost: @escaping @MainActor () -> any PageHost = { WebKitPageHost() }
    ) {
        self.profile = profile
        self.searchTemplate = searchTemplate
        self.makeHost = makeHost
        newTab()
        reloadLibrary()
    }

    // MARK: Tabs

    public var selectedTab: BrowserTab? {
        tabs.first { $0.id == selectedTabID }
    }

    /// The host of the selected tab, created on first use.
    public var selectedHost: (any PageHost)? {
        guard let id = selectedTabID else { return nil }
        return host(for: id)
    }

    /// The shown set's tabs (the tab bar).
    public var visibleTabs: [BrowserTab] {
        members(of: shownSet)
    }

    public func members(of set: TabSet) -> [BrowserTab] {
        tabs.filter { $0.tabSet == set }
    }

    /// A new tab in the shown set.
    public func newTab(url: URL? = nil) {
        let tab = BrowserTab(tabSet: shownSet)
        tabs.append(tab)
        setSelection(tab.id)
        if let url {
            open(url)
        } else {
            syncAddress()
        }
    }

    /// Selects a tab; one of another set shows that set.
    public func select(_ id: UUID) {
        guard let tab = tabs.first(where: { $0.id == id }) else { return }
        shownSet = tab.tabSet
        setSelection(id)
        syncAddress()
    }

    private func setSelection(_ id: UUID) {
        if selectedTabID != id {
            barsMinimized = false
            scrollAnchor = 0
        }
        selectedTabID = id
        if let tab = tabs.first(where: { $0.id == id }) {
            selectedInSet[tab.tabSet] = id
        }
    }

    /// Shows a set in the tab bar (with the tab selected there last) and lists its tabs; a set
    /// without tabs gets a new one.
    public func show(_ set: TabSet) {
        foldedSets.remove(set)
        shownSet = set
        let inSet = members(of: set)
        if inSet.isEmpty {
            newTab()
            return
        }
        let remembered = selectedInSet[set].flatMap { id in inSet.first { $0.id == id } }
        setSelection((remembered ?? inSet[0]).id)
        syncAddress()
    }

    /// Folds or unfolds a set's tabs in the sidebar.
    public func toggleFold(_ set: TabSet) {
        if foldedSets.contains(set) {
            foldedSets.remove(set)
        } else {
            foldedSets.insert(set)
        }
    }

    /// A new tab group with one new tab, shown. An empty name is "Untitled Group" in the UI.
    public func newGroup(name: String) {
        let colors = TabGroupColor.allCases
        let group = TabGroup(
            name: name.trimmingCharacters(in: .whitespaces), color: colors[groups.count % colors.count])
        groups.append(group)
        show(.group(group.id))
    }

    /// A new private tab, shown.
    public func newPrivateTab() {
        shownSet = .privateTabs
        newTab()
    }

    public func close(_ id: UUID) {
        guard let index = tabs.firstIndex(where: { $0.id == id }) else { return }
        let set = tabs[index].tabSet
        if set != .privateTabs, let url = tabs[index].page.url { closedTabs.append(url) }
        hosts[id]?.stopLoading()
        hosts[id] = nil
        tabs.remove(at: index)
        if selectedInSet[set] == id { selectedInSet[set] = nil }
        let left = members(of: set)
        if left.isEmpty {
            // An empty group goes away; the last private tab ends private browsing.
            if case .group(let groupID) = set {
                groups.removeAll { $0.id == groupID }
                foldedSets.remove(set)
            }
            if set == shownSet || selectedTabID == id {
                show(.normal)
            }
        } else if selectedTabID == id {
            // The neighbour in the same set, as the tab bar shows it.
            let after = tabs[index...].first { $0.tabSet == set }
            setSelection((after ?? left[left.count - 1]).id)
            syncAddress()
        }
    }

    /// Closes the selected tab.
    public func closeSelectedTab() {
        if let id = selectedTabID { close(id) }
    }

    /// Opens the last closed tab again.
    public func reopenClosedTab() {
        guard let url = closedTabs.popLast() else { return }
        newTab(url: url)
    }

    /// The next tab (after the last: the first).
    public func selectNextTab() {
        selectTab(offset: 1)
    }

    /// The previous tab (before the first: the last).
    public func selectPreviousTab() {
        selectTab(offset: -1)
    }

    private func selectTab(offset: Int) {
        let shown = visibleTabs
        guard !shown.isEmpty, let index = shown.firstIndex(where: { $0.id == selectedTabID }) else { return }
        select(shown[(index + offset + shown.count) % shown.count].id)
    }

    /// The n-th tab of the shown set (1-based); nothing when there are fewer.
    public func selectTab(number: Int) {
        let shown = visibleTabs
        guard number >= 1, number <= shown.count else { return }
        select(shown[number - 1].id)
    }

    public func selectLastTab() {
        if let last = visibleTabs.last { select(last.id) }
    }

    /// Asks the address field to take the focus.
    public func focusAddressField() {
        addressFocusRequest += 1
    }

    private func host(for id: UUID) -> any PageHost {
        if let existing = hosts[id] { return existing }
        let created = makeHost()
        created.onChange = { [weak self] state, finished in
            self?.pageChanged(id, state: state, finished: finished)
        }
        created.onScroll = { [weak self] offset in
            guard let self, self.selectedTabID == id else { return }
            self.pageScrolled(to: offset)
        }
        hosts[id] = created
        return created
    }

    private func pageChanged(_ id: UUID, state: PageState, finished: Bool) {
        guard let index = tabs.firstIndex(where: { $0.id == id }) else { return }
        tabs[index].page = state
        if id == selectedTabID, !isEditingAddress { syncAddress() }
        if finished, !tabs[index].isPrivate, let url = state.url, let profile {
            do {
                try profile.recordVisit(url: url.absoluteString, title: state.title)
                history = try profile.recentHistory(limit: 50)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    // MARK: Scrolling

    private enum ScrollMetrics {
        /// Near the top of a page the bars always show.
        static let topZone: CGFloat = 44
        /// How far a page must scroll in one direction before the bars change.
        static let distance: CGFloat = 24
    }

    /// The shown page (or the start page) scrolled to `offset` points from its top: scrolling
    /// down minimizes the bars, scrolling up or reaching the top shows them again.
    public func pageScrolled(to offset: CGFloat) {
        if offset <= ScrollMetrics.topZone {
            if barsMinimized { barsMinimized = false }
            scrollAnchor = offset
            return
        }
        if barsMinimized {
            if offset < scrollAnchor - ScrollMetrics.distance {
                barsMinimized = false
                scrollAnchor = offset
            } else if offset > scrollAnchor {
                scrollAnchor = offset
            }
        } else {
            if offset > scrollAnchor + ScrollMetrics.distance {
                barsMinimized = true
                scrollAnchor = offset
            } else if offset < scrollAnchor {
                scrollAnchor = offset
            }
        }
    }

    /// Scrolls the shown page down by most of a screen (`--scroll-demo`).
    public func requestScrollDemo() {
        scrollDemoRequest += 1
        if selectedTab?.isStartPage == false { selectedHost?.scrollDown() }
    }

    // MARK: Navigation

    public func open(_ url: URL) {
        if selectedTabID == nil { newTab() }
        guard let id = selectedTabID, let index = tabs.firstIndex(where: { $0.id == id }) else { return }
        tabs[index].page.url = url
        isEditingAddress = false
        suggestions = []
        host(for: id).load(url)
        syncAddress()
    }

    /// Opens what the address field holds (an address or a search).
    public func submitAddress() {
        guard let input = AddressInput.parse(addressText),
            let url = input.destination(searchTemplate: searchTemplate)
        else { return }
        open(url)
    }

    public func open(_ result: SearchResult) {
        if let url = URL(string: result.url) { open(url) }
    }

    public func goBack() { selectedHost?.goBack() }
    public func goForward() { selectedHost?.goForward() }

    public var canGoBack: Bool { selectedTab?.page.canGoBack == true }
    public var canGoForward: Bool { selectedTab?.page.canGoForward == true }
    /// A page is shown (the start page has nothing to reload).
    public var canReload: Bool { selectedTab?.isStartPage == false }
    public var isLoading: Bool { selectedTab?.page.isLoading == true }

    public func reload() {
        guard canReload else { return }
        selectedHost?.reload()
    }

    public func stopLoading() {
        selectedHost?.stopLoading()
    }

    public func reloadOrStop() {
        guard selectedTab?.isStartPage == false, let host = selectedHost else { return }
        if host.state.isLoading { host.stopLoading() } else { host.reload() }
    }

    /// Back to the start page in the selected tab (a fresh tab replaces it).
    public func showStartPage() {
        guard let id = selectedTabID, let index = tabs.firstIndex(where: { $0.id == id }) else { return }
        hosts[id]?.stopLoading()
        hosts[id] = nil
        tabs[index] = BrowserTab(id: id, tabSet: tabs[index].tabSet)
        syncAddress()
    }

    /// The field shows the page address while not editing.
    public func syncAddress() {
        addressText = selectedTab?.page.url?.absoluteString ?? ""
    }

    // MARK: Search and library

    public func addressEdited() {
        guard isEditingAddress else { return }
        let query = addressText.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty, let profile else {
            suggestions = []
            return
        }
        do {
            suggestions = try profile.searchEverything(query)
        } catch {
            suggestions = []
            errorMessage = error.localizedDescription
        }
    }

    public func endEditing() {
        isEditingAddress = false
        suggestions = []
        syncAddress()
    }

    public func reloadLibrary() {
        guard let profile else { return }
        do {
            bookmarks = try profile.bookmarks()
            history = try profile.recentHistory(limit: 50)
            downloads = try profile.downloads()
            playlist = try profile.playlist()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    public func removeDownload(_ download: DownloadItem) {
        guard let profile else { return }
        do {
            try profile.removeDownload(id: download.id)
            downloads = try profile.downloads()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// Empties the download list (the files stay).
    public func clearDownloads() {
        guard let profile else { return }
        do {
            try profile.clearDownloads()
            downloads = try profile.downloads()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    public func removePlaylistItem(_ item: PlaylistItem) {
        guard let profile else { return }
        do {
            try profile.removePlaylistItem(id: item.id)
            playlist = try profile.playlist()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    public var isSelectedPageBookmarked: Bool {
        guard let url = selectedTab?.page.url?.absoluteString else { return false }
        return bookmarks.contains { $0.url == url }
    }

    /// Adds the selected page to the bookmarks, or removes it when it is already there.
    public func toggleBookmark() {
        guard let profile, let page = selectedTab?.page, let url = page.url?.absoluteString else { return }
        do {
            if let existing = bookmarks.first(where: { $0.url == url }) {
                try profile.removeBookmark(id: existing.id)
            } else {
                try profile.addBookmark(url: url, title: page.title)
            }
            bookmarks = try profile.bookmarks()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    public func removeBookmark(_ bookmark: Bookmark) {
        guard let profile else { return }
        do {
            try profile.removeBookmark(id: bookmark.id)
            bookmarks = try profile.bookmarks()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
