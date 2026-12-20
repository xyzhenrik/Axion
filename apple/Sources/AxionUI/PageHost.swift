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
    /// The iPhone's floating bottom bar: the start page extends to the screen's bottom and
    /// keeps its own controls above `bottomBarHeight` points, and the pages stay put when the
    /// keyboard rises. nil: the page ends where the bar or the toolbar starts (the iPad, the Mac).
    let bottomBarHeight: CGFloat?
    /// The iPhone's surface behind the bottom bar: web pages end this many points above the
    /// bottom edge (above the safe area), they do not scroll under it. Animatable.
    let pageBottomInset: CGFloat
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// The page's width, for the slide between the start page and the page.
    @State private var width: CGFloat = 0
    /// How far the page is pushed to the right while it slides to or from the start page.
    @State private var slide: CGFloat = 0
    /// The page is still drawn because it slides (it is hidden behind the start page, or about
    /// to be shown, otherwise).
    @State private var sliding = false

    public init(model: BrowserModel, bottomBarHeight: CGFloat? = nil, pageBottomInset: CGFloat = 0) {
        self.model = model
        self.bottomBarHeight = bottomBarHeight
        self.pageBottomInset = pageBottomInset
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
        let tab = model.selectedTab
        let hasPage = tab?.page.url != nil && tab?.showsHome == false
        // The edge swipe pulls the page aside from the start page, which waits behind it.
        let pageOffset = slide + model.homeSwipeOffset
        let showsStart = tab?.isStartPage != false || sliding || model.homeSwipeOffset > 0
        let fraction = width > 0 ? min(max(pageOffset / width, 0), 1) : 0
        return ZStack {
            if let host = model.backgroundRenderHost {
                PageHostView(host: host)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
            if showsStart {
                // The start page scrolls under the bar (its wallpaper continues behind it); its
                // Edit button stays above it. While the
                // page slides over it, it moves a little the other way (as a navigation push).
                StartPage(model: model)
                    .safeAreaPadding(.bottom, bottomBarHeight ?? 0)
                    // The start page's content (a wide wallpaper, tiles) never makes the page,
                    // and with it the bars over it, wider than the screen.
                    .clampedToProposedWidth()
                    .offset(x: pageOffset > 0 && !reduceMotion ? -(1 - fraction) * width * 0.25 : 0)
            }
            if hasPage || sliding, let host = model.selectedHost {
                // Ends above the surface behind the iPhone's bottom bar (0 elsewhere).
                PageHostView(host: host)
                    .padding(.bottom, pageBottomInset)
                .offset(x: pageOffset)
                .shadow(color: .black.opacity(pageOffset > 0 ? 0.25 : 0), radius: 12, x: -2)
            }
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .overlay { PageDialogsOverlay(model: model) }
        .onChange(of: tab?.showsHome) { old, new in
            guard let old, let new, old != new else { return }
            slideBetweenStartPageAndPage(toStartPage: new)
        }
    }

    /// Back to the start page: the page slides off to the right (from where the finger left it);
    /// Forward: it slides in again. Without the animation request (a tab switch, a restore), or
    /// with Reduce Motion, the views just swap.
    private func slideBetweenStartPageAndPage(toStartPage: Bool) {
        let animate = model.homeSwitchAnimated
        model.homeSwitchAnimated = false
        let dragged = model.homeSwipeOffset
        model.homeSwipeOffset = 0
        guard animate, !reduceMotion, width > 0 else { return }
        var instant = Transaction()
        instant.disablesAnimations = true
        withTransaction(instant) {
            slide = toStartPage ? dragged : width
            sliding = true
        }
        let target = toStartPage ? width : 0
        let motion = AxionMotion.selection.animation(reduceMotion: false)
        Task { @MainActor in
            withAnimation(motion, completionCriteria: .logicallyComplete) {
                slide = target
            } completion: {
                sliding = false
                slide = 0
            }
        }
    }
}

/// The selected page's JavaScript dialogs (alert, confirm, prompt) as native alerts.
private struct PageDialogsOverlay: View {
    let model: BrowserModel

    var body: some View {
        ZStack {
            if model.selectedTab?.isStartPage == false, let center = (model.selectedHost as? any PageUIHost)?.dialogs {
                PageDialogsView(center: center)
            }
        }
        // Fills the page's area: with nothing to show the ZStack has no size, and the overlays
        // below would sit in the middle of the page instead of at its edges.
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        // Saved logins and "Save Password?": above the keyboard on iOS, at the top on the Mac.
        .overlay(alignment: Self.autofillAlignment) {
            AutofillBar(model: model)
        }
        // The offer to translate a page in another language, and its result.
        // Only for a page that is shown (not over the start page it was left for).
        .overlay(alignment: .top) {
            if model.selectedTab?.isStartPage == false {
                PageTranslationBar(controller: model.translation)
            }
        }
        // The Translation framework's session (it also shows the language data download).
        .pageTranslationSession(model.translation)
    }

    private static var autofillAlignment: Alignment {
        #if os(macOS)
            .top
        #else
            .bottom
        #endif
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
    /// The page's playable video or audio (see `PageMedia`); nil when it has none.
    public var media: PageMedia?
    /// Everything playable on the page, the playing one first (`PageMedia.candidates`); the
    /// Playlist button lists them when there are several.
    public var medias: [PageMedia]

    public init(
        url: URL? = nil, title: String = "", isLoading: Bool = false, canGoBack: Bool = false,
        canGoForward: Bool = false, isPlayingAudio: Bool = false, isMuted: Bool = false,
        shieldsBlocked: Int = 0, media: PageMedia? = nil, medias: [PageMedia] = []
    ) {
        self.media = media
        self.medias = medias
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
    /// Takes a picture of the whole visible page (the view's bounds, its aspect kept), `width`
    /// points wide, for the overview's zoom out of the page into its card.
    func takeVisibleSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void)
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

/// What a page host that shows the page's own UI adds: JavaScript dialogs, the page closing
/// itself, and links opened in new tabs (context menu, `target=_blank`, `window.open`).
@MainActor
public protocol PageUIHost: PageHost {
    /// The page's JavaScript dialogs, shown by `PageDialogsView` while the tab is shown.
    var dialogs: PageDialogCenter { get }
    /// The page asked to close its window (`window.close()`).
    var onCloseRequest: (() -> Void)? { get set }
    /// The page or its context menu asked for a link in a new tab (`background`: without
    /// switching to it).
    var onOpenInNewTab: ((URL, _ background: Bool) -> Void)? { get set }
    /// The host is going away: answers every open dialog so the engine is not left waiting.
    func tearDown()
}

extension PageHost {
    /// The hosts Shields blocked on the page, most requests first (none without Shields).
    public var shieldsBlockedHosts: [(host: String, count: Int)] { [] }

    /// Loads the page again with the lists of its site's (new) Shields level.
    public func reloadForShields() { reload() }

    public func navigationHistory() -> PageHistory? {
        guard let url = state.url else { return nil }
        return PageHistory(entries: [SessionHistoryEntry(url: url.absoluteString, title: state.title)], index: 0)
    }

    /// Without a host of its own: the top of the page.
    public func takeVisibleSnapshot(width: CGFloat, completion: @escaping @MainActor (PlatformImage?) -> Void) {
        takeSnapshot(width: width, completion: completion)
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


/// Takes exactly the width it is proposed (when there is one) and offers it to its one subview,
/// whatever width that subview would like. The extra is clipped, so it can neither widen the
/// stack around it nor push the views next to it off the screen.
struct ProposedWidthLayout: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let child = subviews.first else { return .zero }
        let size = child.sizeThatFits(proposal)
        return CGSize(width: proposal.width ?? size.width, height: size.height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(
            at: bounds.origin, anchor: .topLeading,
            proposal: ProposedViewSize(width: bounds.width, height: bounds.height))
    }
}

extension View {
    /// See `ProposedWidthLayout`.
    func clampedToProposedWidth() -> some View {
        ProposedWidthLayout { self }.clipShape(SidesClip())
    }
}

/// Clips left and right only: a view that ignores the safe areas (the start page's wallpaper)
/// still reaches under the status bar and the home indicator (a plain `clipped()` left a black
/// strip at the iPad's bottom edge).
private struct SidesClip: Shape {
    func path(in rect: CGRect) -> Path {
        Path(rect.insetBy(dx: 0, dy: -10_000))
    }
}
