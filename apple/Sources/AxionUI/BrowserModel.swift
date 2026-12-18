import AxionKit
import Foundation
import Observation

#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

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

    /// The desktop's stable key (`blue`, `red`, ...), as the saved session holds it.
    public var key: String {
        switch self {
        case .blue: "blue"
        case .red: "red"
        case .orange: "orange"
        case .yellow: "yellow"
        case .green: "green"
        case .purple: "purple"
        case .pink: "pink"
        case .grey: "grey"
        }
    }

    public init?(key: String) {
        guard let color = Self.allCases.first(where: { $0.key == key }) else { return nil }
        self = color
    }
}

/// A tab group. The tabs live in the app; the core saves them for session restore.
public struct TabGroup: Identifiable, Hashable, Sendable {
    public let id: UUID
    public var name: String
    public var color: TabGroupColor
    /// The desktop's icon key and old fold flag: not shown here, written back unchanged.
    public var icon: String
    public var isCollapsed: Bool

    public init(id: UUID = UUID(), name: String, color: TabGroupColor, icon: String = "", isCollapsed: Bool = false) {
        self.id = id
        self.name = name
        self.color = color
        self.icon = icon
        self.isCollapsed = isCollapsed
    }
}

/// A tab as the chrome shows it. `url == nil` is the start page.
public struct BrowserTab: Identifiable, Hashable, Sendable {
    public let id: UUID
    public var page: PageState
    /// The set the tab belongs to.
    public var tabSet: TabSet
    /// Pinned tabs come first in their set, show only their icon in the tab bar and have no
    /// close button (Unpin first, or Close Tab in their menu). Saved with the session.
    public var isPinned: Bool

    public init(id: UUID = UUID(), page: PageState = PageState(), tabSet: TabSet = .normal, isPinned: Bool = false) {
        self.id = id
        self.page = page
        self.tabSet = tabSet
        self.isPinned = isPinned
    }

    public var isStartPage: Bool { page.url == nil }
    /// Private tabs leave no history.
    public var isPrivate: Bool { tabSet == .privateTabs }
    /// Private tabs cannot be pinned (as on the desktop).
    public var canPin: Bool { !isPrivate }
    /// The speaker shows while the page plays audio or the tab is muted (the desktop's rule).
    public var showsSpeaker: Bool { page.isPlayingAudio || page.isMuted }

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
    /// The user typed into the field since it got focus (the page's own address, shown while the
    /// field merely has focus, is not a query).
    public internal(set) var addressTyped = false
    /// What was searched for ("Recent Searches"), newest first (empty when switched off).
    public internal(set) var recentSearches: [String] = []
    /// The address field's settings (`address.*`, `layout.phone_bar_style`).
    public var addressBar = AddressBarOptions()
    public private(set) var bookmarks: [Bookmark] = []
    public private(set) var history: [HistoryItem] = []
    /// The download list (ended downloads), newest first.
    public private(set) var downloads: [DownloadItem] = []
    /// The Playlist's videos.
    public private(set) var playlist: [PlaylistItem] = []
    /// The Reading List, newest first.
    public private(set) var readingList: [ReadingListItem] = []
    /// A Quick Access panel the sidebar shows once it appears (`--quick-access` on the Mac);
    /// the sidebar takes it (sets it to nil) when it opens the panel.
    public var requestedPanel: QuickAccessPanel? = nil
    /// The password vault (Quick Access › Passwords): one per profile, shared by the windows.
    public var vault: VaultStore? = nil
    /// Saved logins in web pages (AutoFill): the app makes it with the vault; tabs created
    /// afterwards report their sign-in forms to it.
    public var autofill: AutofillController? = nil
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
    /// `tabs.show_audio_indicator` (the desktop's key): tabs show a speaker while they play
    /// audio or are muted.
    public var showsAudioIndicator = true
    /// `sidebar.reading_list_mark_read_on_open` (the desktop's key): opening a page from the
    /// Reading List marks it read.
    public var marksReadingItemsReadOnOpen = true
    /// Tabs `--demo-audio` marks as playing audio (CI screenshots; no sound is played).
    @ObservationIgnored private var demoAudibleTabs: Set<UUID> = []

