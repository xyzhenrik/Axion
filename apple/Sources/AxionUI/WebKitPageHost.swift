import AxionKit
import Foundation
import WebKit

#if os(macOS)
    import AppKit
#else
    import UIKit
#endif

/// STAND-IN: a `PageHost` on WKWebView so the skeleton app can browse. It is NOT the decision
/// for the macOS engine (CEF or WKWebView is open, docs/roadmap.md section 4). iOS/iPadOS will use
/// WKWebView for real.
///
/// Shields (`ShieldsController`): the tab has the content blocker lists of its site's level
/// (`applyShields()`, swapped in the navigation policy when the next page has another level),
/// tracking redirectors and parameters are cleaned from top-level links, http becomes https first
/// and ad redirects without a click are refused there. The page scripts (request blocking,
/// stats, cosmetic filtering, scriptlets) and the page counter live in `ShieldsPageSession`.
///
/// Audio (the tab's speaker and Mute Tab): WebKit's public API has no "audible" flag and no
/// per-view mute, so a script in an isolated content world (`axion-media`, invisible to the
/// page's own scripts) runs in every frame: it reports whether one of the frame's `<audio>` /
/// `<video>` elements plays with sound (not paused or ended, volume above 0, not muted by the
/// page) and, while the tab is muted, sets `muted` on every media element (new ones too, through
/// a MutationObserver that only runs while muted; the page unmuting one is undone). Not covered:
/// Web Audio and media elements that are never put into the document.
///
/// Website data: the host uses the data store it is given (`WebsiteDataManager`: one persistent
/// store per account for normal tabs, a non-persistent one per private session).
///
/// Page UI (`WKUIDelegate`, `PageUIHost`): JavaScript alert / confirm / prompt as native alerts
/// (`PageDialogCenter`), `window.close()`, the file chooser of `<input type=file>` (macOS:
/// `NSOpenPanel`; iOS: WebKit's own picker), a permission question for device motion and
/// orientation, element fullscreen, and context menu items for links and images (Open in New
/// Tab / Background, Copy Link, Save Image, Share).
///
/// Settings (`AppleSettingsController`): the page's values come from `config.toml` and the site's
/// own choices (`PagePolicy`): zoom and text size (`pageZoom`), the minimum font size,
/// JavaScript and the desktop or mobile version (per navigation, in the navigation policy), the
/// image and cookie blockers (content rule lists), Global Privacy Control and a blocked
/// geolocation (user scripts), pop-ups (`createWebViewWith`), the camera and microphone
/// (`requestMediaCapturePermissionFor`), autoplay (the web view's configuration, so only for
/// tabs made after the change), swipe and pinch gestures, dark pages, the Develop menu and the
/// fraud warning.
///
/// Saved logins (AutoFill, see `AutofillController`): a second script in its own isolated world
/// (`axion-autofill`) runs in the top frame only, so frames of other origins are never looked at,
/// and reports through a message handler only that world can see. Fill scripts run in the same
/// world, so the page's own scripts can neither read the messages nor a password before it sits
/// in the field the user chose.
@MainActor
public final class WebKitPageHost: NSObject, PageUIHost, WindowOpeningHost, AutofillHost,
    WKNavigationDelegate, WKUIDelegate
{
    let webView: AxionWKWebView
    /// The page's JavaScript dialogs.
    public let dialogs = PageDialogCenter()
    public var onCloseRequest: (() -> Void)?
    public var onOpenInNewTab: ((URL, _ background: Bool) -> Void)?
    /// The long-press (or right-click) menu of a video asked to put that video on the Playlist
    /// (the address of the element under the finger).
    public var onAddVideoToPlaylist: ((URL) -> Void)?
    /// The language of the host's own strings (menu items, permission questions); the apps set it
    /// at launch.
    public static var localizer = Localizer(language: "en")
    /// What the last `contextmenu` event of the page was on (link and image addresses).
    private var lastContext: (link: URL?, image: URL?, video: URL?, at: Date)?
    /// The video under the last touch (iOS), with when it was touched.
    private var lastTouchVideo: (url: URL?, at: Date)?
    #if os(macOS)
        /// The actions of the items added to the current context menu (a menu item holds its
        /// target weakly).
        private var menuActions: [MenuAction] = []
    #endif
    private let contentController: WKUserContentController
    /// The isolated world of the media script and its message handler.
    private let mediaWorld = WKContentWorld.world(name: "axion-media")
    /// The isolated world of the autofill script, its fill scripts and its message handler.
    private let autofillWorld = WKContentWorld.world(name: "axion-autofill")
    /// The profile's page autofill (nil: no autofill in this tab). Set before the first page.
    public var autofill: AutofillController? {
        didSet { installMediaScript() }
    }
    /// The isolated world of the Reader script and its message handler.
    let readerWorld = WKContentWorld.world(name: "axion-reader")
    /// Reader view's scripts (nil: the tab has no Reader view). Set before the first page.
    public var reader: ReaderController? {
        didSet { installMediaScript() }
    }
    /// The Reader script reported (`PageToolsHost`).
    public var onReaderMessage: ((ReaderMessage) -> Void)?
    /// The isolated world of the translation script (`page.js`) and its message handler.
    let translateWorld = WKContentWorld.world(name: "axion-translate")
    /// The translation script for top-level documents (nil: the tab cannot translate). Set before
    /// the first page.
    public var translatePageScript: String? {
        didSet { installMediaScript() }
    }
    /// The translation script reported (`PageTranslationHost`).
    public var onTranslateMessage: ((TranslateMessage) -> Void)?
    /// A zoom for this tab alone (`PageToolsHost.setZoomPercent`).
    var zoomOverride: Double?
    /// The id the autofill knows this tab by.
    public var autofillTab = ""
    /// The tab is muted (the media script's flag in every frame and in new documents).
    private var muted = false
    /// The page's main video reports its position and its end (`onVideoReport`): only while the
    /// tab plays a Playlist item (it costs a message every `videoReportInterval` seconds).
    public var reportsVideo = false {
        didSet {
            guard reportsVideo != oldValue else { return }
            installMediaScript()
            pushToMediaFrames("window.__axionMedia && window.__axionMedia.setReportVideo(\(reportsVideo)); 0")
        }
    }
    /// How often the video's position is reported while it plays (`playlist.position_save_seconds`).
    public var videoReportInterval: TimeInterval = 5
    /// The page's video moved, paused or ended (a message of the media script; any frame).
    public var onVideoReport: ((PageVideoReport) -> Void)?
    /// The frames running the media script, by the token each one made for itself.
    private var mediaFrames: [String: WKFrameInfo] = [:]
    /// The frames (tokens) whose media play with sound.
    private var audibleFrames: Set<String> = []
    /// The playable media each frame (token) reported (`PageMedia`).
    private var mediaReports: [String: [PageMedia]] = [:]
    /// Shields (nil: none, e.g. in tests).
    private let shields: ShieldsController?
    /// Page scripts, counter and address cleaning of Shields (nil without Shields).
    private var shieldsSession: ShieldsPageSession?
    /// The profile's downloads (nil: the page cannot download, e.g. in tests).
    private let downloads: DownloadsController?
    /// The settings and the sites' own choices (nil: WebKit's defaults, e.g. in tests).
    // Not private: the page tools extension (WebKitPageHost+Tools.swift) reads it.
    let appearance: AppleSettingsController?
    /// The preferences object the web view was made with (changed later, it applies at once).
    private let webPreferences = WKPreferences()
    /// What the page being loaded gets (set in the navigation policy).
    private var pagePolicy = PagePolicy()
    /// Which user scripts the page scripts were installed for (`PagePolicy.scriptKey`).
    private var installedScriptKey = ""
    /// The content rule lists of the sites' choices the web view has now.
    private var attachedPolicyLists: [ObjectIdentifier] = []
    public var onOpenWindow: ((URL, URL?) -> Void)?
    public var onBlockedPopup: ((URL, URL?) -> Void)?
    /// The level whose lists the tab has now (nil: none attached yet).
    private var attachedLevel: ShieldLevel?
    /// The generation of the lists the tab was last given (they may have been compiled since).
    private var attachedGeneration = -1
    /// An address the app itself is loading (typed, bookmark, reload): not a page's redirect.
    private var browserLoad: URL?
    /// The address whose error page the tab shows (Reload retries it), and the one the page is
    /// being loaded for (its load is ours: no Shields rewrite, no redirect check).
    private var errorPageFor: URL?
    private var loadingErrorPage: URL?
    public private(set) var state = PageState()
    /// Shields' counter of a busy page changes dozens of times a second, and every published
    /// state redraws the chrome: counter changes alone go out at most every
    /// `shields.page_counter_update_ms` (navigation events still publish at once and carry it).
    private var counterThrottle = UpdateThrottle(interval: 0.25)
    private var counterTask: Task<Void, Never>?
    public var onChange: ((PageState, _ finished: Bool) -> Void)?
    public var onScroll: ((CGFloat) -> Void)?
    /// Watches the web view's own loading state, address, title and history. The navigation
    /// callbacks alone miss changes: `isLoading` can still be true in `didFinish` and turn false
    /// right after, and a load our policy cancels, one that becomes a download, Stop, or a
    /// same-document navigation (pushState) gets no finish callback at all. The web view's
    /// values are the truth the tab's spinner and the Stop/Reload button follow.
    private var stateObservations: [NSKeyValueObservation] = []
    #if os(iOS)
        /// Watches the scroll view's offset (WebKit keeps its own scroll view delegate).
        private var scrollObservation: NSKeyValueObservation?
        /// Scrolls the app asked for (`scrollDown()`) count as the user's for a moment.
        private var programmaticScrollUntil = Date.distantPast
        public var onBottomEdgeColor: ((EdgeRGB?) -> Void)?
        public var onTopEdgeColor: ((EdgeRGB?) -> Void)?
        public var onViewportResize: ((CGFloat) -> Void)?
        public var edgeSampleInterval: TimeInterval = 0.3 {
            didSet { edgeThrottle = UpdateThrottle(interval: edgeSampleInterval) }
        }
        private var edgeThrottle = UpdateThrottle(interval: 0.3)
        private var edgeTask: Task<Void, Never>?
        private var edgeLateTask: Task<Void, Never>?
        private var edgeObservations: [NSKeyValueObservation] = []
        private var lastViewportHeight: CGFloat = 0
    #endif

    /// `dataStore`: where cookies, storage and caches live (`WebsiteDataManager`); nil keeps
    /// nothing (a non-persistent store: the page leaves no data behind).
    public init(
        dataStore: WKWebsiteDataStore? = nil, shields: ShieldsController? = nil, downloads: DownloadsController? = nil,
        appearance: AppleSettingsController? = nil
    ) {
        self.shields = shields
        self.downloads = downloads
        self.appearance = appearance
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = dataStore ?? WKWebsiteDataStore.nonPersistent()
        configuration.preferences = webPreferences
        // Fullscreen video and other elements (macOS 12.3, iOS 15.4).
        webPreferences.isElementFullscreenEnabled = true
        if let settings = appearance?.settings {
            // The web view's configuration is read when it is made: autoplay applies to new tabs.
            configuration.mediaTypesRequiringUserActionForPlayback = settings.requiresUserActionForPlayback ? .all : []
            webPreferences.isFraudulentWebsiteWarningEnabled = settings.warnsAboutDangerousSites
        }
        #if os(iOS)
            configuration.allowsInlineMediaPlayback = true
        #endif
        contentController = WKUserContentController()
        configuration.userContentController = contentController
        webView = AxionWKWebView(frame: .zero, configuration: configuration)
        super.init()
        // The proxy holds the host weakly (the controller keeps its handlers strongly).
        let proxy = MediaMessageProxy(host: self)
        contentController.add(proxy, contentWorld: mediaWorld, name: Self.mediaHandler)
        contentController.add(proxy, contentWorld: mediaWorld, name: Self.contextHandler)
        if let settings = appearance?.settings {
            counterThrottle = UpdateThrottle(interval: settings.pageCounterUpdateInterval)
        }
        if let shields, shields.isAvailable {
            shieldsSession = ShieldsPageSession(
                shields: shields, webView: webView, contentController: contentController)
            shieldsSession?.onChange = { [weak self] in self?.counterChanged() }
        }
        contentController.add(
            AutofillMessageProxy(host: self), contentWorld: autofillWorld, name: AutofillController.handlerName)
        contentController.add(
            ReaderMessageProxy(host: self), contentWorld: readerWorld, name: ReaderController.handlerName)
        contentController.add(
            TranslateMessageProxy(host: self), contentWorld: translateWorld, name: PageTranslationController.handlerName)
        installMediaScript()
        webView.navigationDelegate = self
        webView.uiDelegate = self
        #if os(macOS)
            webView.onWillOpenMenu = { [weak self] menu in self?.extendContextMenu(menu) }
        #endif
        shields?.register(self)
        appearance?.register(self)
        downloads?.attach(webView: webView)
        applyShields()
        applyPolicy()
        // WebKit posts these on the main thread; `publish` sends only a state that changed.
        stateObservations = [
            webView.observe(\.isLoading) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.publish(finished: false) }
            },
            webView.observe(\.url) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.publish(finished: false) }
            },
            webView.observe(\.title) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.publish(finished: false) }
            },
            webView.observe(\.canGoBack) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.publish(finished: false) }
            },
            webView.observe(\.canGoForward) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.publish(finished: false) }
            },
        ]
        #if os(iOS)
            scrollObservation = webView.scrollView.observe(\.contentOffset, options: [.new]) {
                [weak self] scrollView, _ in
                // UIKit changes the offset on the main thread.
                MainActor.assumeIsolated {
                    self?.scrolled(scrollView)
                }
            }
            // The colour under the page (or its theme colour) changed: the surface follows.
            edgeObservations = [
                webView.observe(\.underPageBackgroundColor) { [weak self] _, _ in
                    MainActor.assumeIsolated { self?.requestEdgeSample() }
                },
                webView.observe(\.themeColor) { [weak self] _, _ in
                    MainActor.assumeIsolated { self?.requestEdgeSample() }
                },
            ]
        #endif
    }

    public var view: PlatformView { webView }

    public func tearDown() {
        #if os(iOS)
            edgeTask?.cancel()
            edgeLateTask?.cancel()
        #endif
        dialogs.cancelAll()
        counterTask?.cancel()
        counterTask = nil
        counterThrottle.sent(now: Coalescing.now())
        shieldsSession?.recordCounted()
    }

    public func load(_ url: URL) {
        browserLoad = url
        if url.isFileURL {
            webView.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
        } else {
            var request = URLRequest(url: url)
            // `network.navigation_timeout_seconds` (0: WebKit's own limit).
            if let timeout = appearance?.settings.navigationTimeout, timeout > 0 { request.timeoutInterval = timeout }
            webView.load(request)
        }
        publish(finished: false)
    }

    public func goBack() { webView.goBack() }
    public func goForward() { webView.goForward() }
    public func reload() {
        // The error page is a made-up document: Reload loads the address it stands for again.
        if let failed = errorPageFor {
            load(failed)
        } else {
            webView.reload()
        }
    }
    public func stopLoading() { webView.stopLoading() }

    public func setMuted(_ muted: Bool) {
        guard muted != self.muted else { return }
        self.muted = muted
        // Documents loaded from now on start with the new flag...
        installMediaScript()
        // ...and the frames that are there now get it at once.
        let call = "window.__axionMedia && window.__axionMedia.setMuted(\(muted)); 0"
        for frame in mediaFrames.values {
            webView.evaluateJavaScript(call, in: frame, in: mediaWorld, completionHandler: nil)
        }
        publish(finished: false)
    }

    #if os(iOS)
        /// Reports the offset to the bar logic: clamped to the scrollable range (a rubber band is
        /// not a direction), and only what the user drives (finger down or momentum). Scrolls the
        /// page makes itself (script, anchors, restoring a position) are ignored, except reaching
        /// the very top, which always expands the bar.
        private func scrolled(_ scrollView: UIScrollView) {
            let inset = scrollView.adjustedContentInset
            let top = -inset.top
            let bottom = max(top, scrollView.contentSize.height - scrollView.bounds.height + inset.bottom)
            let offset = min(max(scrollView.contentOffset.y, top), bottom) - top
            // The page's area changed size (the surface behind the bar grew or shrank): the
            // offset moved by itself, which is not a direction the user scrolled in.
            let height = scrollView.bounds.height
            if abs(height - lastViewportHeight) > 0.5 {
                let first = lastViewportHeight == 0
                lastViewportHeight = height
                if !first {
                    onViewportResize?(offset)
                    requestEdgeSample()
                    return
                }
            }
            requestEdgeSample()
            let userDriven = scrollView.isTracking || scrollView.isDragging || scrollView.isDecelerating
            guard userDriven || Date() < programmaticScrollUntil || offset < 1 else { return }
            onScroll?(offset)
        }
    #endif

    public func scrollDown() {
        #if os(iOS)
            // The `--scroll-demo` scroll is a script's, but it must move the bar like a finger.
            programmaticScrollUntil = Date().addingTimeInterval(2)
        #endif
        webView.evaluateJavaScript(
            "window.scrollBy({top: Math.round(window.innerHeight * 0.8), behavior: 'smooth'})",
            completionHandler: nil)
    }

    public var pageBackgroundColor: PlatformColor? {
        webView.url == nil ? nil : webView.underPageBackgroundColor
    }

    public func takeSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) {
        let bounds = webView.bounds
        // Never laid out, or not in a window: WebKit has nothing drawn to take.
        guard bounds.width > 1, bounds.height > 1, webView.window != nil else {
            completion(nil)
            return
        }
        let configuration = WKSnapshotConfiguration()
        // The top of the page, about as tall as a tab card is for its width.
        configuration.rect = CGRect(
            x: 0, y: 0, width: bounds.width, height: min(bounds.height, bounds.width * Self.snapshotAspect))
        configuration.snapshotWidth = NSNumber(value: Double(min(width, bounds.width)))
        webView.takeSnapshot(with: configuration) { image, _ in
            // WebKit answers on the main thread.
            MainActor.assumeIsolated { completion(image) }
        }
    }

    public func takeVisibleSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) {
        let bounds = webView.bounds
        guard bounds.width > 1, bounds.height > 1, webView.window != nil else {
            completion(nil)
            return
        }
        let configuration = WKSnapshotConfiguration()
        // Everything the view shows: the zoom starts from exactly this picture, at its aspect.
        configuration.rect = bounds
        configuration.snapshotWidth = NSNumber(value: Double(min(width, bounds.width)))
        webView.takeSnapshot(with: configuration) { image, _ in
            MainActor.assumeIsolated { completion(image) }
        }
    }

    /// Height / width of a snapshot (a tab card is about square; a little taller leaves room
    /// for wider cards on the iPad).
    private static let snapshotAspect: CGFloat = 1.4

    /// Lists `[rel, href, sizes]` of the page's icon links (`href` is already absolute).
    private static let iconScript = """
        Array.from(document.querySelectorAll('link[rel][href]'))
          .filter(l => /(^|\\s)(icon|apple-touch-icon|apple-touch-icon-precomposed)(\\s|$)/i.test(l.rel))
          .map(l => [String(l.rel), String(l.href), l.sizes ? String(l.sizes.value || '') : ''])
        """

    public func iconLinks(completion: @escaping @MainActor ([FaviconLink]) -> Void) {
        webView.evaluateJavaScript(Self.iconScript) { result, _ in
            let rows = (result as? [Any]) ?? []
            let links = rows.compactMap { row -> FaviconLink? in
                guard let fields = row as? [Any], fields.count == 3,
                    let rel = fields[0] as? String, let href = fields[1] as? String,
                    let url = URL(string: href)
                else { return nil }
                return FaviconLink(rel: rel, href: url, sizes: fields[2] as? String ?? "")
            }
            MainActor.assumeIsolated { completion(links) }
        }
    }

    // MARK: Session restore

    public func navigationHistory() -> PageHistory? {
        let list = webView.backForwardList
        guard let current = list.currentItem else {
            guard let url = state.url else { return nil }
            return PageHistory(entries: [SessionHistoryEntry(url: url.absoluteString, title: state.title)], index: 0)
        }
        let back = list.backList
        let items = back + [current] + list.forwardList
        return PageHistory(
            entries: items.map { SessionHistoryEntry(url: $0.url.absoluteString, title: $0.title ?? "") },
            index: back.count)
    }

    /// `WKWebView.interactionState` (iOS 15, macOS 12): an opaque archive of the back/forward
    /// list and the scroll position. It is data in practice; anything else is not kept.
    public func archivedState() -> Data? {
        guard webView.url != nil else { return nil }
        return webView.interactionState as? Data
    }

    public func restoreArchivedState(_ data: Data) -> Bool {
        webView.interactionState = data
        // WebKit sets up the list at once and loads its current entry; nothing in the list
        // means it refused the archive.
        guard webView.backForwardList.currentItem != nil else { return false }
        publish(finished: false)
        return true
    }

    /// Shields counted more blocked requests: published now, or with the next planned update.
    private func counterChanged() {
        switch counterThrottle.request(now: Coalescing.now()) {
        case .now:
            publish(finished: false)
        case .planned:
            break
        case .after(let wait):
            counterTask = Task { [weak self] in
                try? await Task.sleep(for: .seconds(wait))
                guard !Task.isCancelled else { return }
                self?.publish(finished: false)
            }
        }
    }

    private func publish(finished: Bool) {
        // Whatever goes out now carries the latest counter: a planned counter update is not needed.
        if counterThrottle.isPlanned {
            counterTask?.cancel()
            counterTask = nil
        }
        counterThrottle.sent(now: Coalescing.now())
        shieldsSession?.recordCounted()
        let next = PageState(
            url: webView.url ?? state.url,
            title: webView.title ?? "",
            isLoading: webView.isLoading,
            canGoBack: webView.canGoBack,
            canGoForward: webView.canGoForward,
            isPlayingAudio: !audibleFrames.isEmpty,
            isMuted: muted, shieldsBlocked: shieldsSession?.counter.blocked ?? 0,
            media: PageMedia.best(of: reportedMedias()), medias: PageMedia.candidates(of: reportedMedias()))
        guard next != state || finished else { return }
        state = next
        onChange?(next, finished)
    }

    /// Every playable element the frames reported: the main frame's first, then the others by
    /// their token (a stable order).
    private func reportedMedias() -> [PageMedia] {
        let tokens = mediaReports.keys.sorted { left, right in
            let leftMain = mediaFrames[left]?.isMainFrame == true
            let rightMain = mediaFrames[right]?.isMainFrame == true
            if leftMain != rightMain { return leftMain }
            return left < right
        }
        return tokens.flatMap { mediaReports[$0] ?? [] }
    }

    // MARK: WKNavigationDelegate (WebKit calls these on the main thread)

    public func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        publish(finished: false)
    }

    public func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        // A new document in the main frame: the old page's frames are gone (the new ones say
        // hello from their script).
        mediaFrames = [:]
        audibleFrames = []
        mediaReports = [:]
        loadingErrorPage = nil
        autofill?.navigated(tab: autofillTab, url: webView.url)
        // Its dialogs are gone with it, and a new page may show dialogs again.
        dialogs.cancelAll()
        shieldsSession?.didCommit()
        applyPageValues()
        // The new document is not known to have an article until its script says so.
        onReaderMessage?(ReaderMessage(isProbe: true, readable: false, active: false))
        // A new document is not translated.
        onTranslateMessage?(TranslateMessage(kind: .navigated))
        publish(finished: false)
    }

    public func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        publish(finished: true)
        #if os(iOS)
            requestEdgeSample()
            // Pages paint their footer and theme late: once more a little after the load.
            edgeLateTask?.cancel()
            let wait = edgeSampleInterval * 3
            edgeLateTask = Task { [weak self] in
                try? await Task.sleep(for: .seconds(wait))
                guard !Task.isCancelled else { return }
                self?.requestEdgeSample()
            }
        #endif
    }

    public func webView(
        _ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error
    ) {
        publish(finished: false)
    }

    public func webView(
        _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
        withError error: Error
    ) {
        // An https upgrade that failed is retried over http: no error page yet.
        if shieldsSession?.didFailProvisional(error) == true {
            publish(finished: false)
            return
        }
        showErrorPage(for: error)
        publish(finished: false)
    }

    /// A load that failed before anything was shown (no connection, the name does not resolve, a
    /// timeout): Axion's error page, loaded with the failed address as its base so the address
    /// field keeps it. The page's Try Again link and Reload load that address again.
    private func showErrorPage(for error: Error) {
        guard let failure = PageLoadError.make(error) else { return }
        errorPageFor = failure.url
        loadingErrorPage = failure.url
        webView.loadHTMLString(failure.html(Self.localizer), baseURL: failure.url)
    }

    // MARK: Shields

    public var shieldsBlockedHosts: [(host: String, count: Int)] { shieldsSession?.counter.hosts ?? [] }

    /// Gives the tab the lists of its current site's level (the page's, or the next one's when
    /// `url` is given). Lists take effect for loads after the change.
    func applyShields(for url: URL? = nil) {
        guard let shields, shields.isAvailable else { return }
        let level = shields.level(for: url ?? webView.url)
        shields.ensureCompiled(for: level)
        guard level != attachedLevel || attachedGeneration != shields.generation else { return }
        attachedLevel = level
        attachedGeneration = shields.generation
        attachRuleLists(shieldsLists: shields.ruleLists(for: level))
    }

    /// Gives the tab the lists of Shields and those of the sites' choices (images, cookies).
    private func attachRuleLists(shieldsLists: [WKContentRuleList]) {
        contentController.removeAllContentRuleLists()
        for list in shieldsLists {
            contentController.add(list)
        }
        let policyLists = appearance?.ruleLists ?? []
        for list in policyLists {
            contentController.add(list)
        }
        attachedPolicyLists = policyLists.map { ObjectIdentifier($0) }
    }

    /// The Shields level changed for this tab's site: lists swapped, page reloaded to use them.
    public func reloadForShields() {
        applyShields()
        if let url = webView.url, shieldsSession?.prepare(for: url) == true {
            installMediaScript()
        }
        webView.reload()
    }

    /// The navigation policy with the page's own preferences: JavaScript and the desktop or
    /// mobile version of the site it is going to, then Shields' decision.
    public func webView(
        _ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
        preferences: WKWebpagePreferences,
        decisionHandler: @escaping (WKNavigationActionPolicy, WKWebpagePreferences) -> Void
    ) {
        if navigationAction.targetFrame?.isMainFrame == true {
            // Axion's own error page: nothing to rewrite or judge.
            if let page = loadingErrorPage, navigationAction.request.url == page,
                navigationAction.navigationType == .other
            {
                loadingErrorPage = nil
                decisionHandler(.allow, preferences)
                return
            }
            // Any other main-frame load leaves the error page (Reload is the page's again).
            errorPageFor = nil
        }
        if navigationAction.targetFrame?.isMainFrame == true, let url = navigationAction.request.url,
            let appearance
        {
            let next = appearance.policy(for: url)
            preferences.allowsContentJavaScript = next.javaScriptEnabled
            switch next.contentMode {
            case .recommended: preferences.preferredContentMode = .recommended
            case .desktop: preferences.preferredContentMode = .desktop
            case .mobile: preferences.preferredContentMode = .mobile
            }
            pagePolicy = next
            // Script popups open only where the site (or the default) allows them; otherwise
            // WebKit lets only a window the user asked for (a click) through.
            webPreferences.javaScriptCanOpenWindowsAutomatically = next.popups == .allow
            if next.scriptKey != installedScriptKey { installMediaScript() }
        }
        decideNavigation(navigationAction) { decisionHandler($0, preferences) }
    }

    /// Shields' part of the navigation policy.
    private func decideNavigation(
        _ navigationAction: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
        // `<a download>`, "Download Linked File" and blob: / data: links the page made: saved,
        // not shown. They bypass Shields' navigation rules (nothing is loaded into the tab).
        if downloads != nil, navigationAction.shouldPerformDownload {
            decisionHandler(.download)
            return
        }
        guard let shields, let engine = shields.engine, let session = shieldsSession,
            navigationAction.targetFrame?.isMainFrame == true,
            let url = navigationAction.request.url, url.scheme == "http" || url.scheme == "https"
        else {
            decisionHandler(.allow)
            return
        }
        // The next page's level decides which lists the load gets.
        applyShields(for: url)
        let settings = shields.settings
        let type = navigationAction.navigationType
        let ours = type == .reload || type == .backForward || browserLoad == url
        if browserLoad == url { browserLoad = nil }
        if settings.blockRedirects, webView.url != nil,
            !engine.allowNavigation(
                from: webView.url, to: url, userGesture: type == .linkActivated || type == .formSubmitted,
                serverRedirect: false, browserInitiated: ours)
        {
            decisionHandler(.cancel)
            return
        }
        // A document the lists name as an ad or tracker page (what Linux blocks as a main-frame
        // request): a click-jacked overlay or a script sends the tab there, so nothing loads.
        if settings.blockRedirects, !ours,
            engine.wouldBlock(
                url: url.absoluteString, frameURL: url.absoluteString, pageURL: webView.url ?? url,
                kind: "document")
        {
            decisionHandler(.cancel)
            return
        }
        // Tracking redirectors, tracking parameters and plain http: cancel and load the cleaned
        // request instead (Referer kept; it has nothing left to clean, so this happens once).
        if let cleaned = session.rewrite(navigationAction, to: url) {
            decisionHandler(.cancel)
            webView.load(cleaned)
            return
        }
        // The page this load will become: its token, level and scriptlets.
        if session.prepare(for: url) { installMediaScript() }
        decisionHandler(.allow)
    }

    // MARK: Settings

    /// The settings or a site's choices changed: the values of the web view that apply at once
    /// (the others are read at the next navigation).
    func applyPolicy() {
        guard let appearance else { return }
        let settings = appearance.settings
        webView.allowsBackForwardNavigationGestures = settings.swipeNavigation
        webView.isInspectable = settings.developerTools
        webPreferences.isFraudulentWebsiteWarningEnabled = settings.warnsAboutDangerousSites
        #if os(macOS)
            webView.allowsMagnification = settings.pinchZoom
            webView.appearance = settings.darkPages ? NSAppearance(named: .darkAqua) : nil
        #else
            webView.scrollView.pinchGestureRecognizer?.isEnabled = settings.pinchZoom
            webView.overrideUserInterfaceStyle = settings.darkPages ? .dark : .unspecified
        #endif
        pagePolicy = appearance.policy(for: webView.url)
        applyPageValues()
        // Another set of image and cookie lists: attach them (Shields' lists stay).
        if appearance.ruleLists.map({ ObjectIdentifier($0) }) != attachedPolicyLists {
            if let shields, shields.isAvailable {
                attachedLevel = nil
                applyShields()
            } else {
                attachRuleLists(shieldsLists: [])
            }
        }
        if pagePolicy.scriptKey != installedScriptKey { installMediaScript() }
    }

    /// The values of the page being shown: zoom with the text size, and the smallest text.
    private func applyPageValues() {
        guard appearance != nil else { return }
        let policy = appearance?.policy(for: webView.url) ?? pagePolicy
        var scale = policy.pageZoom
        if let zoomOverride, let settings = appearance?.settings { scale = settings.pageScale(zoomPercent: zoomOverride) }
        if abs(webView.pageZoom - scale) > 0.001 { webView.pageZoom = scale }
        webPreferences.minimumFontSize = policy.minimumFontSize
    }

    // MARK: WKUIDelegate

    /// A link with `target=_blank` or a window the page opened after a click: opened as a tab
    /// (the page cannot script it, as it could a real window), unless the site's choice or
    /// Shields says no.
    public func webView(
        _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        guard let url = navigationAction.request.url, url.scheme == "http" || url.scheme == "https" else {
            return nil
        }
        let opener = webView.url
        let policy = appearance?.policy(for: opener) ?? pagePolicy
        switch policy.popups {
        case .allow:
            onOpenWindow?(url, opener)
        case .block:
            onBlockedPopup?(url, opener)
        case .shieldsDecide:
            // WebKit lets only windows the user asked for (a click) reach this point, unless
            // the site allows script popups, so this is a gesture.
            // An iframe of another site opening a tab (a hoster's player, an ad) is judged by
            // its own address, as on Linux.
            let source = navigationAction.sourceFrame
            let frame = source.isMainFrame ? nil : source.request.url
            let allowed =
                shields?.engine?.allowPopup(opener: opener, frame: frame, url: url, userGesture: true) ?? true
            if allowed { onOpenWindow?(url, opener) } else { onBlockedPopup?(url, opener) }
        }
        return nil
    }

    /// The camera and the microphone: the site's remembered answer, else the default of
    /// Settings; "ask" is the system's own prompt.
    public func webView(
        _ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
        initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
        decisionHandler: @escaping (WKPermissionDecision) -> Void
    ) {
        let address = "\(origin.protocol)://\(origin.host)" + (origin.port > 0 ? ":\(origin.port)" : "")
        let policy = appearance?.policy(forSite: SiteHost.key(of: address)) ?? PagePolicy()
        let wantsCamera = type == .camera || type == .cameraAndMicrophone
        let wantsMicrophone = type == .microphone || type == .cameraAndMicrophone
        switch MediaCaptureDecision.decide(camera: wantsCamera, microphone: wantsMicrophone, policy: policy) {
        case .allow: decisionHandler(.grant)
        case .deny: decisionHandler(.deny)
        case .ask: decisionHandler(.prompt)
        }
    }

    // MARK: Downloads

    /// A response that is a file rather than a page (an attachment, a type WebKit cannot show,
    /// a PDF while `pdf.viewer` says Download) becomes a download.
    public func webView(
        _ webView: WKWebView, decidePolicyFor navigationResponse: WKNavigationResponse,
        decisionHandler: @escaping (WKNavigationResponsePolicy) -> Void
    ) {
        guard let downloads else {
            decisionHandler(.allow)
            return
        }
        let response = navigationResponse.response
        let header = (response as? HTTPURLResponse)?.value(forHTTPHeaderField: "Content-Disposition")
        let save = DownloadDecision.shouldDownload(
            mimeType: response.mimeType, contentDisposition: header,
            canShowMIMEType: navigationResponse.canShowMIMEType, isMainFrame: navigationResponse.isForMainFrame,
            pdfAsDownload: downloads.settings.pdfAsDownload)
        decisionHandler(save ? .download : .allow)
    }

    public func webView(
        _ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload
    ) {
        downloads?.adopt(download, pageURL: webView.url)
    }

    public func webView(
        _ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload
    ) {
        downloads?.adopt(download, pageURL: webView.url)
    }

    // MARK: Media (the tab's speaker and Mute Tab)

    /// The name of the media script's message handler.
    private static let mediaHandler = "axionMedia"

    /// (Re)installs the page scripts (media, Shields) for documents loaded from now on, with the
    /// current flags.
    private func installMediaScript() {
        contentController.removeAllUserScripts()
        contentController.addUserScript(
            WKUserScript(
                source: Self.mediaScript(
                    muted: muted, inline: Self.playsInlineOnly, reportsVideo: reportsVideo,
                    reportInterval: videoReportInterval),
                injectionTime: .atDocumentStart,
                forMainFrameOnly: false, in: mediaWorld))
        contentController.addUserScript(
            WKUserScript(
                source: Self.contextScript, injectionTime: .atDocumentStart, forMainFrameOnly: false,
                in: mediaWorld))
        // Shields' scripts exist only while Shields is on for the site the tab is going to.
        for script in shieldsSession?.userScripts() ?? [] {
            contentController.addUserScript(script)
        }
        // The settings' scripts: Global Privacy Control, and a blocked geolocation.
        installedScriptKey = pagePolicy.scriptKey
        // (Hosts without settings, in tests, add none.)
        if appearance != nil, pagePolicy.sendsGPC {
            contentController.addUserScript(
                WKUserScript(
                    source: PagePolicyScripts.globalPrivacyControl, injectionTime: .atDocumentStart,
                    forMainFrameOnly: false))
        }
        if appearance != nil, pagePolicy.location == .deny {
            contentController.addUserScript(
                WKUserScript(
                    source: PagePolicyScripts.denyGeolocation, injectionTime: .atDocumentStart,
                    forMainFrameOnly: false))
        }
        if let source = reader?.pageScript {
            // Top-level documents only; its own world, so the page cannot call the handler.
            contentController.addUserScript(
                WKUserScript(
                    source: source, injectionTime: .atDocumentStart, forMainFrameOnly: true, in: readerWorld))
        }
        if let source = translatePageScript {
            contentController.addUserScript(
                WKUserScript(
                    source: PageTranslationController.shim + "\n" + source, injectionTime: .atDocumentStart,
                    forMainFrameOnly: true, in: translateWorld))
        }
        if let autofill {
            contentController.addUserScript(
                WKUserScript(
                    source: autofill.pageScript(), injectionTime: .atDocumentStart,
                    forMainFrameOnly: true, in: autofillWorld))
        }
    }

    // MARK: AutoFill

    public var autofillURL: URL? { webView.url }

    /// Runs a fill script in the page's main frame, in the autofill world (invisible to the
    /// page's scripts). The script holds a password: it is not kept.
    public func runAutofillScript(_ script: String) {
        webView.evaluateJavaScript(script, in: nil, in: autofillWorld, completionHandler: nil)
    }

    /// A message of the autofill script (WebKit delivers it on the main thread).
    fileprivate func autofillMessage(_ message: WKScriptMessage) {
        autofill?.receive(
            tab: autofillTab, url: webView.url, body: message.body, isMainFrame: message.frameInfo.isMainFrame,
            frameHost: message.frameInfo.securityOrigin.host)
    }

    /// Any of the host's script messages (the media script's or the context menu script's).
    fileprivate func scriptMessage(_ message: WKScriptMessage) {
        if message.name == Self.contextHandler {
            contextMessage(message)
        } else {
            mediaMessage(message)
        }
    }

    /// A message of the media script: `hello` (a new document), `audible` (changed), `gone`
    /// (the document was left).
    fileprivate func mediaMessage(_ message: WKScriptMessage) {
        guard let body = message.body as? [String: Any], let token = body["token"] as? String else { return }
        if let video = body["video"] {
            if let report = PageVideoReport.parse(video) { onVideoReport?(report) }
            return
        }
        if body["gone"] as? Bool == true {
            mediaFrames[token] = nil
            audibleFrames.remove(token)
            mediaReports[token] = nil
        } else {
            mediaFrames[token] = message.frameInfo
            if body["hello"] as? Bool == true, reportsVideo {
                webView.evaluateJavaScript(
                    "window.__axionMedia && window.__axionMedia.setReportVideo(true); 0", in: message.frameInfo,
                    in: mediaWorld, completionHandler: nil)
            }
            if body["hello"] as? Bool == true, muted {
                webView.evaluateJavaScript(
                    "window.__axionMedia && window.__axionMedia.setMuted(true); 0", in: message.frameInfo,
                    in: mediaWorld, completionHandler: nil)
            }
            if let audible = body["audible"] as? Bool {
                if audible { audibleFrames.insert(token) } else { audibleFrames.remove(token) }
            }
            // `medias` is the frame's playable elements (an empty list when it has none).
            if body.keys.contains("medias") { mediaReports[token] = PageMedia.parseList(body["medias"]) }
        }
        publish(finished: false)
    }

    /// Runs `call` in every frame that runs the media script.
    private func pushToMediaFrames(_ call: String) {
        for frame in mediaFrames.values {
            webView.evaluateJavaScript(call, in: frame, in: mediaWorld, completionHandler: nil)
        }
    }

    /// The page's main video as it is right now (the longest one over every frame, marked final):
    /// asked before the tab closes, so the position is saved. nil: the page has none.
    public func currentVideoReport(completion: @escaping @MainActor (PageVideoReport?) -> Void) {
        let frames = Array(mediaFrames.values)
        guard !frames.isEmpty else {
            completion(nil)
            return
        }
        var pending = frames.count
        var best: PageVideoReport?
        for frame in frames {
            webView.evaluateJavaScript(
                "window.__axionMedia ? window.__axionMedia.snapshot() : null", in: frame, in: mediaWorld
            ) { result in
                MainActor.assumeIsolated {
                    if case .success(let value) = result, var report = PageVideoReport.parse(value) {
                        report.isFinal = true
                        if report.duration > (best?.duration ?? 0) { best = report }
                    }
                    pending -= 1
                    if pending == 0 { completion(best) }
                }
            }
        }
    }

    /// The pictures the page offers for itself (`og:image`, `twitter:image`), absolute addresses.
    public func pageImages(completion: @escaping @MainActor ([String]) -> Void) {
        webView.evaluateJavaScript(PlaylistThumbnailSource.pageImagesScript) { result, _ in
            let images = PlaylistThumbnailSource.parsePageImages(result)
            MainActor.assumeIsolated { completion(images) }
        }
    }

    /// Moves the page's longest video or audio to `seconds` (resuming a Playlist item).
    public func seekMedia(to seconds: TimeInterval) {
        guard seconds.isFinite, seconds >= 0 else { return }
        pushToMediaFrames("window.__axionMedia && window.__axionMedia.seek(\(seconds)); 0")
    }

    /// The media script (one run per document and frame, in the `axion-media` world).
    private static func mediaScript(
        muted: Bool, inline: Bool, reportsVideo: Bool, reportInterval: TimeInterval
    ) -> String {
        """
        (() => {
          if (window.__axionMedia) { return; }
          const token = Math.random().toString(36).slice(2) + Date.now().toString(36);
          const forced = new WeakSet();
          let muted = \(muted);
          const inline = \(inline);
          let reportVideo = \(reportsVideo);
          const reportMs = \(Int((reportInterval * 1000).rounded()));
          let audible = false;
          let observer = null;
          let pending = false;
          const post = (body) => {
            try { window.webkit.messageHandlers.\(mediaHandler).postMessage(body); } catch (e) {}
          };
          const mediaElements = () => Array.from(document.querySelectorAll('audio, video'));
          const isAudible = (m) => !m.paused && !m.ended && m.volume > 0 && (!m.muted || forced.has(m));
          const report = () => {
            pending = false;
            const now = mediaElements().some(isAudible);
            if (now !== audible) { audible = now; post({token: token, audible: now}); }
          };
          let lastMedia = '';
          // What names an element: its aria-label, its figure's caption, or the first heading
          // in the closest few ancestors.
          const clean = (text) => (text || '').replace(/\\s+/g, ' ').trim().slice(0, 120);
          const nameOf = (m) => {
            const aria = clean(m.getAttribute('aria-label'));
            if (aria) { return aria; }
            const figure = m.closest('figure');
            const caption = figure ? clean((figure.querySelector('figcaption') || {}).textContent) : '';
            if (caption) { return caption; }
            let node = m.parentElement;
            for (let i = 0; node && i < 4; i++, node = node.parentElement) {
              const h = node.querySelector('h1, h2, h3, h4, h5, h6');
              const text = h ? clean(h.textContent) : '';
              if (text) { return text; }
            }
            return '';
          };
          // The frame's playable elements (a web address, a finite length), each address once,
          // the playing ones first, at most \(PageMedia.maxCandidates).
          const pickMedia = () => {
            const found = [];
            const seen = new Set();
            for (const m of mediaElements()) {
              const src = m.currentSrc || m.src || '';
              const d = m.duration;
              if (!/^https?:/i.test(src) || !isFinite(d) || d <= 0 || seen.has(src)) { continue; }
              seen.add(src);
              found.push({
                src: src, duration: d, title: m.getAttribute('title') || '', poster: m.poster || '',
                playing: !m.paused && !m.ended, heading: nameOf(m)
              });
            }
            return found.filter((x) => x.playing).concat(found.filter((x) => !x.playing)).slice(0, \(PageMedia.maxCandidates));
          };
          const reportMedia = () => {
            const media = pickMedia();
            const key = JSON.stringify(media);
            if (key !== lastMedia) { lastMedia = key; post({token: token, medias: media}); }
          };
          const schedule = () => { if (!pending) { pending = true; setTimeout(() => { report(); reportMedia(); }, 0); } };
          const silence = (m) => { if (!m.muted) { forced.add(m); m.muted = true; } };
          const silenceIn = (node) => {
            if (node instanceof HTMLMediaElement) { silence(node); }
            else if (node.querySelectorAll) { node.querySelectorAll('audio, video').forEach(silence); }
          };
          const setMuted = (flag) => {
            muted = flag;
            if (flag) {
              mediaElements().forEach(silence);
              if (!observer && window.MutationObserver) {
                observer = new MutationObserver((records) => {
                  for (const record of records) { record.addedNodes.forEach(silenceIn); }
                });
                observer.observe(document, {childList: true, subtree: true});
              }
            } else {
              if (observer) { observer.disconnect(); observer = null; }
              mediaElements().forEach((m) => {
                if (forced.has(m)) { forced.delete(m); m.muted = false; }
              });
            }
            schedule();
          };
          // iPhone: a video without `playsinline` goes fullscreen when played, whatever the web
          // view allows; the attribute keeps it in the page (the fullscreen button still works).
          const keepInline = (node) => {
            if (node instanceof HTMLVideoElement) {
              node.setAttribute('playsinline', '');
              node.setAttribute('webkit-playsinline', '');
            } else if (node.querySelectorAll) {
              node.querySelectorAll('video').forEach(keepInline);
            }
          };
          if (inline) {
            keepInline(document);
            if (window.MutationObserver) {
              new MutationObserver((records) => {
                for (const record of records) { record.addedNodes.forEach(keepInline); }
              }).observe(document, {childList: true, subtree: true});
            }
          }
          const onMediaEvent = (event) => {
            const m = event.target;
            if (inline) { keepInline(m); }
            if (muted && m instanceof HTMLMediaElement) { silence(m); }
            schedule();
          };
          for (const type of ['loadstart', 'loadedmetadata', 'durationchange', 'play', 'playing', 'pause', 'ended', 'emptied', 'volumechange']) {
            document.addEventListener(type, onMediaEvent, true);
          }
          // The playing video's position and end, for the Playlist (only while asked for).
          let lastVideoPost = 0;
          const onVideoEvent = (event) => {
            const m = event.target;
            if (!reportVideo || !(m instanceof HTMLMediaElement) || !isFinite(m.duration) || m.duration <= 0) { return; }
            // The pause that comes with the end is not reported: the end is (once).
            if (event.type === 'pause' && m.ended) { return; }
            const now = Date.now();
            if (event.type === 'timeupdate' && now - lastVideoPost < reportMs) { return; }
            lastVideoPost = now;
            post({token: token, video: {
              src: m.currentSrc || m.src || '', currentTime: m.currentTime, duration: m.duration,
              ended: event.type === 'ended'
            }});
          };
          for (const type of ['loadedmetadata', 'durationchange', 'pause', 'ended', 'timeupdate']) {
            document.addEventListener(type, onVideoEvent, true);
          }
          const mainVideo = () => {
            let best = null;
            for (const m of mediaElements()) {
              if (isFinite(m.duration) && m.duration > 0 && (!best || m.duration > best.duration)) { best = m; }
            }
            return best;
          };
          const seek = (seconds) => {
            const best = mainVideo();
            if (best) { best.currentTime = Math.max(0, Math.min(seconds, best.duration - 1)); }
          };
          const snapshot = () => {
            const m = mainVideo();
            if (!m) { return null; }
            return {
              src: m.currentSrc || m.src || '', currentTime: m.currentTime, duration: m.duration, ended: m.ended
            };
          };
          window.addEventListener('pagehide', () => {
            audible = false;
            // The page is left: the video's last position, for the Playlist.
            const last = reportVideo ? snapshot() : null;
            if (last) { post({token: token, video: Object.assign(last, {ended: false, final: true})}); }
            post({token: token, gone: true});
          });
          window.addEventListener('pageshow', (event) => {
            if (event.persisted) { post({token: token, hello: true}); schedule(); }
          });
          // Elements that were ready before the script saw their events.
          window.addEventListener('load', () => { setTimeout(schedule, 500); });
          window.__axionMedia = {
            setMuted: setMuted, seek: seek, snapshot: snapshot, setReportVideo: (flag) => { reportVideo = flag; }
          };
          post({token: token, hello: true});
          if (muted) { setMuted(true); }
        })();
        """
    }
}

