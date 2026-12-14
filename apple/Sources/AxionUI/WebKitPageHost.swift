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
