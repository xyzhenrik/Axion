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
    /// The tab's history began on the start page: its first page was opened from there (a tile,
    /// the address field), so Back from that page returns to the start page.
    public var startsAtHome: Bool
    /// The start page is shown over the tab's loaded page (after Back from its first page);
    /// Forward shows the page again.
    public var showsHome: Bool

    public init(
        id: UUID = UUID(), page: PageState = PageState(), tabSet: TabSet = .normal, isPinned: Bool = false,
        startsAtHome: Bool = false, showsHome: Bool = false
    ) {
        self.id = id
        self.page = page
        self.tabSet = tabSet
        self.isPinned = isPinned
        self.startsAtHome = startsAtHome
        self.showsHome = showsHome
    }

    /// The start page is what the tab shows: it has no page, or the page waits behind it.
    public var isStartPage: Bool { page.url == nil || showsHome }
    /// Private tabs leave no history.
    public var isPrivate: Bool { tabSet == .privateTabs }
    /// Private tabs cannot be pinned (as on the desktop).
    public var canPin: Bool { !isPrivate }
    /// The speaker shows while the page plays audio or the tab is muted (the desktop's rule).
    public var showsSpeaker: Bool { page.isPlayingAudio || page.isMuted }

    public func displayTitle(_ t: Localizer) -> String {
        if showsHome { return t("Start Page") }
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
    public private(set) var tabs: [BrowserTab] = [] {
        didSet { syncSelectedTab() }
    }
    public var selectedTabID: UUID? = nil {
        didSet { syncSelectedTab() }
    }
    /// The selected tab, kept apart from `tabs`: the chrome (address field, bar buttons, the page
    /// view) reads only this, so a change of another tab (a background tab loading, its Shields
    /// counter, its media) does not redraw it. Updated on every change of `tabs` or the selection,
    /// and only written when the selected tab itself changed.
    public private(set) var selectedTab: BrowserTab? = nil

    private func syncSelectedTab() {
        let next = selectedTabID.flatMap { id in tabs.first { $0.id == id } }
        if next != selectedTab { selectedTab = next }
    }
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
    /// What the current search engine suggests for the typed text (`SearchSuggester`); empty in a
    /// private tab and while `address.search_suggestions` is off.
    public internal(set) var engineSuggestions: [String] = []
    /// The entry the inline completion was taken from: the Top Hit of the suggestion list.
    public internal(set) var inlineSource: SearchResult?
    /// Asks the search engine for suggestions (debounced, one request at a time). Tests give it a
    /// fake fetcher; a model with test hosts is offline by default.
    @ObservationIgnored public let suggester: SearchSuggester
    /// The user typed into the field since it got focus (the page's own address, shown while the
    /// field merely has focus, is not a query).
    public internal(set) var addressTyped = false {
        didSet {
            // A new editing session starts without the last one's completion and text.
            if !addressTyped {
                lastTypedText = ""
                completedFrom = nil
                inlineCompletion = nil
                inlineSource = nil
            }
        }
    }
    /// What the user had typed when the last edit offered an inline completion (the field
    /// itself then holds the completed address); nil without one. The suggestion list is for
    /// this text, not for the completed one.
    public internal(set) var completedFrom: String?
    /// The whole address the last typed edit can be completed to (`AddressField` puts it into
    /// the field with its added part selected); nil when nothing completes the text.
    public internal(set) var inlineCompletion: String?
    /// What the field held after the last edit, without any completion applied.
    public private(set) var lastTypedText = ""
    /// Counts "Add to Playlist" successes (the field's checkmark animates on a change).
    public internal(set) var playlistAddCount = 0
    /// What was searched for ("Recent Searches"), newest first (empty when switched off).
    public internal(set) var recentSearches: [String] = []
    /// The address field's settings (`address.*`, `layout.phone_bar_style`).
    public var addressBar = AddressBarOptions()
    public internal(set) var bookmarks: [Bookmark] = []
    /// Every bookmark folder as a path ("Dev / Rust"), parents included (`bookmarkTree`).
    public internal(set) var bookmarkFolders: [String] = []
    /// The History panel's list: one entry per page and day, newest first, filtered by
    /// `historyQuery` (`loadHistory(query:)`).
    public internal(set) var historyEntries: [HistoryItem] = []
    public internal(set) var historyQuery = ""
    /// The Add Bookmark sheet (Command-D, the toolbar button), nil while it is closed.
    public var addBookmarkDraft: AddBookmarkDraft? = nil
    public internal(set) var history: [HistoryItem] = [] {
        // A visit's background refresh that started before this list was read is dropped.
        didSet { historyGeneration += 1 }
    }
    /// The download list (running, paused and ended downloads), newest first.
    public var downloads: [DownloadItem] { downloadsController.items }
    /// The Playlist's videos.
    public internal(set) var playlist: [PlaylistItem] = [] {
        didSet { syncPlaylistQueue() }
    }
    /// Plays the Playlist's media files in the system's player (`BrowserModel+Playlist.swift`).
    public let playlistPlayer = PlaylistPlayer()
    /// Downloads Playlist videos for offline use (`BrowserModel+PlaylistDownloads.swift`).
    @ObservationIgnored public private(set) lazy var playlistDownloads: PlaylistDownloadsController =
        makePlaylistDownloads()
    /// What plays after what (Play All, Next, Previous, Shuffle, Repeat).
    public internal(set) var playlistQueue = PlaylistQueue()
    /// The tab that plays a Playlist item in the page's own player, if any.
    public internal(set) var playlistPageTrack: PlaylistPageTrack?
    /// The `[playlist]` settings playback follows.
    public var playlistPolicy = PlaylistPolicy() {
        didSet { playlistPlayer.policy = playlistPolicy }
    }
    /// The Playlist panel is open (a sheet: it shows the player itself, see `playlistPlayer(_:inPanel:)`).
    public var playlistPanelOpen = false
    /// The cookies of the account's web views for the player (nil: the normal store's).
    @ObservationIgnored public var playlistCookieProvider: (@MainActor () async -> [HTTPCookie])?
    @ObservationIgnored var playlistLoadTask: Task<Void, Never>?
    /// The thumbnail downloads of new items, by item id (`BrowserModel+PlaylistThumbnails.swift`).
    @ObservationIgnored var playlistThumbnailTasks: [Int64: Task<Void, Never>] = [:]
    /// Downloads a picture (address, the page as referer, the site's cookies); nil: the default
    /// (URLSession). Replaced in tests.
    @ObservationIgnored public var playlistImageFetcher: (@MainActor (URL, URL?, [HTTPCookie]) async -> Data?)?
    /// Called when moving rows made the Playlist's order a hand-made one (the desktop switches
    /// `playlist.sort` to Custom Order then); the app saves the setting.
    @ObservationIgnored public var onPlaylistBecameManual: (() -> Void)?
    /// The Reading List, newest first.
    public private(set) var readingList: [ReadingListItem] = []
    /// A Quick Access panel the sidebar shows once it appears (`--quick-access` on the Mac);
    /// the sidebar takes it (sets it to nil) when it opens the panel.
    public var requestedPanel: QuickAccessPanel? = nil
    /// The Mac's tab overview (the grid of the window's tabs) covers the window. The iPhone and
    /// iPad keep their own presenter (`OverviewPresenter`) and never set this.
    public var showsTabOverview = false
    /// The Mac's overview: open, or leaving with what it showed frozen (the page grows back out
    /// of the chosen card meanwhile).
    public internal(set) var overviewPhase = MacOverviewPhase()
    /// The overview's Search Tabs text.
    public var overviewQuery = ""
    /// The Mac's "Import from Another Browser" sheet is open (File menu); nil `importer` hides it.
    public var showsImportSheet = false
    /// The importer the Mac's File menu and Settings share (nil: importing is not offered).
    @ObservationIgnored public var importer: BrowserImporter? = nil
    /// A Settings link was tapped (`openSettings(pane:key:)`); the window opens Settings at it
    /// and sets this to nil.
    public var requestedSettings: SettingsDestination? = nil
    /// The private tabs' lock (`privacy.lock_private_with_device`): Face ID, Touch ID or the
    /// passcode before private tabs are shown.
    public let privateLock: PrivateLock
    /// The password vault (Quick Access › Passwords): one per profile, shared by the windows.
    public var vault: VaultStore? = nil
    /// Saved logins in web pages (AutoFill): the app makes it with the vault; tabs created
    /// afterwards report their sign-in forms to it.
    public var autofill: AutofillController? = nil
    /// The last error from the core, shown in the window (nil when everything worked).
    public var errorMessage: String? = nil
    /// The page view animates the next switch between the start page and the tab's page
    /// (Back, Forward, the edge swipe); it clears this when it has.
    public var homeSwitchAnimated = false
    /// How far (points) the finger has pulled the page to the right in the edge swipe back to
    /// the start page; 0 when no swipe is under way.
    public var homeSwipeOffset: CGFloat = 0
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
    /// The colour at the bottom edge of each tab's page (iPhone): the surface behind the bottom
    /// bar continues it. A tab has none until its page was sampled.
    public private(set) var bottomEdgeColors: [UUID: EdgeRGB] = [:]
    /// The colour at each page's top edge (the iPhone's strip behind the status bar).
    public private(set) var topEdgeColors: [UUID: EdgeRGB] = [:]
    /// The scroll rule behind `barsMinimized` (`layout.phone_bar_*`).
    @ObservationIgnored private var scrollTracker = BarScrollTracker()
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
    @ObservationIgnored public private(set) lazy var startPage = StartPageStore(profile: profile, shields: shields)
    /// The Mac toolbar's layout (`[toolbar]` of `config.toml`, the desktop's keys) and its edit
    /// mode.
    @ObservationIgnored public private(set) lazy var toolbar = ToolbarModel(profile: profile)
    /// The sidebar's Quick Access rows and their edit mode.
    @ObservationIgnored public private(set) lazy var sidebar = SidebarModel(profile: profile)
    /// The page tools of this window (zoom, Find on Page, print, screenshot, Reader view, the
    /// web inspector).
    @ObservationIgnored public private(set) lazy var tools = PageToolsModel(browser: self, profile: profile)
    /// Page translation of this window (the system's Translation framework, on this device).
    @ObservationIgnored public private(set) lazy var translation = PageTranslationController(
        settings: profile.flatMap { try? AxionSettings(configDirectory: $0.configDirectory) },
        sites: profile,
        selection: { [weak self] in self?.translationSelection ?? TranslationSelection() },
        interfaceLanguage: { WebKitPageHost.localizer.language })
    /// Shields of the profile (the same for every window of it): content blocker lists per site
    /// level, the page counters, the lifetime numbers.
    @ObservationIgnored public let shields: ShieldsController
    /// The profile's downloads (the same for every window of it): the list with progress, and
    /// what pause, resume, cancel and retry do.
    @ObservationIgnored public let downloadsController: DownloadsController
    /// The settings the web views follow and every site's own choices (Website Settings).
    @ObservationIgnored public let appleSettings: AppleSettingsController
    /// A window a page asked for that was blocked (the notice offers to open it).
    public var blockedPopup: BlockedPopup? = nil
    /// The Website Settings sheet is open (the Mac's View menu, the iPhone's More sheet).
    public var showsWebsiteSettings = false
    /// The search URL (`general.search_url`; `{}` is the query).
    public var searchTemplate: String
    @ObservationIgnored private var hosts: [UUID: any PageHost] = [:]
    private let makeHost: @MainActor () -> any PageHost
    /// Makes the host of a private tab (its own non-persistent website data).
    private let makePrivateHost: @MainActor () -> any PageHost
    /// The web views' data stores: one persistent store per account for normal tabs, one
    /// non-persistent store per private session (see `WebsiteDataManager`).
    public let websiteData: WebsiteDataManager

    /// Pictures of the tabs' pages for the tab overview, by tab (JPEG-backed images, so they
    /// stay small in memory). Only while `capturesThumbnails` is on. One observed slot per tab
    /// (`ImageSlot`): a new picture redraws its own card, not the whole grid.
    @ObservationIgnored private var thumbnailSlots: [UUID: ImageSlot] = [:]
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
    /// When each pending picture is due (scrolling moves it; one waiter per tab looks again).
    @ObservationIgnored private var snapshotDeadlines: [UUID: SettleDeadline] = [:]
    @ObservationIgnored private var backgroundTask: Task<Void, Never>?
    /// How often the background pass tried a tab (a page that never draws is given up on).
    @ObservationIgnored private var backgroundAttempts: [UUID: Int] = [:]

    /// `profile` is nil when it could not be opened (`errorMessage` says why). `makeHost` /
    /// `makePrivateHost` replace the WebKit hosts (tests); without `makePrivateHost`, private
    /// tabs use `makeHost` too.
    public init(
        profile: AxionProfile?, searchTemplate: String = AddressInput.defaultSearchTemplate,
        makeHost: (@MainActor () -> any PageHost)? = nil,
        makePrivateHost: (@MainActor () -> any PageHost)? = nil,
        privateLockAuthenticator: any DeviceAuthenticator = LocalDeviceAuthenticator()
    ) {
        self.profile = profile
        self.searchTemplate = searchTemplate
        // Only the real page hosts go online for suggestions (tests bring their own hosts).
        suggester = SearchSuggester(
            fetcher: makeHost == nil ? URLSessionSuggestionFetcher() : OfflineSuggestionFetcher(),
            sleep: SearchSuggester.realSleep)
        let shields = ShieldsController.controller(for: profile)
        self.shields = shields
        let downloads = DownloadsController.controller(for: profile)
        downloadsController = downloads
        let appearance = AppleSettingsController.controller(for: profile)
        appleSettings = appearance
        privateLock = PrivateLock(
            settings: { [weak appearance] in
                let settings = appearance?.settings
                return PrivateLockSettings(
                    enabled: settings?.locksPrivateTabs ?? false, afterMinutes: settings?.lockPrivateAfterMinutes ?? 0)
            },
            authenticator: privateLockAuthenticator)
        let data = WebsiteDataManager(profileDirectory: profile?.profileDirectory)
        websiteData = data
        let normalFactory: @MainActor () -> any PageHost =
            makeHost ?? {
                WebKitPageHost(
                    dataStore: data.normalStore, shields: shields, downloads: downloads, appearance: appearance)
            }
        let privateFactory: @MainActor () -> any PageHost =
            makePrivateHost ?? makeHost ?? {
                WebKitPageHost(
                    dataStore: data.privateSessionStore, shields: shields, downloads: downloads,
                    appearance: appearance)
            }
        self.makeHost = normalFactory
        self.makePrivateHost = privateFactory
        downloads.onShowDownloads = { [weak self] in self?.requestedPanel = .downloads }
        downloads.onError = { [weak self] message in self?.errorMessage = message }
        thumbnailFiles?.prune()
        // Only the real page hosts use Shields (tests bring their own hosts and stay offline).
        if makeHost == nil { shields.start() }
        wirePlaylistPlayer()
        startPlaylistDownloads()
        newTab()
        reloadLibrary()
    }

    // MARK: Tabs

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
            open(url, fromStartPage: false)
        } else {
            syncAddress()
        }
    }

    /// Selects a tab; one of another set shows that set.
    public func select(_ id: UUID) {
        guard let tab = tabs.first(where: { $0.id == id }) else { return }
        if tab.tabSet == .privateTabs, shownSet != .privateTabs { privateLock.enterPrivateSet() }
        shownSet = tab.tabSet
        setSelection(id)
        syncAddress()
    }

    private func setSelection(_ id: UUID) {
        if selectedTabID != id {
            resetBarScroll()
            homeSwitchAnimated = false
            homeSwipeOffset = 0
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
        if set == .privateTabs, shownSet != .privateTabs { privateLock.enterPrivateSet() }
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
        if shownSet != .privateTabs { privateLock.enterPrivateSet() }
        shownSet = .privateTabs
        newTab()
    }

    /// A link of a page's context menu in a new tab of the same set: shown, or loading in the
    /// background (the tab that asked stays selected).
    private func openLink(_ url: URL, from id: UUID, background: Bool) {
        guard let openerTab = tabs.first(where: { $0.id == id }) else { return }
        let tab = BrowserTab(tabSet: openerTab.tabSet)
        tabs.append(tab)
        if background {
            guard let index = tabs.firstIndex(where: { $0.id == tab.id }) else { return }
            tabs[index].page.url = url
            host(for: tab.id).load(url)
            sessionChanged()
        } else {
            setSelection(tab.id)
            open(url, fromStartPage: false)
        }
    }

    /// Stops a tab's host and drops it (open dialogs are answered first).
    private func discardHost(of id: UUID) {
        guard let host = hosts[id] else { return }
        host.stopLoading()
        (host as? any PageUIHost)?.tearDown()
        hosts[id] = nil
        bottomEdgeColors[id] = nil
        topEdgeColors[id] = nil
        if host is any PageToolsHost { tools.forget(tab: id) }
        if host is any PageTranslationHost { translation.forget(tab: id) }
    }

    public func close(_ id: UUID) {
        guard let index = tabs.firstIndex(where: { $0.id == id }) else { return }
        // A Playlist video playing in this tab keeps the position it had.
        savePlaylistPositionBeforeClosing(id)
        let set = tabs[index].tabSet
        if set != .privateTabs, let url = tabs[index].page.url { closedTabs.append(url) }
        discardHost(of: id)
        autofill?.forget(tab: id.uuidString)
        dropThumbnail(of: id)
        wallpaperSeeds.forget(id)
        demoAudibleTabs.remove(id)
        unloaded[id] = nil
        lastViewed[id] = nil
        tabs.remove(at: index)
        sessionChanged()
        if selectedInSet[set] == id { selectedInSet[set] = nil }
        // The last private tab ends the private session: its cookies and storage go with it.
        if set == .privateTabs, !tabs.contains(where: { $0.isPrivate }) { websiteData.resetPrivateSession() }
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

    /// The iPad's toolbar field was tapped (or "Open Location" asked for it): editing starts and
    /// the address panel opens with the shown page's address in its field.
    public func beginAddressEditing() {
        guard !isEditingAddress else { return }
        syncAddress()
        isEditingAddress = true
    }

    // MARK: Tab menu actions

    /// What the context menu of the tab `id` offers (`TabMenuPlan`).
    public func tabMenuPlan(for id: UUID) -> TabMenuPlan? {
        guard let tab = tabs.first(where: { $0.id == id }) else { return nil }
        return TabMenuPlan.make(tab: tab, tabs: tabs, groups: groups, hasProfile: profile != nil)
    }

    /// Duplicate: a new tab right after `id`'s, in its set, loading the same address.
    public func duplicateTab(_ id: UUID) {
        guard let index = tabs.firstIndex(where: { $0.id == id }), let url = tabs[index].page.url else { return }
        var copy = BrowserTab(tabSet: tabs[index].tabSet)
        copy.page.isMuted = tabs[index].page.isMuted
        tabs.insert(copy, at: index + 1)
        setSelection(copy.id)
        open(url, fromStartPage: false)
    }

    /// Close Other Tabs: every unpinned tab of `id`'s set but `id`; `id` ends selected.
    public func closeOtherTabs(_ id: UUID) {
        for other in TabMenuPlan.others(of: id, in: tabs) { close(other) }
        if tabs.contains(where: { $0.id == id }) { select(id) }
    }

    /// Close Tabs to the Right: the unpinned tabs of `id`'s set after it.
    public func closeTabsToTheRight(_ id: UUID) {
        for other in TabMenuPlan.right(of: id, in: tabs) { close(other) }
        if tabs.contains(where: { $0.id == id }) { select(id) }
    }

    /// Moves a tab into a group (nil: out of its group, back to the ungrouped tabs). Private and
    /// pinned tabs stay where they are (as on the desktop). A group left empty goes away.
    public func moveTab(_ id: UUID, toGroup groupID: UUID?) {
        guard let index = tabs.firstIndex(where: { $0.id == id }), tabs[index].canPin, !tabs[index].isPinned else {
            return
        }
        let target: TabSet
        if let groupID {
            guard groups.contains(where: { $0.id == groupID }) else { return }
            target = .group(groupID)
        } else {
            target = .normal
        }
        let source = tabs[index].tabSet
        guard source != target else { return }
        let wasSelected = selectedTabID == id
        tabs[index].tabSet = target
        if selectedInSet[source] == id { selectedInSet[source] = nil }
        dropEmptyGroup(source)
        if wasSelected {
            select(id)
        } else if shownSet == source, members(of: source).isEmpty {
            show(.normal)
        }
        sessionChanged()
    }

    /// Add to New Group: a group (coloured in turn, named "Untitled Group" in the UI until
    /// renamed) that holds the tab.
    public func moveTabToNewGroup(_ id: UUID, name: String = "") {
        guard let tab = tabs.first(where: { $0.id == id }), tab.canPin, !tab.isPinned else { return }
        let colors = TabGroupColor.allCases
        let group = TabGroup(
            name: name.trimmingCharacters(in: .whitespaces), color: colors[groups.count % colors.count])
        groups.append(group)
        moveTab(id, toGroup: group.id)
        // The new group is shown, with the tab selected in it.
        select(id)
    }

    /// Renames a group (an empty name shows as "Untitled Group").
    public func renameGroup(_ id: UUID, to name: String) {
        guard let index = groups.firstIndex(where: { $0.id == id }) else { return }
        groups[index].name = name.trimmingCharacters(in: .whitespaces)
        sessionChanged()
    }

    public func setGroupColor(_ id: UUID, _ color: TabGroupColor) {
        guard let index = groups.firstIndex(where: { $0.id == id }), groups[index].color != color else { return }
        groups[index].color = color
        sessionChanged()
    }

    /// Ungroup Tabs: the group goes away, its tabs become ungrouped ones.
    public func ungroup(_ id: UUID) {
        let set = TabSet.group(id)
        guard groups.contains(where: { $0.id == id }) else { return }
        for index in tabs.indices where tabs[index].tabSet == set { tabs[index].tabSet = .normal }
        selectedInSet[set] = nil
        dropEmptyGroup(set)
        if shownSet == set {
            shownSet = .normal
            if let selected = selectedTabID { select(selected) }
        }
        sessionChanged()
    }

    /// Close Group: closes every tab of the group (the group goes with its last tab).
    public func closeGroup(_ id: UUID) {
        for tab in members(of: .group(id)) { close(tab.id) }
        // A group of no tabs (it should not exist) still goes.
        dropEmptyGroup(.group(id))
    }

    /// Removes the group of `set` when no tab is left in it.
    private func dropEmptyGroup(_ set: TabSet) {
        guard case .group(let groupID) = set, !tabs.contains(where: { $0.tabSet == set }) else { return }
        groups.removeAll { $0.id == groupID }
        foldedSets.remove(set)
    }

    /// A new private tab loading `url`, shown.
    public func newPrivateTab(url: URL) {
        newPrivateTab()
        open(url, fromStartPage: false)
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

    /// The host of tab `id` when it has one (nothing is created).
    func existingHost(for id: UUID) -> (any PageHost)? {
        hosts[id]
    }

    func host(for id: UUID) -> any PageHost {
        if let existing = hosts[id] { return existing }
        let isPrivateTab = tabs.first(where: { $0.id == id })?.isPrivate == true
        let created = isPrivateTab ? makePrivateHost() : makeHost()
        if let web = created as? WebKitPageHost, let autofill {
            web.autofillTab = id.uuidString
            web.autofill = autofill
        }
        if tabs.first(where: { $0.id == id })?.page.isMuted == true { created.setMuted(true) }
        if let toolsHost = created as? any PageToolsHost { tools.attach(toolsHost, tab: id) }
        if let translatable = created as? any PageTranslationHost { translation.attach(translatable, tab: id) }
        if let web = created as? WebKitPageHost {
            web.onAddVideoToPlaylist = { [weak self] src in self?.addVideoToPlaylist(src, from: id) }
            web.videoReportInterval = playlistPolicy.positionSaveSeconds
            web.reportsVideo = playlistPageTrack?.tab == id
            web.onVideoReport = { [weak self] report in self?.handlePageVideo(report, in: id) }
        }
        if let ui = created as? any PageUIHost {
            ui.onCloseRequest = { [weak self] in self?.close(id) }
            ui.onOpenInNewTab = { [weak self] url, background in
                self?.openLink(url, from: id, background: background)
            }
        }
        created.onChange = { [weak self] state, finished in
            self?.pageChanged(id, state: state, finished: finished)
        }
        created.onScroll = { [weak self] offset in
            guard let self, self.selectedTabID == id else { return }
            self.pageScrolled(to: offset)
            // Pictured again once the scrolling has stopped.
            self.scheduleThumbnail(of: id)
        }
        if let edge = created as? any PageEdgeHost {
            edge.edgeSampleInterval = addressBar.barScroll.surfaceSampleInterval
            edge.onBottomEdgeColor = { [weak self] color in self?.setBottomEdgeColor(color, of: id) }
            edge.onTopEdgeColor = { [weak self] color in self?.setTopEdgeColor(color, of: id) }
            edge.onViewportResize = { [weak self] offset in
                // The page's area grew or shrank (the bar minimized): its offset moved by itself.
                guard let self, self.selectedTabID == id else { return }
                self.scrollTracker.rebase(offset: offset)
            }
        }
        if let opening = created as? any WindowOpeningHost {
            opening.onOpenWindow = { [weak self] url, opener in
                self?.pageOpenedWindow(url, from: id, opener: opener)
            }
            opening.onBlockedPopup = { [weak self] url, opener in
                self?.pageBlockedPopup(url, opener: opener)
            }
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
        // Every write to `tabs` redraws what reads it (the tab overview's grid, the sidebar):
        // an unchanged state is not written.
        if before != page { tabs[index].page = page }
        // Another address, or a page that starts loading: the bar expands.
        if id == selectedTabID, before.url != page.url || (!before.isLoading && page.isLoading) {
            resetBarScroll()
        }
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
            recordVisit(url, title: state.title, in: profile)
        }
    }

    /// Orders the history refreshes: only the newest one's list is kept.
    @ObservationIgnored private var historyGeneration = 0

    /// Writes a visit and reads the recent history again off the main thread (two database
    /// calls through the core on every finished page load, which used to run on the main thread
    /// while the page and the bar were animating). The list is replaced only when it changed.
    private func recordVisit(_ url: URL, title: String, in profile: AxionProfile) {
        historyGeneration += 1
        let generation = historyGeneration
        let address = url.absoluteString
        Task.detached(priority: .utility) { [weak self] in
            let result: Result<[HistoryItem], Error> = Result {
                try profile.recordVisit(url: address, title: title)
                return try profile.recentHistory(limit: 50)
            }
            await self?.historyRead(result, generation: generation)
        }
    }

    private func historyRead(_ result: Result<[HistoryItem], Error>, generation: Int) {
        switch result {
        case .success(let items):
            guard generation == historyGeneration, items != history else { return }
            history = items
        case .failure(let error):
            errorMessage = error.localizedDescription
        }
    }

    // MARK: Thumbnails

    private enum ThumbnailMetrics {
        /// A thumbnail's width in points (about twice a phone's card, so wider cards stay sharp).
        static let width: CGFloat = 240
        /// After a load ends or scrolling stops, the page settles this long before its picture.
        static let settleSeconds: TimeInterval = 1.5
        static let settle: Duration = .seconds(settleSeconds)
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
        thumbnailSlot(id).image
    }

    /// The tab's slot, made on first use (from a view's body too: the dictionary is not observed).
    private func thumbnailSlot(_ id: UUID) -> ImageSlot {
        if let slot = thumbnailSlots[id] { return slot }
        let slot = ImageSlot()
        thumbnailSlots[id] = slot
        return slot
    }

    /// Stops a pending "picture this tab in a moment".
    private func cancelPendingSnapshot(of id: UUID) {
        pendingSnapshots.removeValue(forKey: id)?.cancel()
        snapshotDeadlines[id] = nil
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

    /// The number the tab's start page picks its landscape wallpaper with: the same for as long
    /// as the tab exists (see `WallpaperSeeds`), so the start page appearing again, its card in
    /// the overview and the zoom's picture all show the same wallpaper.
    public func wallpaperSeed(of tab: UUID?) -> Int {
        guard let tab else { return 0 }
        return wallpaperSeeds.seed(for: tab) { Int.random(in: 0..<10_000) }
    }

    @ObservationIgnored private var wallpaperSeeds = WallpaperSeeds()

    /// A sharp picture of the whole visible page (its aspect kept), `width` points wide, for the
    /// overview's zoom into the tab's card (nil: the start page, or a page that is not drawn).
    public func captureHero(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) {
        guard let id = selectedTabID, let tab = selectedTab, !tab.isStartPage, let host = hosts[id] else {
            completion(nil)
            return
        }
        host.takeVisibleSnapshot(width: width, completion: completion)
    }

    #if os(iOS)
        /// Where the shown page's view is in the window (nil: no page view is on screen).
        public func pageFrameInWindow() -> CGRect? {
            guard let id = selectedTabID, let view = hosts[id]?.view, view.window != nil else { return nil }
            return view.convert(view.bounds, to: nil)
        }
    #endif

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
        cancelPendingSnapshot(of: id)
        host.takeSnapshot(width: ThumbnailMetrics.width) { [weak self] image in
            self?.storeThumbnail(image, of: id, url: url)
        }
    }

    /// Pictures a tab once its page has settled (after a load, after scrolling stops). Called
    /// for every scrolled offset: that only moves the deadline; one waiter per tab sleeps until
    /// it (no task is cancelled and started again 60 to 120 times a second).
    private func scheduleThumbnail(of id: UUID) {
        guard capturesThumbnails, id == selectedTabID || id == backgroundRenderTab else { return }
        var deadline = snapshotDeadlines[id] ?? SettleDeadline(delay: ThumbnailMetrics.settleSeconds)
        let start = deadline.poke(now: Coalescing.now()) || pendingSnapshots[id] == nil
        snapshotDeadlines[id] = deadline
        guard start else { return }
        pendingSnapshots[id]?.cancel()
        pendingSnapshots[id] = Task { [weak self] in
            while true {
                guard let left = self?.snapshotDeadlines[id]?.remaining(now: Coalescing.now()), left > 0 else {
                    break
                }
                try? await Task.sleep(for: .seconds(left))
                guard !Task.isCancelled else { return }
            }
            guard !Task.isCancelled, let self else { return }
            self.pendingSnapshots[id] = nil
            self.snapshotDeadlines[id] = nil
            self.captureThumbnail(of: id)
        }
    }

    /// Keeps a picture as JPEG (small in memory); a non-private tab's also goes to disk, named
    /// after the page's address, so a relaunch shows it at once.
    private func storeThumbnail(_ image: PlatformImage?, of id: UUID, url: URL) {
        guard let image, let tab = tabs.first(where: { $0.id == id }), tab.page.url == url else { return }
        let isPrivate = tab.isPrivate
        // The JPEG round trip runs off the main thread: it used to run while the tab overview
        // zoomed open and made that animation drop frames.
        Task.detached(priority: .utility) { [weak self] in
            guard let jpeg = Self.jpegData(image, quality: ThumbnailMetrics.jpegQuality),
                let compact = PlatformImage(data: jpeg)
            else { return }
            await self?.publishThumbnail(compact, jpeg: jpeg, of: id, url: url, isPrivate: isPrivate)
        }
    }

    /// The main-thread end of `storeThumbnail`: keeps the encoded picture and writes its file.
    private func publishThumbnail(_ compact: PlatformImage, jpeg: Data, of id: UUID, url: URL, isPrivate: Bool) {
        guard let tab = tabs.first(where: { $0.id == id }), tab.page.url == url else { return }
        thumbnailSlot(id).image = compact
        freshThumbnails.insert(id)
        guard !isPrivate, let files = thumbnailFiles, let name = ThumbnailKey.fileName(for: url) else { return }
        if let old = thumbnailFileOfTab[id], old != name { removeThumbnailFile(old, except: id) }
        // The file is written off the main thread (this often runs while the overview animates).
        Task.detached(priority: .utility) { files.write(jpeg, as: name) }
        thumbnailFileOfTab[id] = name
    }

    /// A tab opened a page pictured in an earlier launch: show that picture until a new one.
    private func restoreThumbnail(of id: UUID, url: URL) {
        freshThumbnails.remove(id)
        guard capturesThumbnails, let tab = tabs.first(where: { $0.id == id }), !tab.isPrivate,
            let name = ThumbnailKey.fileName(for: url), let data = thumbnailFiles?.read(name),
            let image = PlatformImage(data: data)
        else { return }
        thumbnailSlot(id).image = image
        thumbnailFileOfTab[id] = name
    }

    /// A closed tab (or one back on the start page) takes its picture and file with it.
    private func dropThumbnail(of id: UUID) {
        cancelPendingSnapshot(of: id)
        if let slot = thumbnailSlots.removeValue(forKey: id), slot.image != nil { slot.image = nil }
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

    private nonisolated static func jpegData(_ image: PlatformImage, quality: CGFloat) -> Data? {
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
        for tab in tabs where thumbnailSlots[tab.id]?.image == nil {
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
        snapshotDeadlines = [:]
    }

    /// The next tab without a picture from this launch: the shown set's first, then the rest.
    private func nextBackgroundTab() -> UUID? {
        let ordered = members(of: shownSet) + tabs.filter { $0.tabSet != shownSet }
        return ordered.first { tab in
            tab.id != selectedTabID && !tab.isStartPage && !freshThumbnails.contains(tab.id)
                && backgroundAttempts[tab.id, default: 0] < ThumbnailMetrics.maxAttempts
                // A restored tab with a picture from disk stays unloaded until it is shown.
                && (picturesUnloadedTabs || unloaded[tab.id] == nil || thumbnailSlots[tab.id]?.image == nil)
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

    /// A page's bottom edge was sampled (nil: nothing known any more).
    func setBottomEdgeColor(_ color: EdgeRGB?, of id: UUID) {
        guard bottomEdgeColors[id] != color else { return }
        bottomEdgeColors[id] = color
    }

    /// A page's top edge was sampled (nil: nothing known any more).
    func setTopEdgeColor(_ color: EdgeRGB?, of id: UUID) {
        guard topEdgeColors[id] != color else { return }
        topEdgeColors[id] = color
    }

    /// What the strip behind the iPhone's status bar is made of for the shown tab: the page's
    /// top colour, nothing on the start page (the wallpaper continues).
    public var phoneTopFill: PhoneSurface.Fill {
        let tab = selectedTab
        let hasPage = tab?.page.url != nil && tab?.showsHome == false
        let color = selectedTabID.flatMap { topEdgeColors[$0] }
        return PhoneSurface.fill(hasPage: hasPage, color: color)
    }

    /// What the surface behind the iPhone's bottom bar is made of for the shown tab.
    public var phoneSurfaceFill: PhoneSurface.Fill {
        let tab = selectedTab
        let hasPage = tab?.page.url != nil && tab?.showsHome == false
        let color = selectedTabID.flatMap { bottomEdgeColors[$0] }
        return PhoneSurface.fill(hasPage: hasPage, color: color)
    }

    /// The shown page (or the start page) scrolled to `offset` points from its top: scrolling
    /// down minimizes the bars, scrolling up or reaching the top shows them again.
    public func pageScrolled(to offset: CGFloat) {
        guard scrollTracker.update(offset: offset, options: addressBar.barScroll) else { return }
        barsMinimized = scrollTracker.isMinimized
    }

    /// Brings the minimized bar back (a tap on its capsule, the field being edited).
    public func expandBars() {
        scrollTracker.expand()
        if barsMinimized { barsMinimized = false }
    }

    /// A new page or tab: the bar is expanded and counts the scrolling from the top again.
    public func resetBarScroll() {
        scrollTracker.reset()
        if barsMinimized { barsMinimized = false }
    }

    /// Scrolls the shown page down by most of a screen (`--scroll-demo`).
    public func requestScrollDemo() {
        scrollDemoRequest += 1
        if selectedTab?.isStartPage == false { selectedHost?.scrollDown() }
    }

    // MARK: Navigation

    /// Opens `url` in the selected tab. From the start page this begins the tab's history there:
    /// Back from the page returns to the start page (`startsAtHome`).
    public func open(_ url: URL) {
        open(url, fromStartPage: true)
    }

    /// `fromStartPage` false (a tab made for the address) leaves no start page behind the page.
    private func open(_ url: URL, fromStartPage: Bool) {
        if selectedTabID == nil { newTab() }
        guard let id = selectedTabID, let index = tabs.firstIndex(where: { $0.id == id }) else { return }
        if fromStartPage, tabs[index].isStartPage {
            // A page opened from the start page starts a new history there: the page that waited
            // behind the start page (and its forward list) goes.
            if tabs[index].showsHome {
                hosts[id]?.stopLoading()
                hosts[id] = nil
                bottomEdgeColors[id] = nil
                topEdgeColors[id] = nil
                dropThumbnail(of: id)
                demoAudibleTabs.remove(id)
                tabs[index].page = PageState(isMuted: tabs[index].page.isMuted)
                tabs[index].showsHome = false
            }
            tabs[index].startsAtHome = true
        }
        tabs[index].page.url = url
        isEditingAddress = false
        addressTyped = false
        suggestions = []
        dropEngineSuggestions()
        // A new address replaces what a restored tab would have loaded.
        unloaded[id] = nil
        host(for: id).load(url)
        restoreThumbnail(of: id, url: url)
        syncAddress()
        scheduleBackgroundThumbnails()
    }

    /// Opens what the address field holds (an address or a search). A keyword of a search
    /// engine (`preferences.search_engines.keywords`) before the query searches that engine.
    public func submitAddress() {
        if appleSettings.settings.searchKeywords,
            let address = SearchKeyword.address(for: addressText, engines: appleSettings.searchEngines),
            let url = URL(string: address)
        {
            let query = addressText.trimmingCharacters(in: .whitespaces)
            if let space = query.firstIndex(of: " ") {
                rememberSearch(query[query.index(after: space)...].trimmingCharacters(in: .whitespaces))
            }
            open(url)
            return
        }
        guard let input = AddressInput.parse(addressText),
            let url = input.destination(searchTemplate: searchTemplate)
        else { return }
        if case .search(let query) = input { rememberSearch(query) }
        open(url)
    }

    // MARK: Windows pages open

    /// A page opened a window (a link with `target=_blank`, `window.open` after a click): a new tab
    /// next to the page's own, shown at once like in Safari and on Linux (there only the explicit
    /// "open in background" gestures stay behind; they go through `openLink`).
    private func pageOpenedWindow(_ url: URL, from id: UUID, opener: URL?) {
        guard let openerTab = tabs.first(where: { $0.id == id }) else { return }
        blockedPopup = nil
        let tab = BrowserTab(tabSet: openerTab.tabSet)
        tabs.append(tab)
        setSelection(tab.id)
        open(url, fromStartPage: false)
    }

    /// A page asked for a window that the site's choice or Shields refused: the notice offers it.
    private func pageBlockedPopup(_ url: URL, opener: URL?) {
        guard let site = opener.flatMap({ SiteHost.key(of: $0.absoluteString) }) ?? url.host else { return }
        blockedPopup = BlockedPopup(site: site, url: url)
    }

    /// The notice's "Open": opens the window this once.
    public func openBlockedPopup() {
        guard let popup = blockedPopup else { return }
        blockedPopup = nil
        newTab(url: popup.url)
    }

    /// The notice's "Always Allow": the site's pop-ups are allowed from now on, and this one opens.
    public func allowBlockedPopupsForSite() {
        guard let popup = blockedPopup else { return }
        appleSettings.setChoice(SiteSettingKey.popups, .allow, site: popup.site)
        openBlockedPopup()
    }

    public func dismissBlockedPopup() {
        blockedPopup = nil
    }

    // MARK: Website Settings

    /// The selected page's site key (`example.com`); nil on the start page and pages without a host.
    public var websiteSettingsSite: String? {
        guard let tab = selectedTab, !tab.isStartPage, let url = tab.page.url else { return nil }
        return SiteHost.key(of: url.absoluteString)
    }

    /// The shown tab and its site for page translation: nil tab on the start page.
    var translationSelection: TranslationSelection {
        guard let tab = selectedTab, !tab.isStartPage, selectedHost is any PageTranslationHost else {
            return TranslationSelection()
        }
        return TranslationSelection(tab: tab.id, site: websiteSettingsSite)
    }

    /// The selected page's origin (`https://example.com`), where permissions are remembered.
    public var websiteSettingsOrigin: String? {
        guard let tab = selectedTab, !tab.isStartPage, let url = tab.page.url else { return nil }
        return SiteHost.origin(of: url.absoluteString)
    }

    /// A choice of the Website Settings sheet changed: the page loads again when it needs to
    /// for the choice to show (JavaScript, images, cookies, the desktop site).
    public func websiteSettingNeedsReload() {
        selectedHost?.reload()
    }

    /// Settings were saved: the web views follow them. (Called next to `shields.settingsChanged()`.)
    public func appleSettingsChanged() {
        appleSettings.reload()
    }

    public func open(_ result: SearchResult) {
        if let url = URL(string: result.url) { open(url) }
    }

    /// Back: the page's previous entry; from the first page of a tab that began on the start
    /// page, the start page (the page stays loaded behind it, so Forward returns to it).
    public func goBack() {
        guard let tab = selectedTab, !tab.showsHome else { return }
        if !tab.page.canGoBack, tab.startsAtHome, tab.page.url != nil {
            goHome(animated: true)
        } else {
            selectedHost?.goBack()
        }
    }

    /// Forward: from the start page back to the page behind it, else the page's next entry.
    public func goForward() {
        guard let tab = selectedTab else { return }
        if tab.showsHome {
            leaveHome(animated: true)
        } else {
            selectedHost?.goForward()
        }
    }

    public var canGoBack: Bool {
        guard let tab = selectedTab, !tab.showsHome else { return false }
        return tab.page.canGoBack || (tab.startsAtHome && tab.page.url != nil)
    }

    public var canGoForward: Bool {
        guard let tab = selectedTab else { return false }
        return tab.showsHome || tab.page.canGoForward
    }

    /// The left-edge swipe on the iPhone can return to the start page: Back would do so and
    /// WebKit's own back gesture has nothing to go back to.
    public var canSwipeBackToHome: Bool {
        guard let tab = selectedTab, !tab.showsHome, tab.startsAtHome, tab.page.url != nil else { return false }
        return !tab.page.canGoBack
    }

    /// Shows the start page over the selected tab's page, which stays loaded.
    /// `animated`: the page view slides the page away (`BrowserPageView`).
    public func goHome(animated: Bool = false) {
        guard let id = selectedTabID, let index = tabs.firstIndex(where: { $0.id == id }),
            tabs[index].startsAtHome, !tabs[index].showsHome, tabs[index].page.url != nil
        else { return }
        tabs[index].showsHome = true
        homeSwitchAnimated = animated
        isEditingAddress = false
        addressTyped = false
        suggestions = []
        dropEngineSuggestions()
        resetBarScroll()
        syncAddress()
        sessionChanged()
    }

    /// Shows the page that waits behind the start page again.
    public func leaveHome(animated: Bool = false) {
        guard let id = selectedTabID, let index = tabs.firstIndex(where: { $0.id == id }), tabs[index].showsHome
        else { return }
        tabs[index].showsHome = false
        homeSwitchAnimated = animated
        resetBarScroll()
        syncAddress()
        sessionChanged()
    }

    /// The tabs' start page links, for the saved session (`TabStateArchive`); private tabs and
    /// tabs without a page are left out.
    public func homeMarks() -> [UUID: HomeMark] {
        var marks: [UUID: HomeMark] = [:]
        for tab in tabs where tab.startsAtHome && !tab.isPrivate && tab.page.url != nil {
            marks[tab.id] = HomeMark(startsAtHome: true, showsHome: tab.showsHome)
        }
        return marks
    }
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
        discardHost(of: id)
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
        let text = selectedTab.flatMap { $0.showsHome ? nil : $0.page.url }?.absoluteString ?? ""
        // Called on every state change of the shown page: an unchanged text is not written (the
        // address field would redraw).
        if addressText != text { addressText = text }
    }

    // MARK: Search and library

    /// The text changed while editing. `allowCompletion`: the user typed it (not voice input or
    /// a recent search put into the field), so it may get an inline completion
    /// (`inlineCompletion`, `InlineCompletion`).
    public func addressEdited(allowCompletion: Bool = false) {
        guard isEditingAddress else { return }
        let previous = addressTyped ? lastTypedText : ""
        // The completion shown for the last edit: typing its next character keeps it.
        let previousCompletion = inlineCompletion
        let previousSource = inlineSource
        addressTyped = true
        let text = addressText
        lastTypedText = text
        completedFrom = nil
        inlineCompletion = nil
        inlineSource = nil
        let query = text.trimmingCharacters(in: .whitespaces)
        requestEngineSuggestions(for: query)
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
        if allowCompletion, addressBar.inlineAutocomplete,
            InlineCompletion.isTypingForward(from: previous, to: text)
        {
            if let previousCompletion, let kept = InlineCompletion.advance(shown: previousCompletion, typed: text) {
                inlineCompletion = kept
                inlineSource = previousSource
            } else {
                let candidates = completionCandidates()
                let match = InlineCompletion.match(typed: text, candidates: candidates.map(\.url))
                inlineCompletion = match?.address
                inlineSource = match.map { candidates[$0.index] }
            }
        }
    }

    /// Where an inline completion may come from, the best first: the hits of the typed text
    /// (bookmarks, history), then the recently visited pages. A private tab uses bookmarks only
    /// unless `address.private_suggest_history` is on.
    func completionCandidates() -> [SearchResult] {
        let useHistory = selectedTab?.isPrivate != true || addressBar.privateSuggestHistory
        var found: [SearchResult] = []
        for hit in suggestions {
            switch hit.kind {
            case .bookmark where addressBar.suggestBookmarks: found.append(hit)
            case .history where useHistory && addressBar.suggestHistory: found.append(hit)
            default: break
            }
        }
        if useHistory && addressBar.suggestHistory {
            for item in history {
                found.append(SearchResult(kind: .history, title: item.title, url: item.url, detail: "", score: 0))
            }
        }
        return found
    }

    /// The field now shows the completed address for `typed` (`AddressField` applied it).
    public func completionApplied(typed: String) {
        completedFrom = typed
    }

    /// Backspace removed the shown completion: the field holds the typed text alone.
    public func completionRemoved() {
        completedFrom = nil
        inlineCompletion = nil
        inlineSource = nil
    }

    public func endEditing() {
        // Called on every bar swipe and keyboard dismissal: only what changes is written, so
        // nothing redraws when the field was not being edited.
        if isEditingAddress { isEditingAddress = false }
        if addressTyped { addressTyped = false }
        if !lastTypedText.isEmpty { lastTypedText = "" }
        if completedFrom != nil { completedFrom = nil }
        if inlineCompletion != nil { inlineCompletion = nil }
        if !suggestions.isEmpty { suggestions = [] }
        dropEngineSuggestions()
        syncAddress()
    }

    public func reloadLibrary() {
        guard let profile else { return }
        do {
            try refreshBookmarks(profile)
            history = try profile.recentHistory(limit: 50)
            downloadsController.reload()
            historyEntries = try profile.historyByDay(query: historyQuery)
            try reloadPlaylistOrThrow()
            readingList = try profile.readingList()
            loadRecentSearches()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// Removes an entry from the download list (a running one is cancelled first; a finished
    /// download's file stays).
    public func removeDownload(_ download: DownloadItem) {
        downloadsController.remove(download.id)
    }

    /// Empties the download list of its ended entries (the files stay).
    public func clearDownloads() {
        downloadsController.clearEnded()
    }

    public func removePlaylistItem(_ item: PlaylistItem) {
        guard let profile else { return }
        do {
            playlistDownloads.cancel(item.id)
            try profile.removePlaylistItem(id: item.id)
            stopPlaylistPlayback(ifPlaying: item.id)
            playlistThumbnailTasks.removeValue(forKey: item.id)?.cancel()
            try reloadPlaylistOrThrow()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: Add to Playlist

    /// The selected tab's page has a playable video or audio that can go on the Playlist.
    public var canAddSelectedToPlaylist: Bool {
        guard profile != nil, let tab = selectedTab, !tab.showsHome else { return false }
        return PlaylistAddition.make(page: tab.page) != nil
    }

    /// The selected page is on the Playlist already.
    public var isSelectedPageInPlaylist: Bool {
        guard let url = selectedTab?.page.url?.absoluteString else { return false }
        return playlist.contains { $0.pageURL == url }
    }

    /// The videos and audios of the selected page the user can choose from, the one playing now
    /// first. Several of them make the Playlist button ask which one.
    public var selectedPlaylistCandidates: [PageMedia] {
        guard canAddSelectedToPlaylist, let page = selectedTab?.page else { return [] }
        if page.medias.isEmpty, let media = page.media { return [media] }
        return page.medias
    }

    /// Saves the video of the selected tab's page to the Playlist: `media` (one of the
    /// candidates), else the page's best (one already there keeps its entry).
    public func addSelectedToPlaylist(_ media: PageMedia? = nil) {
        guard let profile, let tab = selectedTab, !tab.showsHome,
            let addition = PlaylistAddition.make(page: tab.page, chosen: media)
        else { return }
        do {
            let id = try profile.addPlaylistItem(
                title: addition.title, pageURL: addition.pageURL, mediaURL: addition.mediaURL,
                duration: addition.duration)
            try reloadPlaylistOrThrow()
            playlistAddCount += 1
            playlistDownloads.autoDownloadIfWanted(id)
            fetchPlaylistThumbnail(
                of: id, pageURL: addition.pageURL, poster: (media ?? tab.page.media)?.poster ?? "", tab: tab.id)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// Saves the video at `src` (the long-press menu of a video) from the page of tab `id`: the
    /// page's own report of it gives the length and name; an unreported one is saved with the
    /// page's title and no length.
    public func addVideoToPlaylist(_ src: URL, from id: UUID) {
        guard let tab = tabs.first(where: { $0.id == id }), !tab.showsHome else { return }
        var page = tab.page
        let known = page.medias.first { $0.src == src.absoluteString }
        page.media = known ?? PageMedia(src: src.absoluteString, duration: 0)
        guard let addition = PlaylistAddition.make(page: page, chosen: page.media) else { return }
        guard let profile else { return }
        do {
            let itemID = try profile.addPlaylistItem(
                title: addition.title, pageURL: addition.pageURL, mediaURL: addition.mediaURL,
                duration: addition.duration)
            try reloadPlaylistOrThrow()
            playlistAddCount += 1
            playlistDownloads.autoDownloadIfWanted(itemID)
            fetchPlaylistThumbnail(
                of: itemID, pageURL: addition.pageURL, poster: page.media?.poster ?? "", tab: id)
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

    /// Adds the selected page to the bookmarks (in Favourites), or removes it when it is already
    /// there. The toolbar, the menus and Command-D use `beginAddBookmark()` (the sheet with the
    /// folder picker) instead.
    public func toggleBookmark() {
        guard let profile, let page = selectedTab?.page, let url = page.url?.absoluteString else { return }
        do {
            if let existing = bookmarks.first(where: { $0.url == url }) {
                try profile.removeBookmark(id: existing.id)
            } else {
                try profile.addBookmark(url: url, title: page.title)
            }
            try refreshBookmarks(profile)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// The addresses of `tabs` that show a page (the start page has none), in order.
    public func links(of tabs: [BrowserTab]) -> [URL] {
        tabs.compactMap { $0.isStartPage ? nil : $0.page.url }
    }

    /// Bookmarks every page of `tabs` that is not bookmarked yet.
    public func addBookmarks(for tabs: [BrowserTab]) {
        guard let profile else { return }
        do {
            let known = Set(bookmarks.map(\.url))
            for tab in tabs where !tab.isStartPage {
                guard let url = tab.page.url?.absoluteString, !known.contains(url) else { continue }
                _ = try profile.addBookmark(url: url, title: tab.page.title)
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
            try refreshBookmarks(profile)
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
                var restoredTab = BrowserTab(id: tabID, page: page, tabSet: set, isPinned: saved.isPinned)
                if url != nil, let mark = tabStates?.homeMark(of: tabID), mark.startsAtHome {
                    restoredTab.startsAtHome = true
                    restoredTab.showsHome = mark.showsHome
                }
                restoredTabs.append(restoredTab)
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
        for tab in tabs where !tab.isPrivate && tab.page.url != nil && unloaded[tab.id] == nil {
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