/// Forwards the page scripts' messages to the host without keeping it alive (a
/// `WKUserContentController` holds its handlers strongly, and the host holds the web view).
private final class MediaMessageProxy: NSObject, WKScriptMessageHandler {
    private weak var host: WebKitPageHost?

    init(host: WebKitPageHost) {
        self.host = host
    }

    func userContentController(
        _ userContentController: WKUserContentController, didReceive message: WKScriptMessage
    ) {
        // WebKit delivers script messages on the main thread.
        MainActor.assumeIsolated {
            guard let host = self.host else { return }
            host.scriptMessage(message)
        }
    }
}

/// What the page autofill needs of a tab's page: its address and a way to run a fill script.
@MainActor
public protocol AutofillHost: AnyObject {
    /// The web view's own address (never one the page claims).
    var autofillURL: URL? { get }
    /// Runs a fill script in the main frame, in the autofill world only.
    func runAutofillScript(_ script: String)
}

/// Forwards the autofill script's messages to its host without keeping it alive.
private final class AutofillMessageProxy: NSObject, WKScriptMessageHandler {
    private weak var host: WebKitPageHost?

    init(host: WebKitPageHost) {
        self.host = host
    }

    func userContentController(
        _ userContentController: WKUserContentController, didReceive message: WKScriptMessage
    ) {
        MainActor.assumeIsolated {
            guard let host = self.host else { return }
            host.autofillMessage(message)
        }
    }
}