    /// The window's tabs came from the saved session (launch addresses then open in new tabs).
    public private(set) var restoredSession = false
    /// Called after every change the saved session holds (tabs, groups, pins, selection, a
    /// page's address or title); `SessionKeeper` saves a moment later.
    @ObservationIgnored public var onSessionChange: (() -> Void)?
    /// WebKit's saved per-tab state (exact back/forward list and scroll), for restored tabs.
    @ObservationIgnored public var tabStates: TabStateArchive?
    /// Restored tabs that have not loaded yet (they load when first shown), with what the
    /// session holds for them (written back unchanged until they load).
    @ObservationIgnored private var unloaded: [UUID: UnloadedTab] = [:]
    /// When each tab was last shown (the saved session's `last_viewed`).
    @ObservationIgnored private var lastViewed: [UUID: Date] = [:]
    /// The background thumbnail pass also loads restored tabs that have a picture from disk
    /// (`waitForThumbnails`, CI); otherwise those stay unloaded until shown.
    @ObservationIgnored private var picturesUnloadedTabs = false

    private struct UnloadedTab {
        var url: URL
        var history: [SessionHistoryEntry]
        var historyIndex: Int
    }

    public let profile: AxionProfile?
    /// The start page's settings, wallpaper and top sites, shared by every start page tab of the
    /// window (`StartPage`).
    @ObservationIgnored public private(set) lazy var startPage = StartPageStore(profile: profile)
    /// The search URL (`general.search_url`; `{}` is the query).
    public var searchTemplate: String
    @ObservationIgnored private var hosts: [UUID: any PageHost] = [:]
    private let makeHost: @MainActor () -> any PageHost

    /// Pictures of the tabs' pages for the tab overview, by tab (JPEG-backed images, so they
    /// stay small in memory). Only while `capturesThumbnails` is on.
    public private(set) var thumbnails: [UUID: PlatformImage] = [:]
    /// Whether the window makes tab thumbnails (the iPhone layout has a tab overview; the Mac
    /// and the iPad's regular layout do not, so they spend nothing on it).
    public var capturesThumbnails = false {
        didSet {
            if capturesThumbnails && !oldValue { startThumbnails() }
            if !capturesThumbnails { stopBackgroundThumbnails() }
        }
    }
    /// The tab whose page is drawn behind the shown one so it can be pictured (a web view only
    /// draws inside a window); one at a time, nil when none needs a picture.
    public private(set) var backgroundRenderTab: UUID? = nil
    /// The on-disk thumbnails of non-private tabs (Caches/Axion/Thumbnails), by page address.
    private let thumbnailFiles = ImageFileCache.inCaches(
        "Thumbnails", maxFiles: ThumbnailMetrics.maxFiles)
    /// The file each tab's thumbnail was written to (removed with the tab).
    @ObservationIgnored private var thumbnailFileOfTab: [UUID: String] = [:]
    /// Pending "picture this tab in a moment" requests (after a load or a scroll), by tab.
    @ObservationIgnored private var pendingSnapshots: [UUID: Task<Void, Never>] = [:]
    @ObservationIgnored private var backgroundTask: Task<Void, Never>?
    /// How often the background pass tried a tab (a page that never draws is given up on).
    @ObservationIgnored private var backgroundAttempts: [UUID: Int] = [:]

    /// `profile` is nil when it could not be opened (`errorMessage` says why).
    public init(
        profile: AxionProfile?, searchTemplate: String = AddressInput.defaultSearchTemplate,
        makeHost: @escaping @MainActor () -> any PageHost = { WebKitPageHost() }
    ) {
        self.profile = profile
        self.searchTemplate = searchTemplate
        self.makeHost = makeHost
        thumbnailFiles?.prune()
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
            // The page that is switched away from is still drawn: picture it now.
            if let previous = selectedTabID { captureThumbnail(of: previous) }
            if backgroundRenderTab == id { backgroundRenderTab = nil }
        }
        selectedTabID = id
        if let tab = tabs.first(where: { $0.id == id }) {
            selectedInSet[tab.tabSet] = id
        }
        lastViewed[id] = Date()
        // A restored tab loads when it is first shown.
        loadIfUnloaded(id)
        scheduleBackgroundThumbnails()
        sessionChanged()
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
        sessionChanged()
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
        autofill?.forget(tab: id.uuidString)
        dropThumbnail(of: id)
        demoAudibleTabs.remove(id)
        unloaded[id] = nil
        lastViewed[id] = nil
        tabs.remove(at: index)
        sessionChanged()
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

    // MARK: Pin and mute

    /// Pins or unpins a tab (private tabs cannot be pinned). Like the desktop's tab list, a
    /// pinned tab moves to the end of its set's pinned tabs and an unpinned one to just after
    /// them, so the pinned tabs always come first in their set.
    public func setPinned(_ id: UUID, _ pinned: Bool) {
        guard let index = tabs.firstIndex(where: { $0.id == id }) else { return }
        var tab = tabs[index]
        guard tab.isPinned != pinned, !pinned || tab.canPin else { return }
        tab.isPinned = pinned
        tabs.remove(at: index)
        tabs.insert(tab, at: pinnedBoundary(of: tab.tabSet))
        sessionChanged()
    }

