import AxionKit
import Foundation
import WebKit

/// STAND-IN: a `PageHost` on WKWebView so the skeleton app can browse. It is NOT the decision
/// for the macOS engine (CEF or WKWebView is open, docs/roadmap.md section 4). iOS/iPadOS will use
/// WKWebView for real.
///
/// Shields (`ShieldsController`): the tab has the content blocker lists of its site's level
/// (`applyShields()`, swapped in the navigation policy when the next page has another level),
/// tracking parameters are stripped from top-level links and ad redirects without a click are
/// refused there, and a reporter script tells which requests failed so the ones Shields is the
/// reason for are counted (see `ShieldsScripts`).
///
/// Audio (the tab's speaker and Mute Tab): WebKit's public API has no "audible" flag and no
/// per-view mute, so a script in an isolated content world (`axion-media`, invisible to the
/// page's own scripts) runs in every frame: it reports whether one of the frame's `<audio>` /
/// `<video>` elements plays with sound (not paused or ended, volume above 0, not muted by the
/// page) and, while the tab is muted, sets `muted` on every media element (new ones too, through
/// a MutationObserver that only runs while muted; the page unmuting one is undone). Not covered:
/// Web Audio and media elements that are never put into the document.
@MainActor
public final class WebKitPageHost: NSObject, PageHost, WKNavigationDelegate {
    private let webView: WKWebView
    private let contentController: WKUserContentController
    /// The isolated world of the media script and its message handler.
    private let mediaWorld = WKContentWorld.world(name: "axion-media")
    /// The tab is muted (the media script's flag in every frame and in new documents).
    private var muted = false
    /// The frames running the media script, by the token each one made for itself.
    private var mediaFrames: [String: WKFrameInfo] = [:]
    /// The frames (tokens) whose media play with sound.
    private var audibleFrames: Set<String> = []
    /// Shields (nil: none, e.g. in tests).
    private let shields: ShieldsController?
    /// The profile's downloads (nil: the page cannot download, e.g. in tests).
    private let downloads: DownloadsController?
    /// Names the event the page-world helper reports failures with (new for every host).
    private let shieldsToken = "axion-" + UUID().uuidString.replacingOccurrences(of: "-", with: "")
    /// The isolated world of the Shields reporter.
    private let shieldsWorld = WKContentWorld.world(name: "axion-shields")
    /// The level whose lists the tab has now (nil: none attached yet).
    private var attachedLevel: ShieldLevel?
    /// The generation of the lists the tab was last given (they may have been compiled since).
    private var attachedGeneration = -1
    /// What the current page has had blocked.
    private var pageCounter = ShieldsPageCounter()
    /// An address the app itself is loading (typed, bookmark, reload): not a page's redirect.
    private var browserLoad: URL?
    public private(set) var state = PageState()
    public var onChange: ((PageState, _ finished: Bool) -> Void)?
    public var onScroll: ((CGFloat) -> Void)?
    #if os(iOS)
        /// Watches the scroll view's offset (WebKit keeps its own scroll view delegate).
        private var scrollObservation: NSKeyValueObservation?
        /// Scrolls the app asked for (`scrollDown()`) count as the user's for a moment.
        private var programmaticScrollUntil = Date.distantPast
    #endif

    /// `persistent: false` (the default) keeps no website data: the stand-in must not leave
    /// cookies or caches behind.
    public init(
        persistent: Bool = false, shields: ShieldsController? = nil, downloads: DownloadsController? = nil
    ) {
        self.shields = shields
        self.downloads = downloads
        pageCounter = ShieldsPageCounter(maxHosts: shields?.settings.pageListMax ?? 64)
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = persistent ? .default() : .nonPersistent()
        contentController = WKUserContentController()
        configuration.userContentController = contentController
        webView = WKWebView(frame: .zero, configuration: configuration)
        super.init()
        // The proxy holds the host weakly (the controller keeps its handlers strongly).
        contentController.add(MediaMessageProxy(host: self), contentWorld: mediaWorld, name: Self.mediaHandler)
        contentController.add(
            ShieldsMessageProxy(host: self), contentWorld: shieldsWorld, name: ShieldsScripts.handler)
        installMediaScript()
        webView.navigationDelegate = self
        shields?.register(self)
        downloads?.attach(webView: webView)
        applyShields()
        #if os(macOS)
            webView.allowsMagnification = true
        #endif
        webView.allowsBackForwardNavigationGestures = true
        #if os(iOS)
            scrollObservation = webView.scrollView.observe(\.contentOffset, options: [.new]) {
                [weak self] scrollView, _ in
                // UIKit changes the offset on the main thread.
                MainActor.assumeIsolated {
                    self?.scrolled(scrollView)
                }
            }
        #endif
    }

