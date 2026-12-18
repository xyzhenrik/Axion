import AxionKit
import Foundation
import WebKit

/// STAND-IN: a `PageHost` on WKWebView so the skeleton app can browse. It is NOT the decision
/// for the macOS engine (CEF or WKWebView is open, docs/roadmap.md section 4) and has none of
/// Axion's Shields or request policy. iOS/iPadOS will use WKWebView for real.
///
/// Audio (the tab's speaker and Mute Tab): WebKit's public API has no "audible" flag and no
/// per-view mute, so a script in an isolated content world (`axion-media`, invisible to the
/// page's own scripts) runs in every frame: it reports whether one of the frame's `<audio>` /
/// `<video>` elements plays with sound (not paused or ended, volume above 0, not muted by the
/// page) and, while the tab is muted, sets `muted` on every media element (new ones too, through
/// a MutationObserver that only runs while muted; the page unmuting one is undone). Not covered:
/// Web Audio and media elements that are never put into the document.
///
/// Saved logins (AutoFill, see `AutofillController`): a second script in its own isolated world
/// (`axion-autofill`) runs in the top frame only, so frames of other origins are never looked at,
/// and reports through a message handler only that world can see. Fill scripts run in the same
/// world, so the page's own scripts can neither read the messages nor a password before it sits
/// in the field the user chose.
@MainActor
public final class WebKitPageHost: NSObject, PageHost, AutofillHost, WKNavigationDelegate {
    private let webView: WKWebView
    private let contentController: WKUserContentController
    /// The isolated world of the media script and its message handler.
    private let mediaWorld = WKContentWorld.world(name: "axion-media")
    /// The isolated world of the autofill script, its fill scripts and its message handler.
    private let autofillWorld = WKContentWorld.world(name: "axion-autofill")
    /// The profile's page autofill (nil: no autofill in this tab). Set before the first page.
    public var autofill: AutofillController? {
        didSet { installScripts() }
    }
    /// The id the autofill knows this tab by.
    public var autofillTab = ""
    /// The tab is muted (the media script's flag in every frame and in new documents).
    private var muted = false
    /// The frames running the media script, by the token each one made for itself.
    private var mediaFrames: [String: WKFrameInfo] = [:]
    /// The frames (tokens) whose media play with sound.
    private var audibleFrames: Set<String> = []
    public private(set) var state = PageState()
    public var onChange: ((PageState, _ finished: Bool) -> Void)?
    public var onScroll: ((CGFloat) -> Void)?
    #if os(iOS)
        /// Watches the scroll view's offset (WebKit keeps its own scroll view delegate).
        private var scrollObservation: NSKeyValueObservation?
    #endif

    /// `persistent: false` (the default) keeps no website data: the stand-in must not leave
    /// cookies or caches behind.
    public init(persistent: Bool = false) {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = persistent ? .default() : .nonPersistent()
        contentController = WKUserContentController()
        configuration.userContentController = contentController
        webView = WKWebView(frame: .zero, configuration: configuration)
        super.init()
        // The proxy holds the host weakly (the controller keeps its handlers strongly).
        contentController.add(MediaMessageProxy(host: self), contentWorld: mediaWorld, name: Self.mediaHandler)
        contentController.add(
            AutofillMessageProxy(host: self), contentWorld: autofillWorld, name: AutofillController.handlerName)
        installScripts()
        webView.navigationDelegate = self
        #if os(macOS)
            webView.allowsMagnification = true
        #endif
        webView.allowsBackForwardNavigationGestures = true
        #if os(iOS)
            scrollObservation = webView.scrollView.observe(\.contentOffset, options: [.new]) {
                [weak self] scrollView, _ in
                // UIKit changes the offset on the main thread.
                MainActor.assumeIsolated {
                    self?.onScroll?(scrollView.contentOffset.y + scrollView.adjustedContentInset.top)
                }
            }
        #endif
    }

    public var view: PlatformView { webView }

    public func load(_ url: URL) {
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
        installScripts()
        // ...and the frames that are there now get it at once.
        let call = "window.__axionMedia && window.__axionMedia.setMuted(\(muted)); 0"
        for frame in mediaFrames.values {
            webView.evaluateJavaScript(call, in: frame, in: mediaWorld, completionHandler: nil)
        }
        publish(finished: false)
    }

    public func scrollDown() {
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
            isMuted: muted)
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
        autofill?.navigated(tab: autofillTab, url: webView.url)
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

    // MARK: Media (the tab's speaker and Mute Tab)

    /// The name of the media script's message handler.
    private static let mediaHandler = "axionMedia"

    /// (Re)installs the user scripts for documents loaded from now on: the media script with the
    /// current flag, and the autofill script (top frame only) when the tab has an autofill.
    private func installScripts() {
        contentController.removeAllUserScripts()
        contentController.addUserScript(
            WKUserScript(
                source: Self.mediaScript(muted: muted), injectionTime: .atDocumentStart,
                forMainFrameOnly: false, in: mediaWorld))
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