    public func togglePinned(_ id: UUID) {
        guard let tab = tabs.first(where: { $0.id == id }) else { return }
        setPinned(id, !tab.isPinned)
    }

    /// Where the first unpinned tab of a set is in `tabs` (after the set's last tab when all
    /// are pinned, the end when the set is empty).
    private func pinnedBoundary(of set: TabSet) -> Int {
        if let first = tabs.firstIndex(where: { $0.tabSet == set && !$0.isPinned }) { return first }
        if let last = tabs.lastIndex(where: { $0.tabSet == set }) { return last + 1 }
        return tabs.count
    }

    /// Mutes or unmutes a tab's media; it stays muted across its page loads.
    public func setMuted(_ id: UUID, _ muted: Bool) {
        guard let index = tabs.firstIndex(where: { $0.id == id }), tabs[index].page.isMuted != muted else { return }
        tabs[index].page.isMuted = muted
        hosts[id]?.setMuted(muted)
    }

    /// Mute Tab / Unmute Tab (the speaker button and the tab's menu).
    public func toggleMute(_ id: UUID) {
        guard let tab = tabs.first(where: { $0.id == id }) else { return }
        setMuted(id, !tab.page.isMuted)
    }

    /// `--demo-audio` (CI screenshots): the shown set's tab `audioTab` (1-based) is marked as
    /// playing audio (its speaker shows; nothing is played) and tab `pinnedTab` is pinned.
    public func applyDemoAudio(audioTab: Int = 2, pinnedTab: Int = 3) {
        let shown = visibleTabs
        if audioTab >= 1, audioTab <= shown.count {
            let id = shown[audioTab - 1].id
            demoAudibleTabs.insert(id)
            if let index = tabs.firstIndex(where: { $0.id == id }) { tabs[index].page.isPlayingAudio = true }
        }
        if pinnedTab >= 1, pinnedTab <= shown.count {
            setPinned(shown[pinnedTab - 1].id, true)
        }
    }

    // MARK: AutoFill

    /// What the selected tab's autofill bar shows (nothing on the start page).
    public var selectedAutofill: TabAutofill {
        guard let id = selectedTabID, selectedTab?.isStartPage == false else { return TabAutofill() }
        return autofill?.state(of: id.uuidString) ?? TabAutofill()
    }

    /// The user picked a saved login in the bar: it is filled into the selected tab's page.
    public func fillLogin(_ login: LoginChoice, reason: String) {
        guard let id = selectedTabID, let autofill, let host = hosts[id] as? AutofillHost else { return }
        Task {
            if let script = await autofill.fillScript(
                tab: id.uuidString, url: host.autofillURL, loginID: login.id, reason: reason)
            {
                host.runAutofillScript(script)
            }
        }
    }

    /// The key button of the bar: unlock, then show this site's logins.
    public func unlockAutofill(reason: String) {
        guard let id = selectedTabID, let autofill, let host = hosts[id] as? AutofillHost else { return }
        Task { await autofill.unlockAndOffer(tab: id.uuidString, url: host.autofillURL, reason: reason) }
    }

    /// "Use Strong Password": fills a new strong password into the page's new-password fields.
    public func fillStrongPassword() {
        guard let id = selectedTabID, let autofill, let host = hosts[id] as? AutofillHost else { return }
        if let script = autofill.strongPasswordScript(tab: id.uuidString, url: host.autofillURL) {
            host.runAutofillScript(script)
        }
    }

    /// The close button of the bar.
    public func dismissAutofill() {
        guard let id = selectedTabID, let autofill, let host = hosts[id] as? AutofillHost else { return }
        autofill.dismiss(tab: id.uuidString, url: host.autofillURL)
    }

    /// "Save Password" / "Update Password" of the selected tab.
    public func acceptPasswordSave(reason: String) {
        guard let id = selectedTabID, let autofill else { return }
        Task { await autofill.acceptSave(tab: id.uuidString, reason: reason) }
    }

    /// "Not Now" of the selected tab's save offer.
    public func declinePasswordSave() {
        guard let id = selectedTabID, let autofill else { return }
        autofill.declineSave(tab: id.uuidString)
    }

    private func host(for id: UUID) -> any PageHost {
        if let existing = hosts[id] { return existing }
        let created = makeHost()
        if let web = created as? WebKitPageHost, let autofill {
            web.autofillTab = id.uuidString
            web.autofill = autofill
        }
        if tabs.first(where: { $0.id == id })?.page.isMuted == true { created.setMuted(true) }
        created.onChange = { [weak self] state, finished in
            self?.pageChanged(id, state: state, finished: finished)
        }
        created.onScroll = { [weak self] offset in
            guard let self, self.selectedTabID == id else { return }
            self.pageScrolled(to: offset)
            // Pictured again once the scrolling has stopped.
            self.scheduleThumbnail(of: id)
        }
        hosts[id] = created
        return created
    }