    public var view: PlatformView { webView }

    public func load(_ url: URL) {
        browserLoad = url
        if url.isFileURL {
            webView.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
        } else {
            webView.load(URLRequest(url: url))
        }
        publish(finished: false)
    }

    public func goBack() { webView.goBack() }
    public func goForward() { webView.goForward() }
    public func reload() { webView.reload() }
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
            let userDriven = scrollView.isTracking || scrollView.isDragging || scrollView.isDecelerating
            guard userDriven || Date() < programmaticScrollUntil || offset < 1 else { return }
            onScroll?(offset)
        }
    #endif

    public func setObscuredBottom(_ inset: CGFloat) {
        #if os(iOS)
            let scrollView = webView.scrollView
            guard abs(scrollView.contentInset.bottom - inset) > 0.5 else { return }
            scrollView.contentInset.bottom = inset
            scrollView.verticalScrollIndicatorInsets.bottom = inset
        #endif
    }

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

    private func publish(finished: Bool) {
        let next = PageState(
            url: webView.url ?? state.url,
            title: webView.title ?? "",
            isLoading: webView.isLoading,
            canGoBack: webView.canGoBack,
            canGoForward: webView.canGoForward,
            isPlayingAudio: !audibleFrames.isEmpty,
            isMuted: muted, shieldsBlocked: pageCounter.blocked)
        guard next != state || finished else { return }
        state = next
        onChange?(next, finished)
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
        pageCounter = ShieldsPageCounter(maxHosts: shields?.settings.pageListMax ?? 64)
        publish(finished: false)
    }

    public func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        publish(finished: true)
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
        publish(finished: false)
    }

    // MARK: Shields

    public var shieldsBlockedHosts: [(host: String, count: Int)] { pageCounter.hosts }

    /// Gives the tab the lists of its current site's level (the page's, or the next one's when
    /// `url` is given). Lists take effect for loads after the change.
    func applyShields(for url: URL? = nil) {
        guard let shields, shields.isAvailable else { return }
        let level = shields.level(for: url ?? webView.url)
        shields.ensureCompiled(for: level)
        guard level != attachedLevel || attachedGeneration != shields.generation else { return }
        attachedLevel = level
        attachedGeneration = shields.generation
        contentController.removeAllContentRuleLists()
        for list in shields.ruleLists(for: level) {
            contentController.add(list)
        }
    }

    /// The Shields level changed for this tab's site: lists swapped, page reloaded to use them.
    public func reloadForShields() {
        applyShields()
        webView.reload()
    }

    /// A message of the reporter script: requests that failed. Those the lists would block are
    /// the page's blocked count, and join the lifetime counter.
    fileprivate func shieldsMessage(_ message: WKScriptMessage) {
        guard let shields, let engine = shields.engine, let page = webView.url else { return }
        let requests = ShieldsReport.parse(message.body)
        guard !requests.isEmpty else { return }
        let blocked = engine.classifyBlocked(pageURL: page, requests: requests)
        let added = pageCounter.add(blocked)
        guard added > 0 else { return }
        shields.record(added)
        publish(finished: false)
    }

    public func webView(
        _ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
        // `<a download>`, "Download Linked File" and blob: / data: links the page made: saved,
        // not shown. They bypass Shields' navigation rules (nothing is loaded into the tab).
        if downloads != nil, navigationAction.shouldPerformDownload {
            decisionHandler(.download)
            return
        }
        guard let shields, let engine = shields.engine, navigationAction.targetFrame?.isMainFrame == true,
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
        // Tracking parameters come off links and typed addresses: load the clean address instead
        // (it has nothing to strip, so this happens once).
        if settings.stripTrackingParameters, navigationAction.request.httpMethod == "GET",
            let clean = engine.strippedTracking(url)
        {
            decisionHandler(.cancel)
            webView.load(URLRequest(url: clean))
            return
        }
        decisionHandler(.allow)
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
                source: Self.mediaScript(muted: muted), injectionTime: .atDocumentStart,
                forMainFrameOnly: false, in: mediaWorld))
        // Failures are only reported while Shields is on for the tab (the lists are attached).
        if shields?.isAvailable == true {
            contentController.addUserScript(
                WKUserScript(
                    source: ShieldsScripts.reporter(token: shieldsToken), injectionTime: .atDocumentStart,
                    forMainFrameOnly: false, in: shieldsWorld))
            contentController.addUserScript(
                WKUserScript(
                    source: ShieldsScripts.pageHelper(token: shieldsToken), injectionTime: .atDocumentStart,
                    forMainFrameOnly: false, in: .page))
        }
    }

    /// A message of the media script: `hello` (a new document), `audible` (changed), `gone`
    /// (the document was left).
    fileprivate func mediaMessage(_ message: WKScriptMessage) {
        guard let body = message.body as? [String: Any], let token = body["token"] as? String else { return }
        if body["gone"] as? Bool == true {
            mediaFrames[token] = nil
            audibleFrames.remove(token)
        } else {
            mediaFrames[token] = message.frameInfo
            if body["hello"] as? Bool == true, muted {
                webView.evaluateJavaScript(
                    "window.__axionMedia && window.__axionMedia.setMuted(true); 0", in: message.frameInfo,
                    in: mediaWorld, completionHandler: nil)
            }
            if let audible = body["audible"] as? Bool {
                if audible { audibleFrames.insert(token) } else { audibleFrames.remove(token) }
            }
        }
        publish(finished: false)
    }

    /// The media script (one run per document and frame, in the `axion-media` world).
    private static func mediaScript(muted: Bool) -> String {
        """
        (() => {
          if (window.__axionMedia) { return; }
          const token = Math.random().toString(36).slice(2) + Date.now().toString(36);
          const forced = new WeakSet();
          let muted = \(muted);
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
          const schedule = () => { if (!pending) { pending = true; setTimeout(report, 0); } };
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
          const onMediaEvent = (event) => {
            const m = event.target;
            if (muted && m instanceof HTMLMediaElement) { silence(m); }
            schedule();
          };
          for (const type of ['loadstart', 'play', 'playing', 'pause', 'ended', 'emptied', 'volumechange']) {
            document.addEventListener(type, onMediaEvent, true);
          }
          window.addEventListener('pagehide', () => {
            audible = false;
            post({token: token, gone: true});
          });
          window.addEventListener('pageshow', (event) => {
            if (event.persisted) { post({token: token, hello: true}); schedule(); }
          });
          window.__axionMedia = {setMuted: setMuted};
          post({token: token, hello: true});
          if (muted) { setMuted(true); }
        })();
        """
    }
}

/// Forwards the Shields reporter's messages to its host (weakly, like the media proxy).
private final class ShieldsMessageProxy: NSObject, WKScriptMessageHandler {
    private weak var host: WebKitPageHost?

    init(host: WebKitPageHost) {
        self.host = host
    }

    func userContentController(
        _ userContentController: WKUserContentController, didReceive message: WKScriptMessage
    ) {
        // WebKit delivers script messages on the main thread.
        MainActor.assumeIsolated {
            self.host?.shieldsMessage(message)
        }
    }
}

/// Forwards the media script's messages to its host without keeping it alive (a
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
            host.mediaMessage(message)
        }
    }
}
