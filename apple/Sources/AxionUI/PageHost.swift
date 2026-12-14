import SwiftUI

#if os(macOS)
    import AppKit
    public typealias PlatformView = NSView
#else
    import UIKit
    public typealias PlatformView = UIView
#endif

/// The selected tab's content: the start page, or the page host's view.
public struct BrowserPageView: View {
    let model: BrowserModel

    public init(model: BrowserModel) {
        self.model = model
    }

    public var body: some View {
        if model.selectedTab?.isStartPage == false, let host = model.selectedHost {
            PageHostView(host: host)
        } else {
            StartPage(model: model)
        }
    }
}

/// What the page's state looks like to the chrome.
public struct PageState: Hashable, Sendable {
    public var url: URL?
    public var title: String
    public var isLoading: Bool
    public var canGoBack: Bool
    public var canGoForward: Bool

    public init(
        url: URL? = nil, title: String = "", isLoading: Bool = false, canGoBack: Bool = false,
        canGoForward: Bool = false
    ) {
        self.url = url
        self.title = title
        self.isLoading = isLoading
        self.canGoBack = canGoBack
        self.canGoForward = canGoForward
    }
}

/// One tab's web content, behind a protocol because the macOS engine is an open decision
/// (docs/roadmap.md section 4: CEF hosted in SwiftUI, or WKWebView). The chrome talks only to
/// this protocol; `WebKitPageHost` is the stand-in until the decision is made.
@MainActor
public protocol PageHost: AnyObject {
    /// The view that shows the page.
    var view: PlatformView { get }
    var state: PageState { get }
    /// Called on every change of `state`; `finished` is true when a navigation completed.
    var onChange: ((PageState, _ finished: Bool) -> Void)? { get set }
    /// Called while the page scrolls, with its vertical offset in points from the top (the
    /// iPhone's bottom bar minimizes while scrolling down).
    var onScroll: ((CGFloat) -> Void)? { get set }

    func load(_ url: URL)
    func goBack()
    func goForward()
    func reload()
    func stopLoading()
    /// Scrolls the page down by most of a screen (the `--scroll-demo` launch option).
    func scrollDown()
}

/// Shows a `PageHost`'s view. Switching tabs swaps the hosted view in place.
#if os(macOS)
    public struct PageHostView: NSViewRepresentable {
        let host: any PageHost

        public init(host: any PageHost) {
            self.host = host
        }

        public func makeNSView(context: Context) -> NSView {
            let container = NSView()
            attach(to: container)
            return container
        }

        public func updateNSView(_ container: NSView, context: Context) {
            if container.subviews.first !== host.view {
                attach(to: container)
            }
        }

        private func attach(to container: NSView) {
            container.subviews.forEach { $0.removeFromSuperview() }
            let page = host.view
            page.translatesAutoresizingMaskIntoConstraints = true
            page.frame = container.bounds
            page.autoresizingMask = [.width, .height]
            container.addSubview(page)
        }
    }
#else
    public struct PageHostView: UIViewRepresentable {
        let host: any PageHost

        public init(host: any PageHost) {
            self.host = host
        }

        public func makeUIView(context: Context) -> UIView {
            let container = UIView()
            attach(to: container)
            return container
        }

        public func updateUIView(_ container: UIView, context: Context) {
            if container.subviews.first !== host.view {
                attach(to: container)
            }
        }

        private func attach(to container: UIView) {
            container.subviews.forEach { $0.removeFromSuperview() }
            let page = host.view
            page.translatesAutoresizingMaskIntoConstraints = true
            page.frame = container.bounds
            page.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            container.addSubview(page)
        }
    }
#endif
