import AxionKit
import SwiftUI

#if os(macOS)
    import AppKit
    public typealias PlatformView = NSView
    public typealias PlatformImage = NSImage
    public typealias PlatformColor = NSColor
#else
    import UIKit
    public typealias PlatformView = UIView
    public typealias PlatformImage = UIImage
    public typealias PlatformColor = UIColor
#endif

extension Image {
    /// A SwiftUI image of a platform image (site icons, tab thumbnails).
    public init(platformImage: PlatformImage) {
        #if os(macOS)
            self.init(nsImage: platformImage)
        #else
            self.init(uiImage: platformImage)
        #endif
    }
}

/// The selected tab's content: the start page, or the page host's view. Behind it (covered,
/// never seen) the tab whose thumbnail is being made in the background
/// (`BrowserModel.backgroundRenderTab`): a web view draws only while it is in a window.
public struct BrowserPageView: View {
    let model: BrowserModel
    /// The iPhone's floating bottom bar: the page extends under it to the screen's bottom (and
    /// stays put when the keyboard rises) and keeps its own controls above `bottomBarHeight`
    /// points. nil: the page ends where the bar or the toolbar starts (the iPad, the Mac).
    let bottomBarHeight: CGFloat?

    public init(model: BrowserModel, bottomBarHeight: CGFloat? = nil) {
        self.model = model
        self.bottomBarHeight = bottomBarHeight
    }

    public var body: some View {
        if let bottomBarHeight {
            pages(bottomBarHeight: bottomBarHeight)
                .ignoresSafeArea(.keyboard)
        } else {
            pages(bottomBarHeight: nil)
        }
    }

    private func pages(bottomBarHeight: CGFloat?) -> some View {
        ZStack {
            if let host = model.backgroundRenderHost {
                PageHostView(host: host)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
            if model.selectedTab?.isStartPage == false, let host = model.selectedHost {
                if bottomBarHeight == nil {
                    PageHostView(host: host)
                } else {
                    // Under the bar: its scroll view keeps the last lines clear of it.
                    PageHostView(host: host)
                        .ignoresSafeArea(.container, edges: .bottom)
                }
            } else {
                // The start page scrolls under the bar; its Edit button stays above it.
                StartPage(model: model)
                    .safeAreaPadding(.bottom, bottomBarHeight ?? 0)
            }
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
    /// A media element of the page (or one of its frames) is playing with sound, muted by the
    /// tab or not (the tab's speaker shows while this or `isMuted` is true, as on the desktop).
    public var isPlayingAudio: Bool
    /// The tab is muted (`BrowserModel.toggleMute`): its media play without sound.
    public var isMuted: Bool
    /// Requests Shields blocked on the page (the lower bound it can recognise).
    public var shieldsBlocked: Int

    public init(
        url: URL? = nil, title: String = "", isLoading: Bool = false, canGoBack: Bool = false,
        canGoForward: Bool = false, isPlayingAudio: Bool = false, isMuted: Bool = false,
        shieldsBlocked: Int = 0
    ) {
        self.shieldsBlocked = shieldsBlocked
        self.url = url
        self.title = title
        self.isLoading = isLoading
        self.canGoBack = canGoBack
        self.canGoForward = canGoForward
        self.isPlayingAudio = isPlayingAudio
        self.isMuted = isMuted
    }
}

/// A tab's back/forward list: oldest first, `index` is the page shown.
public struct PageHistory: Hashable, Sendable {
    public var entries: [SessionHistoryEntry]
    public var index: Int

    public init(entries: [SessionHistoryEntry], index: Int) {
        self.entries = entries
        self.index = index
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
    /// Mutes or unmutes the page's media (every frame, and the documents it loads later).
    func setMuted(_ muted: Bool)
    /// Scrolls the page down by most of a screen (the `--scroll-demo` launch option).
    func scrollDown()
    /// The page extends under the iPhone's bottom bar: its content scrolls this far (points)
    /// above the bottom edge. Hosts without a scroll view ignore it.
    func setObscuredBottom(_ inset: CGFloat)
    /// The hosts Shields blocked on the page, most requests first.
    var shieldsBlockedHosts: [(host: String, count: Int)] { get }
    /// Loads the page again with the lists of its site's (new) Shields level.
    func reloadForShields()
    /// The colour the page draws behind its content (a tab card shows it until the page's
    /// picture is there); nil before the page has one.
    var pageBackgroundColor: PlatformColor? { get }
    /// Takes a picture of the top of the page, `width` points wide, for the tab overview. The
    /// request starts at once (before the caller changes what is shown); nil when the page is
    /// not drawn (never shown, no size) or the engine failed.
    func takeSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void)
    /// The icons the loaded page declares (`<link rel="icon">`, Apple touch icons).
    func iconLinks(completion: @escaping @MainActor ([FaviconLink]) -> Void)
    /// The back/forward list, for the saved session (nil before the first page).
    func navigationHistory() -> PageHistory?
    /// The engine's own state of the tab (its exact back/forward list and scroll position), for
    /// session restore; nil when there is none.
    func archivedState() -> Data?
    /// Puts back a state from `archivedState()` (in a host that has shown nothing yet); it loads
    /// the page shown. False when the engine did not take it (the caller loads the address).
    func restoreArchivedState(_ data: Data) -> Bool
}

extension PageHost {
    /// The hosts Shields blocked on the page, most requests first (none without Shields).
    public var shieldsBlockedHosts: [(host: String, count: Int)] { [] }

    /// Loads the page again with the lists of its site's (new) Shields level.
    public func reloadForShields() { reload() }

    public func setObscuredBottom(_ inset: CGFloat) {}

    public func navigationHistory() -> PageHistory? {
        guard let url = state.url else { return nil }
        return PageHistory(entries: [SessionHistoryEntry(url: url.absoluteString, title: state.title)], index: 0)
    }

    public func archivedState() -> Data? { nil }

    public func restoreArchivedState(_ data: Data) -> Bool { false }

    /// `takeSnapshot(width:completion:)` for async callers.
    public func snapshot(width: CGFloat) async -> PlatformImage? {
        await withCheckedContinuation { continuation in
            takeSnapshot(width: width) { image in
                continuation.resume(returning: image)
            }
        }
    }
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