/// The web view. On macOS it tells the host when a context menu is about to open, so the host
/// can add its items.
final class AxionWKWebView: WKWebView {
    #if os(macOS)
        var onWillOpenMenu: ((NSMenu) -> Void)?

        override func willOpenMenu(_ menu: NSMenu, with event: NSEvent) {
            super.willOpenMenu(menu, with: event)
            onWillOpenMenu?(menu)
        }
    #endif
}

// MARK: WKUIDelegate (WebKit calls these on the main thread)

extension WebKitPageHost {
    /// The page's host, the title of its dialogs.
    private static func dialogHost(_ frame: WKFrameInfo) -> String {
        frame.request.url?.host ?? frame.securityOrigin.host
    }

    public func webView(
        _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping () -> Void
    ) {
        dialogs.present(kind: .alert, message: message, host: Self.dialogHost(frame)) { _ in
            completionHandler()
        }
    }

    public func webView(
        _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping (Bool) -> Void
    ) {
        dialogs.present(kind: .confirm, message: message, host: Self.dialogHost(frame)) { answer in
            completionHandler(answer == .ok)
        }
    }

    public func webView(
        _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String,
        defaultText: String?, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping (String?) -> Void
    ) {
        dialogs.present(
            kind: .prompt(defaultText: defaultText ?? ""), message: prompt, host: Self.dialogHost(frame)
        ) { answer in
            if case .text(let text) = answer {
                completionHandler(text)
            } else {
                completionHandler(nil)
            }
        }
    }

