import AxionKit
import Foundation
import Observation

/// A tab as the chrome shows it. `url == nil` is the start page.
public struct BrowserTab: Identifiable, Hashable, Sendable {
    public let id: UUID
    public var page: PageState

    public init(id: UUID = UUID(), page: PageState = PageState()) {
        self.id = id
        self.page = page
    }

    public var isStartPage: Bool { page.url == nil }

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
    public private(set) var tabs: [BrowserTab] = []
    public var selectedTabID: UUID? = nil
    /// What the address field shows or the user is typing.
    public var addressText = ""
    public var isEditingAddress = false
    public private(set) var suggestions: [SearchResult] = []
    public private(set) var bookmarks: [Bookmark] = []
    public private(set) var history: [HistoryItem] = []
    /// The last error from the core, shown in the window (nil when everything worked).
    public var errorMessage: String? = nil
    /// Goes up each time something asks for the address field (the "focus address bar"
    /// shortcut); the field takes the focus when it changes.
    public private(set) var addressFocusRequest = 0
    /// Addresses of closed tabs, the last closed last ("reopen closed tab").
    public private(set) var closedTabs: [URL] = []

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

    public func newTab(url: URL? = nil) {
        let tab = BrowserTab()
        tabs.append(tab)
        selectedTabID = tab.id
        if let url {
            open(url)
        } else {
            syncAddress()
        }
    }

    public func select(_ id: UUID) {
        guard tabs.contains(where: { $0.id == id }) else { return }
        selectedTabID = id
        syncAddress()
    }

    public func close(_ id: UUID) {
        guard let index = tabs.firstIndex(where: { $0.id == id }) else { return }
        if let url = tabs[index].page.url { closedTabs.append(url) }
        hosts[id]?.stopLoading()
        hosts[id] = nil
        tabs.remove(at: index)
        if tabs.isEmpty {
            newTab()
        } else if selectedTabID == id {
            selectedTabID = tabs[min(index, tabs.count - 1)].id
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
        guard !tabs.isEmpty, let index = tabs.firstIndex(where: { $0.id == selectedTabID }) else { return }
        select(tabs[(index + offset + tabs.count) % tabs.count].id)
    }

    /// The n-th tab (1-based); nothing when there are fewer.
    public func selectTab(number: Int) {
        guard number >= 1, number <= tabs.count else { return }
        select(tabs[number - 1].id)
    }

    public func selectLastTab() {
        if let last = tabs.last { select(last.id) }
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
        hosts[id] = created
        return created
    }

    private func pageChanged(_ id: UUID, state: PageState, finished: Bool) {
        guard let index = tabs.firstIndex(where: { $0.id == id }) else { return }
        tabs[index].page = state
        if id == selectedTabID, !isEditingAddress { syncAddress() }
        if finished, let url = state.url, let profile {
            do {
                try profile.recordVisit(url: url.absoluteString, title: state.title)
                history = try profile.recentHistory(limit: 50)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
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
        tabs[index] = BrowserTab(id: id)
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
