import AxionKit
import Foundation
import WebKit

/// STAND-IN: a `PageHost` on WKWebView so the skeleton app can browse. It is NOT the decision
/// for the macOS engine (CEF or WKWebView is open, docs/roadmap.md section 4) and has none of
/// Axion's Shields, request policy or media handling. iOS/iPadOS will use WKWebView for real.
@MainActor
public final class WebKitPageHost: NSObject, PageHost, WKNavigationDelegate {
    private let webView: WKWebView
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
        webView = WKWebView(frame: .zero, configuration: configuration)
        super.init()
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

    private func publish(finished: Bool) {
        let next = PageState(
            url: webView.url ?? state.url,
            title: webView.title ?? "",
            isLoading: webView.isLoading,
            canGoBack: webView.canGoBack,
            canGoForward: webView.canGoForward)
        guard next != state || finished else { return }
        state = next
        onChange?(next, finished)
    }

    // MARK: WKNavigationDelegate (WebKit calls these on the main thread)

    public func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        publish(finished: false)
    }

    public func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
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
}