    /// `window.close()` (WebKit only asks for windows a script opened; the tab closes).
    public func webViewDidClose(_ webView: WKWebView) {
        onCloseRequest?()
    }

    /// Device motion and orientation (`DeviceMotionEvent.requestPermission()`): the user is asked.
    public func webView(
        _ webView: WKWebView, requestDeviceOrientationAndMotionPermissionFor origin: WKSecurityOrigin,
        initiatedByFrame frame: WKFrameInfo, decisionHandler: @escaping (WKPermissionDecision) -> Void
    ) {
        let t = Self.localizer
        dialogs.present(
            kind: .permission, message: t("This site wants to use your device's motion and orientation."),
            host: origin.host
        ) { answer in
            decisionHandler(answer == .ok ? .grant : .deny)
        }
    }

    #if os(macOS)
        /// `<input type=file>`: the open panel (several files and folders when the page allows).
        /// On iOS WebKit shows its own picker (photos, camera, files) and needs no delegate.
        public func webView(
            _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
            initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping ([URL]?) -> Void
        ) {
            let panel = NSOpenPanel()
            panel.canChooseFiles = true
            panel.canChooseDirectories = parameters.allowsDirectories
            panel.allowsMultipleSelection = parameters.allowsMultipleSelection
            let finish: (NSApplication.ModalResponse) -> Void = { response in
                completionHandler(response == .OK ? panel.urls : nil)
            }
            if let window = webView.window {
                panel.beginSheetModal(for: window, completionHandler: finish)
            } else {
                panel.begin(completionHandler: finish)
            }
        }
    #endif
}