    private func pageChanged(_ id: UUID, state: PageState, finished: Bool) {
        guard let index = tabs.firstIndex(where: { $0.id == id }) else { return }
        var page = state
        // Muting is the tab's (the host follows it); `--demo-audio` keeps its mark.
        page.isMuted = tabs[index].page.isMuted
        page.isPlayingAudio = state.isPlayingAudio || demoAudibleTabs.contains(id)
        let before = tabs[index].page
        tabs[index].page = page
        if finished || before.url != page.url || before.title != page.title {
            sessionChanged()
        }
        if id == selectedTabID, !isEditingAddress { syncAddress() }
        if finished, let url = state.url {
            // A new page gets new tries in the background pass.
            backgroundAttempts[id] = nil
            scheduleThumbnail(of: id)
            scheduleBackgroundThumbnails()
            loadFavicon(of: id, url: url)
        }
        if finished, !tabs[index].isPrivate, let url = state.url, let profile {
            do {
                try profile.recordVisit(url: url.absoluteString, title: state.title)
                history = try profile.recentHistory(limit: 50)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    // MARK: Thumbnails

    private enum ThumbnailMetrics {
        /// A thumbnail's width in points (about twice a phone's card, so wider cards stay sharp).
        static let width: CGFloat = 240
        /// After a load ends or scrolling stops, the page settles this long before its picture.
        static let settle: Duration = .milliseconds(1500)
        /// How long the background pass waits for a page that is still loading.
        static let loadTimeout: Duration = .seconds(15)
        /// How often waiting code looks again.
        static let poll: Duration = .milliseconds(250)
        /// Tries per tab in the background pass (a page that never draws is given up on).
        static let maxAttempts = 2
        /// JPEG quality of thumbnails in memory and on disk.
        static let jpegQuality: CGFloat = 0.7
        /// Thumbnail files kept on disk (the oldest go first).
        static let maxFiles = 120
    }

    /// The picture of a tab's page (nil: none yet).
    public func thumbnail(of id: UUID) -> PlatformImage? {
        thumbnails[id]
    }

    /// The colour a tab's page draws behind its content (nil before it has one).
    public func pageBackgroundColor(of id: UUID) -> PlatformColor? {
        hosts[id]?.pageBackgroundColor
    }

    /// The host drawn behind the shown page for its thumbnail (`BrowserPageView`).
    public var backgroundRenderHost: (any PageHost)? {
        guard let id = backgroundRenderTab, id != selectedTabID else { return nil }
        return hosts[id]
    }

    /// The tab overview is about to open: picture the shown page as it is now.
    public func prepareOverview() {
        if let id = selectedTabID { captureThumbnail(of: id) }
    }

    /// Waits (at most `timeout`) until every tab that shows a page has a picture taken in this
    /// launch (`--load-all-tabs`); returns how many have one, of how many.
    public func waitForThumbnails(timeout: Duration) async -> (ready: Int, total: Int) {
        let clock = ContinuousClock()
        let deadline = clock.now.advanced(by: timeout)
        picturesUnloadedTabs = true
        scheduleBackgroundThumbnails()
        while clock.now < deadline {
            let pages = tabs.filter { !$0.isStartPage }
            if pages.allSatisfy({ freshThumbnails.contains($0.id) }) { break }
            // The shown page is pictured once it has loaded.
            if let id = selectedTabID, !freshThumbnails.contains(id), pendingSnapshots[id] == nil,
                selectedTab?.page.isLoading == false
            {
                captureThumbnail(of: id)
            }
            try? await Task.sleep(for: ThumbnailMetrics.poll)
        }
        let pages = tabs.filter { !$0.isStartPage }
        return (pages.filter { freshThumbnails.contains($0.id) }.count, pages.count)
    }

    /// Thumbnails taken in this launch (a picture from disk is shown until the page is pictured
    /// again).
    @ObservationIgnored private var freshThumbnails: Set<UUID> = []

    /// Pictures a tab's page now, if it is drawn (the shown one, or the background one).
    private func captureThumbnail(of id: UUID) {
        guard capturesThumbnails, let tab = tabs.first(where: { $0.id == id }), !tab.isStartPage,
            let url = tab.page.url, let host = hosts[id]
        else { return }
        pendingSnapshots.removeValue(forKey: id)?.cancel()
        host.takeSnapshot(width: ThumbnailMetrics.width) { [weak self] image in
            self?.storeThumbnail(image, of: id, url: url)
        }
    }

    /// Pictures a tab once its page has settled (after a load, after scrolling stops).
    private func scheduleThumbnail(of id: UUID) {
        guard capturesThumbnails, id == selectedTabID || id == backgroundRenderTab else { return }
        pendingSnapshots[id]?.cancel()
        pendingSnapshots[id] = Task { [weak self] in
            try? await Task.sleep(for: ThumbnailMetrics.settle)
            guard !Task.isCancelled else { return }
            self?.pendingSnapshots[id] = nil
            self?.captureThumbnail(of: id)
        }
    }

    /// Keeps a picture as JPEG (small in memory); a non-private tab's also goes to disk, named
    /// after the page's address, so a relaunch shows it at once.
    private func storeThumbnail(_ image: PlatformImage?, of id: UUID, url: URL) {
        guard let image, let tab = tabs.first(where: { $0.id == id }), tab.page.url == url,
            let jpeg = Self.jpegData(image, quality: ThumbnailMetrics.jpegQuality),
            let compact = PlatformImage(data: jpeg)
        else { return }
        thumbnails[id] = compact
        freshThumbnails.insert(id)
        guard !tab.isPrivate, let files = thumbnailFiles, let name = ThumbnailKey.fileName(for: url) else { return }
        if let old = thumbnailFileOfTab[id], old != name { removeThumbnailFile(old, except: id) }
        files.write(jpeg, as: name)
        thumbnailFileOfTab[id] = name
    }

    /// A tab opened a page pictured in an earlier launch: show that picture until a new one.
    private func restoreThumbnail(of id: UUID, url: URL) {
        freshThumbnails.remove(id)
        guard capturesThumbnails, let tab = tabs.first(where: { $0.id == id }), !tab.isPrivate,
            let name = ThumbnailKey.fileName(for: url), let data = thumbnailFiles?.read(name),
            let image = PlatformImage(data: data)
        else { return }
        thumbnails[id] = image
        thumbnailFileOfTab[id] = name
    }

    /// A closed tab (or one back on the start page) takes its picture and file with it.
    private func dropThumbnail(of id: UUID) {
        pendingSnapshots.removeValue(forKey: id)?.cancel()
        thumbnails[id] = nil
        freshThumbnails.remove(id)
        backgroundAttempts[id] = nil
        if backgroundRenderTab == id { backgroundRenderTab = nil }
        if let name = thumbnailFileOfTab.removeValue(forKey: id) { removeThumbnailFile(name, except: id) }
    }

    /// Removes a thumbnail file unless another open tab shows the same page.
    private func removeThumbnailFile(_ name: String, except id: UUID) {
        let shared = thumbnailFileOfTab.contains { $0.key != id && $0.value == name }
        if !shared { thumbnailFiles?.remove(name) }
    }

    private static func jpegData(_ image: PlatformImage, quality: CGFloat) -> Data? {
        #if os(macOS)
            guard let tiff = image.tiffRepresentation, let bitmap = NSBitmapImageRep(data: tiff) else {
                return nil
            }
            return bitmap.representation(using: .jpeg, properties: [.compressionFactor: quality])
        #else
            return image.jpegData(compressionQuality: quality)
        #endif
    }

    /// Thumbnails were switched on: show the pictures from disk, picture the shown page and
    /// start the background pass.
    private func startThumbnails() {
        for tab in tabs where thumbnails[tab.id] == nil {
            if let url = tab.page.url { restoreThumbnail(of: tab.id, url: url) }
        }
        if let id = selectedTabID { scheduleThumbnail(of: id) }
        scheduleBackgroundThumbnails()
    }

    /// Starts the background pass unless it runs or nothing needs it.
    private func scheduleBackgroundThumbnails() {
        guard capturesThumbnails, backgroundTask == nil, nextBackgroundTab() != nil else { return }
        backgroundTask = Task(priority: .utility) { [weak self] in
            await self?.renderBackgroundThumbnails()
        }
    }

    private func stopBackgroundThumbnails() {
        backgroundTask?.cancel()
        backgroundTask = nil
        backgroundRenderTab = nil
        for task in pendingSnapshots.values { task.cancel() }
        pendingSnapshots = [:]
    }

    /// The next tab without a picture from this launch: the shown set's first, then the rest.
    private func nextBackgroundTab() -> UUID? {
        let ordered = members(of: shownSet) + tabs.filter { $0.tabSet != shownSet }
        return ordered.first { tab in
            tab.id != selectedTabID && !tab.isStartPage && !freshThumbnails.contains(tab.id)
                && backgroundAttempts[tab.id, default: 0] < ThumbnailMetrics.maxAttempts
                // A restored tab with a picture from disk stays unloaded until it is shown.
                && (picturesUnloadedTabs || unloaded[tab.id] == nil || thumbnails[tab.id] == nil)
        }?.id
    }

    /// One tab at a time: its page is drawn behind the shown one until it has loaded and
    /// settled, then pictured.
    private func renderBackgroundThumbnails() async {
        let clock = ContinuousClock()
        while !Task.isCancelled, capturesThumbnails, let id = nextBackgroundTab() {
            backgroundAttempts[id, default: 0] += 1
            let pageHost = self.host(for: id)
            if unloaded[id] != nil {
                loadIfUnloaded(id)
            } else if pageHost.state.url == nil, let url = tabs.first(where: { $0.id == id })?.page.url {
                pageHost.load(url)
            }
            backgroundRenderTab = id
            let deadline = clock.now.advanced(by: ThumbnailMetrics.loadTimeout)
            while !Task.isCancelled, clock.now < deadline, backgroundRenderTab == id,
                tabs.first(where: { $0.id == id })?.page.isLoading == true
            {
                try? await Task.sleep(for: ThumbnailMetrics.poll)
            }
            try? await Task.sleep(for: ThumbnailMetrics.settle)
            guard !Task.isCancelled else { return }
            if backgroundRenderTab == id, id != selectedTabID, let drawn = hosts[id],
                let url = tabs.first(where: { $0.id == id })?.page.url
            {
                let image = await drawn.snapshot(width: ThumbnailMetrics.width)
                storeThumbnail(image, of: id, url: url)
            }
        }
        guard !Task.isCancelled else { return }
        backgroundRenderTab = nil
        backgroundTask = nil
    }

    // MARK: Site icons

    /// A page finished loading: fetch its icon (the ones it declares first) unless it is known.
    private func loadFavicon(of id: UUID, url: URL) {
        let store = FaviconStore.shared
        guard !store.hasIcon(for: url), let host = hosts[id] else { return }
        let isPrivate = tabs.first { $0.id == id }?.isPrivate ?? false
        host.iconLinks { links in
            store.load(for: url, isPrivate: isPrivate, links: links, visited: true)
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
        addressTyped = false
        suggestions = []
        // A new address replaces what a restored tab would have loaded.
        unloaded[id] = nil
        host(for: id).load(url)
        restoreThumbnail(of: id, url: url)
        syncAddress()
        scheduleBackgroundThumbnails()
    }

    /// Opens what the address field holds (an address or a search).
    public func submitAddress() {
        guard let input = AddressInput.parse(addressText),
            let url = input.destination(searchTemplate: searchTemplate)
        else { return }
        if case .search(let query) = input { rememberSearch(query) }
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
        dropThumbnail(of: id)
        demoAudibleTabs.remove(id)
        unloaded[id] = nil
        // The tab keeps its place, pin and mute.
        let old = tabs[index]
        tabs[index] = BrowserTab(
            id: id, page: PageState(isMuted: old.page.isMuted), tabSet: old.tabSet, isPinned: old.isPinned)
        syncAddress()
        sessionChanged()
    }

    /// The field shows the page address while not editing.
    public func syncAddress() {
        addressText = selectedTab?.page.url?.absoluteString ?? ""
    }

    // MARK: Search and library

    public func addressEdited() {
        guard isEditingAddress else { return }
        addressTyped = true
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
        addressTyped = false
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
            readingList = try profile.readingList()
            loadRecentSearches()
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

    // MARK: Reading List

    /// The selected tab shows a web page that can go on the Reading List.
    public var canAddSelectedToReadingList: Bool {
        guard profile != nil, let scheme = selectedTab?.page.url?.scheme?.lowercased() else { return false }
        return scheme == "http" || scheme == "https"
    }

    /// Saves the selected tab's page to the Reading List.
    public func addSelectedToReadingList() {
        guard let page = selectedTab?.page, let url = page.url else { return }
        addToReadingList(url, title: page.title)
    }

    /// Saves a page to the Reading List (a page already on it comes to the top as unread).
    public func addToReadingList(_ url: URL, title: String) {
        guard let profile, let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" else {
            return
        }
        updateReadingList { try profile.addReadingListItem(url: url.absoluteString, title: title) }
    }

    /// Opens a page of the Reading List in the selected tab; it is marked read unless
    /// `marksReadingItemsReadOnOpen` is off.
    public func openReadingItem(_ item: ReadingListItem) {
        if marksReadingItemsReadOnOpen, !item.isRead { setRead(item, true) }
        if let url = URL(string: item.url) { open(url) }
    }

    public func setRead(_ item: ReadingListItem, _ read: Bool) {
        guard let profile else { return }
        updateReadingList { try profile.markReadingRead(id: item.id, read: read) }
    }

    public func removeReadingItem(_ item: ReadingListItem) {
        guard let profile else { return }
        updateReadingList { try profile.removeReadingListItem(id: item.id) }
    }

    /// Removes the pages that were read.
    public func clearReadReadingItems() {
        guard let profile else { return }
        updateReadingList { try profile.clearReadReadingList() }
    }

    /// Runs a change of the Reading List and reads the list again.
    private func updateReadingList<T>(_ change: () throws -> T) {
        guard let profile else { return }
        do {
            _ = try change()
            readingList = try profile.readingList()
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

    // MARK: Session

    /// Something the saved session holds changed.
    private func sessionChanged() {
        onSessionChange?()
    }

    /// Replaces the window's tabs with saved windows' (the first one's selection is shown; the
    /// others' tabs and groups are added to this window, for platforms or settings without a
    /// window per saved window). Restored tabs start unloaded and load when first shown; the
    /// shown one loads at once (from WebKit's saved state when `tabStates` has it: exact
    /// back/forward list and scroll; else its address). `tabIDs`: ids from the last launch by
    /// window and place (`TabStateArchive.ids`), nil for a new id. `replacing` false adds the
    /// saved tabs to the window's and keeps its selection. Nothing happens when the windows hold
    /// no tab.
    public func restoreSession(_ windows: [SessionWindowState], tabIDs: [[UUID?]] = [], replacing: Bool = true) {
        var restoredTabs: [BrowserTab] = []
        var restoredGroups: [TabGroup] = []
        var selected: [TabSet: UUID] = [:]
        var active: UUID?
        var used: Set<UUID> = replacing ? [] : Set(tabs.map(\.id))
        var restoredUnloaded: [UUID: UnloadedTab] = [:]
        var restoredLastViewed: [UUID: Date] = [:]
        let colors = TabGroupColor.allCases
        for (windowIndex, window) in windows.enumerated() {
            var groupIDs: [UInt32: UUID] = [:]
            for saved in window.groups.sorted(by: { $0.position < $1.position }) where groupIDs[saved.id] == nil {
                let group = TabGroup(
                    name: saved.name, color: TabGroupColor(key: saved.color) ?? .blue, icon: saved.icon,
                    isCollapsed: saved.isCollapsed)
                groupIDs[saved.id] = group.id
                restoredGroups.append(group)
            }
            let knownIDs = windowIndex < tabIDs.count ? tabIDs[windowIndex] : []
            for (index, saved) in window.tabs.enumerated() where !saved.isPrivate {
                var set = TabSet.normal
                if let savedGroup = saved.groupID {
                    if let groupID = groupIDs[savedGroup] {
                        set = .group(groupID)
                    } else {
                        // A tab naming a group that was not saved gets an unnamed one (as on
                        // the desktop), never the tabs outside every group.
                        let group = TabGroup(name: "", color: colors[restoredGroups.count % colors.count])
                        groupIDs[savedGroup] = group.id
                        restoredGroups.append(group)
                        set = .group(group.id)
                    }
                }
                var known: UUID? = index < knownIDs.count ? knownIDs[index] : nil
                if let id = known, used.contains(id) { known = nil }
                let tabID = known ?? UUID()
                used.insert(tabID)
                let url = saved.url.isEmpty ? nil : URL(string: saved.url)
                let history = saved.history
                let historyIndex = min(max(saved.historyIndex, 0), max(history.count - 1, 0))
                let page = PageState(
                    url: url, title: url == nil ? "" : saved.title,
                    canGoBack: !history.isEmpty && historyIndex > 0,
                    canGoForward: !history.isEmpty && historyIndex < history.count - 1)
                restoredTabs.append(BrowserTab(id: tabID, page: page, tabSet: set, isPinned: saved.isPinned))
                if let url {
                    restoredUnloaded[tabID] = UnloadedTab(url: url, history: history, historyIndex: historyIndex)
                }
                restoredLastViewed[tabID] = saved.lastViewed
                // Merged windows: the first window's selection of a set wins.
                if saved.isSelectedInSet, selected[set] == nil { selected[set] = tabID }
                if windowIndex == 0, index == window.activeIndex { active = tabID }
            }
        }
        guard !restoredTabs.isEmpty else { return }
        restoredSession = true
        if !replacing {
            let all = tabs + restoredTabs
            tabs = all.filter(\.isPinned) + all.filter { !$0.isPinned }
            groups += restoredGroups
            unloaded.merge(restoredUnloaded) { current, _ in current }
            lastViewed.merge(restoredLastViewed) { current, _ in current }
            for (set, id) in selected where selectedInSet[set] == nil { selectedInSet[set] = id }
            sessionChanged()
            return
        }
        // What the window opened with (the launch's start page) goes.
        for pageHost in hosts.values { pageHost.stopLoading() }
        for tab in tabs { dropThumbnail(of: tab.id) }
        hosts = [:]
        // Pinned tabs first in each set (merged windows add theirs after the first's).
        tabs = restoredTabs.filter(\.isPinned) + restoredTabs.filter { !$0.isPinned }
        groups = restoredGroups
        unloaded = restoredUnloaded
        lastViewed = restoredLastViewed
        selectedInSet = selected
        foldedSets = windows.first?.isUngroupedFolded == true ? [.normal] : []
        selectedTabID = nil
        let target = active ?? selected[.normal] ?? tabs[0].id
        shownSet = tabs.first { $0.id == target }?.tabSet ?? .normal
        setSelection(target)
        syncAddress()
    }

    /// Loads a restored tab that has not loaded yet: WebKit's saved state when there is one
    /// (exact back/forward list and scroll), else its address.
    private func loadIfUnloaded(_ id: UUID) {
        guard let saved = unloaded.removeValue(forKey: id) else { return }
        let pageHost = host(for: id)
        let restored = tabStates?.state(of: id).map { pageHost.restoreArchivedState($0) } ?? false
        if !restored { pageHost.load(saved.url) }
        restoreThumbnail(of: id, url: saved.url)
    }

    /// Whether a tab is restored and has not loaded yet.
    public func isUnloaded(_ id: UUID) -> Bool {
        unloaded[id] != nil
    }

    /// The window as the core saves it: every tab but the private ones (the tabs outside every
    /// group first, then each group's, as on the desktop), the groups, the selection.
    public func sessionSnapshot() -> WindowSessionSnapshot {
        var saved: [SessionTabState] = []
        var ids: [UUID] = []
        var savedGroups: [SessionGroupState] = []
        var activeIndex: Int?
        var sets: [(set: TabSet, number: UInt32?)] = [(.normal, nil)]
        for (index, group) in groups.enumerated() {
            let number = UInt32(index + 1)
            sets.append((.group(group.id), number))
            savedGroups.append(
                SessionGroupState(
                    id: number, name: group.name, color: group.color.key, position: Int64(index), icon: group.icon,
                    isCollapsed: group.isCollapsed))
        }
        for (set, groupNumber) in sets {
            let inSet = members(of: set)
            let remembered = selectedInSet[set].flatMap { id in inSet.first { $0.id == id } }
            let selected = (remembered ?? inSet.first)?.id
            for tab in inSet {
                if tab.id == selectedTabID { activeIndex = saved.count }
                var entry = SessionTabState(
                    url: tab.page.url?.absoluteString ?? "", title: tab.page.url == nil ? "" : tab.page.title,
                    lastViewed: lastViewed[tab.id] ?? Date(), groupID: groupNumber, isPinned: tab.isPinned,
                    isSelectedInSet: tab.id == selected)
                if let pending = unloaded[tab.id] {
                    entry.history = pending.history
                    entry.historyIndex = pending.historyIndex
                } else if let history = hosts[tab.id]?.navigationHistory() {
                    entry.history = history.entries
                    entry.historyIndex = history.index
                }
                saved.append(entry)
                ids.append(tab.id)
            }
        }
        // A private tab is shown: the selection of the tabs outside every group is saved.
        let fallback = saved.firstIndex { $0.groupID == nil && $0.isSelectedInSet } ?? 0
        let window = SessionWindowState(
            tabs: saved, activeIndex: activeIndex ?? fallback, groups: savedGroups,
            isUngroupedFolded: foldedSets.contains(.normal))
        return WindowSessionSnapshot(window: window, tabIDs: ids)
    }

    /// WebKit's state of every loaded tab that is not private, by tab (for `TabStateArchive`).
    public func archivedTabStates() -> [UUID: Data] {
        var states: [UUID: Data] = [:]
        for tab in tabs where !tab.isPrivate && !tab.isStartPage && unloaded[tab.id] == nil {
            if let data = hosts[tab.id]?.archivedState() { states[tab.id] = data }
        }
        return states
    }
}

/// What `BrowserModel.sessionSnapshot()` gives `SessionKeeper`: the window as the core saves it
/// and the ids of its tabs in the same order (WebKit's per-tab state is keyed by them).
public struct WindowSessionSnapshot: Sendable {
    public var window: SessionWindowState
    public var tabIDs: [UUID]
}