// MARK: Context menus (links and images)

extension WebKitPageHost {
    static let contextHandler = "axionContext"

    /// Reports the link and the image under a context click (`contextmenu` comes before the
    /// menu opens; the capture phase sees it first).
    static let contextScript = """
        (() => {
          if (window.__axionContext) { return; }
          window.__axionContext = true;
          document.addEventListener('contextmenu', (event) => {
            const node = event.target;
            if (!node || !node.closest) { return; }
            const link = node.closest('a[href]');
            const image = node.closest('img');
            const video = node.closest('video');
            try {
              window.webkit.messageHandlers.\(contextHandler).postMessage({
                link: link ? String(link.href) : null,
                image: image ? String(image.currentSrc || image.src || '') : null,
                video: video ? String(video.currentSrc || video.src || '') : null
              });
            } catch (e) {}
          }, true);
          // iOS fires no `contextmenu` for a long press: the video under the finger is noted at
          // the touch (an overlay may cover it, so the whole stack at that point is searched).
          document.addEventListener('touchstart', (event) => {
            const touch = event.touches && event.touches[0];
            if (!touch || !document.elementsFromPoint) { return; }
            const video = document.elementsFromPoint(touch.clientX, touch.clientY)
              .find((node) => node instanceof HTMLVideoElement);
            try {
              window.webkit.messageHandlers.\(contextHandler).postMessage({
                touchVideo: video ? String(video.currentSrc || video.src || '') : ''
              });
            } catch (e) {}
          }, {capture: true, passive: true});
        })();
        """

    func contextMessage(_ message: WKScriptMessage) {
        guard let body = message.body as? [String: Any] else { return }
        if let touched = body["touchVideo"] as? String {
            lastTouchVideo = (touched.isEmpty ? nil : URL(string: touched), Date())
            return
        }
        let link = (body["link"] as? String).flatMap(URL.init(string:))
        let image = (body["image"] as? String).flatMap { $0.isEmpty ? nil : URL(string: $0) }
        let video = (body["video"] as? String).flatMap { $0.isEmpty ? nil : URL(string: $0) }
        lastContext = (link: link, image: image, video: video, at: Date())
    }

    /// The last context click, if it was a moment ago (a stale one belongs to another menu).
    var freshContext: (link: URL?, image: URL?, video: URL?)? {
        guard let context = lastContext, Date().timeIntervalSince(context.at) < 5 else { return nil }
        return (context.link, context.image, context.video)
    }

    /// The video under the last touch, if it was a moment ago (a long press takes a while, but
    /// an old touch belongs to something else).
    var freshTouchVideo: URL? {
        guard let touch = lastTouchVideo, Date().timeIntervalSince(touch.at) < 10 else { return nil }
        return touch.url
    }

    /// The video's own address, when it is one the Playlist can keep (http or https).
    static func playlistVideo(_ url: URL?) -> URL? {
        isWebURL(url) ? url : nil
    }

    /// iPhone and iPad play a video inline unless the page asks for fullscreen (see the media
    /// script's `playsinline` safety net); the Mac has no such rule.
    static var playsInlineOnly: Bool {
        #if os(iOS)
            return true
        #else
            return false
        #endif
    }

    /// Only web links are offered (not `javascript:` or `mailto:` links).
    static func isWebURL(_ url: URL?) -> Bool {
        guard let scheme = url?.scheme?.lowercased() else { return false }
        return scheme == "http" || scheme == "https"
    }
}

#if os(macOS)
    /// A menu item's action as a closure.
    final class MenuAction: NSObject {
        let run: () -> Void

        init(_ run: @escaping () -> Void) {
            self.run = run
        }

        @objc func fire() {
            run()
        }
    }

    extension WebKitPageHost {
        /// Adds Axion's items to the page's context menu: links open in a new tab or in the
        /// background (WebKit's own "Open Link in New Window" is replaced), can be shared, and
        /// images can be saved to Downloads.
        func extendContextMenu(_ menu: NSMenu) {
            menuActions = []
            guard let context = freshContext else { return }
            let t = Self.localizer
            var added: [NSMenuItem] = []
            func item(_ title: String, _ run: @escaping () -> Void) -> NSMenuItem {
                let action = MenuAction(run)
                menuActions.append(action)
                let item = NSMenuItem(title: title, action: #selector(MenuAction.fire), keyEquivalent: "")
                item.target = action
                return item
            }
            if let link = context.link, Self.isWebURL(link) {
                added.append(item(t("Open Link in New Tab")) { [weak self] in self?.onOpenInNewTab?(link, false) })
                added.append(
                    item(t("Open Link in Background")) { [weak self] in self?.onOpenInNewTab?(link, true) })
                if !menu.items.contains(where: { $0.identifier?.rawValue == "WKMenuItemIdentifierCopyLink" }) {
                    added.append(
                        item(t("Copy Link")) {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(link.absoluteString, forType: .string)
                        })
                }
                added.append(item(t("Share Link")) { [weak self] in self?.share(link) })
            }
            if let image = context.image, image.scheme != "blob" {
                added.append(item(t("Save Image to Downloads")) { [weak self] in self?.saveImage(image) })
            }
            if let video = Self.playlistVideo(context.video) {
                added.append(
                    item(t("Add Video to Playlist")) { [weak self] in self?.onAddVideoToPlaylist?(video) })
            }
            guard !added.isEmpty else { return }
            // WebKit's "Open Link in New Window" goes (our items take its place); the rest stays.
            var index = 0
            if let position = menu.items.firstIndex(where: {
                $0.identifier?.rawValue == "WKMenuItemIdentifierOpenLinkInNewWindow"
            }) {
                menu.removeItem(at: position)
                index = position
            }
            for new in added {
                menu.insertItem(new, at: min(index, menu.items.count))
                index += 1
            }
        }

        private func share(_ url: URL) {
            let picker = NSSharingServicePicker(items: [url])
            let bounds = webView.bounds
            picker.show(
                relativeTo: NSRect(x: bounds.midX, y: bounds.midY, width: 1, height: 1), of: webView,
                preferredEdge: .minY)
        }

        /// Downloads the image (with the page as referrer) into the Downloads folder under a name
        /// that is not taken, and shows it in Finder.
        private func saveImage(_ url: URL) {
            var request = URLRequest(url: url)
            if let page = webView.url { request.setValue(page.absoluteString, forHTTPHeaderField: "Referer") }
            Task { @MainActor in
                do {
                    let (data, response) = try await URLSession.shared.data(for: request)
                    let folder = try FileManager.default.url(
                        for: .downloadsDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
                    let name = Self.imageFileName(url: url, suggested: response.suggestedFilename)
                    let target = Self.uniqueFile(named: name, in: folder)
                    try data.write(to: target)
                    NSWorkspace.shared.activateFileViewerSelecting([target])
                } catch {
                    NSSound.beep()
                }
            }
        }
    }
#else
    extension WebKitPageHost {
        /// The long-press menu of a link: Open, Open in New Tab / Background, Copy Link, Share
        /// (everything else keeps WebKit's own menu).
        public func webView(
            _ webView: WKWebView, contextMenuConfigurationFor elementInfo: WKContextMenuElementInfo,
            completionHandler: @escaping (UIContextMenuConfiguration?) -> Void
        ) {
            let t = Self.localizer
            let videoURL = Self.playlistVideo(freshTouchVideo)
            let videoAction = UIAction(
                title: t("Add Video to Playlist"), image: UIImage(systemName: "text.badge.plus")
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    if let videoURL { self?.onAddVideoToPlaylist?(videoURL) }
                }
            }
            guard let link = elementInfo.linkURL, Self.isWebURL(link) else {
                // A video without a link: only the Playlist item (a menu of its own).
                guard videoURL != nil else {
                    completionHandler(nil)
                    return
                }
                completionHandler(
                    UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { _ in
                        UIMenu(children: [videoAction])
                    })
                return
            }
            let configuration = UIContextMenuConfiguration(identifier: nil, previewProvider: nil) {
                [weak self] _ in
                var items: [UIMenuElement] = [
                    UIAction(title: t("Open"), image: UIImage(systemName: "safari")) { _ in
                        MainActor.assumeIsolated { self?.load(link) }
                    },
                    UIAction(title: t("Open in New Tab"), image: UIImage(systemName: "plus.square.on.square")) { _ in
                        MainActor.assumeIsolated { self?.onOpenInNewTab?(link, false) }
                    },
                    UIAction(title: t("Open in Background"), image: UIImage(systemName: "square.on.square")) { _ in
                        MainActor.assumeIsolated { self?.onOpenInNewTab?(link, true) }
                    },
                    UIAction(title: t("Copy Link"), image: UIImage(systemName: "doc.on.doc")) { _ in
                        UIPasteboard.general.url = link
                    },
                    UIAction(title: t("Share"), image: UIImage(systemName: "square.and.arrow.up")) { _ in
                        MainActor.assumeIsolated { self?.share(link) }
                    },
                ]
                if videoURL != nil { items.append(videoAction) }
                return UIMenu(children: items)
            }
            completionHandler(configuration)
        }

        private func share(_ url: URL) {
            guard var top = webView.window?.rootViewController else { return }
            while let presented = top.presentedViewController { top = presented }
            let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
            // The iPad shows it as a popover.
            sheet.popoverPresentationController?.sourceView = webView
            sheet.popoverPresentationController?.sourceRect = CGRect(
                x: webView.bounds.midX, y: webView.bounds.midY, width: 1, height: 1)
            top.present(sheet, animated: true)
        }
    }
#endif

extension WebKitPageHost {
    /// The name for a saved image: the server's suggestion, else the address's last part, else
    /// `image` (with `.jpg` when it has no extension).
    public nonisolated static func imageFileName(url: URL, suggested: String?) -> String {
        // The last path component of an address without a path is "/" (no file name).
        let last = url.lastPathComponent == "/" ? "" : url.lastPathComponent
        var name = (suggested?.isEmpty == false ? suggested : nil) ?? last
        name = name.replacingOccurrences(of: "/", with: "-")
        if name.isEmpty || name == "." { name = "image" }
        if (name as NSString).pathExtension.isEmpty { name += ".jpg" }
        return name
    }

    /// `name` in `folder`, or `name 2`, `name 3`... when the file exists.
    public nonisolated static func uniqueFile(named name: String, in folder: URL) -> URL {
        let files = FileManager.default
        var candidate = folder.appendingPathComponent(name)
        let base = (name as NSString).deletingPathExtension
        let ext = (name as NSString).pathExtension
        var number = 2
        while files.fileExists(atPath: candidate.path) {
            candidate = folder.appendingPathComponent(ext.isEmpty ? "\(base) \(number)" : "\(base) \(number).\(ext)")
            number += 1
        }
        return candidate
    }
}

#if os(iOS)
    // MARK: The page's bottom edge colour (the iPhone's surface behind the bar)

    extension WebKitPageHost: PageEdgeHost {
        /// Asks for a sample: the first goes out at once, a burst becomes one trailing sample.
        fileprivate func requestEdgeSample() {
            switch edgeThrottle.request(now: Coalescing.now()) {
            case .now:
                sampleBottomEdge()
            case .planned:
                break
            case .after(let wait):
                edgeTask = Task { [weak self] in
                    try? await Task.sleep(for: .seconds(wait))
                    guard !Task.isCancelled else { return }
                    self?.sampleBottomEdge()
                }
            }
        }

        public func sampleBottomEdge() {
            edgeThrottle.sent(now: Coalescing.now())
            if edgeThrottle.isPlanned == false { edgeTask = nil }
            guard webView.url != nil else {
                onBottomEdgeColor?(nil)
                onTopEdgeColor?(nil)
                return
            }
            webView.evaluateJavaScript(PhoneSurface.sampleScript) { [weak self] result, _ in
                let raw = result as? String ?? ""
                MainActor.assumeIsolated { self?.edgeSampled(raw, top: false) }
            }
            webView.evaluateJavaScript(PhoneSurface.topSampleScript) { [weak self] result, _ in
                let raw = result as? String ?? ""
                MainActor.assumeIsolated { self?.edgeSampled(raw, top: true) }
            }
        }

        private func edgeSampled(_ raw: String, top: Bool) {
            let traits = webView.traitCollection
            let sampled = PageEdgeSamples.choose(PageEdgeSamples.parse(raw))
            let color = PageEdgeSamples.resolve(
                sampled: sampled,
                underPage: webView.underPageBackgroundColor.flatMap { EdgeRGB(uiColor: $0, traits: traits) },
                theme: webView.themeColor.flatMap { EdgeRGB(uiColor: $0, traits: traits) })
            if top {
                onTopEdgeColor?(color)
            } else {
                onBottomEdgeColor?(color)
            }
        }
    }

    extension EdgeRGB {
        /// An opaque UIKit colour, resolved for `traits` (dynamic colours); nil when translucent.
        init?(uiColor: UIColor, traits: UITraitCollection) {
            var red: CGFloat = 0
            var green: CGFloat = 0
            var blue: CGFloat = 0
            var alpha: CGFloat = 0
            guard uiColor.resolvedColor(with: traits).getRed(&red, green: &green, blue: &blue, alpha: &alpha),
                alpha >= 0.9
            else { return nil }
            self.init(
                red: Int((red * 255).rounded()), green: Int((green * 255).rounded()),
                blue: Int((blue * 255).rounded()))
        }
    }
#endif
