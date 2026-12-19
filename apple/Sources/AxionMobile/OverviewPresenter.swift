#if os(iOS)
    import AxionUI
    import SwiftUI
    import UIKit

    /// Presents the tab overview over the browser as Safari on the iPad does it (frame by frame
    /// from a recording): opening takes one picture of the whole visible page and shrinks it,
    /// aspect kept, with one critically damped spring into its own card's picture; the overview's
    /// backdrop and bars fade in during the first 100 ms, the other cards fade and grow in place
    /// (0.9 to 1) from 100 ms, the titles come last. Choosing a card is the exact reverse, a
    /// little quicker. On the iPad the overview covers the detail column only (the sidebar stays).
    ///
    /// How the zoom stays exact:
    /// - Both ends are in this view's own coordinate space: the card's picture through an anchor
    ///   preference (resolved by this view's `GeometryProxy`), the page's area converted once from
    ///   the window (`OverviewGeometry.pageFrame`, the page view reports it; an anchor cannot cross
    ///   the split view's column controllers) with this view's own window frame.
    /// - One value animates (`progress`); the picture's frame is computed from it every frame
    ///   (`HeroFrame`), so there is no second animation (a scale on top of a frame) and nothing
    ///   overshoots.
    /// - The overview is laid out (and scrolled to the card) invisibly before the zoom starts; the
    ///   zoom only starts once the card's anchor exists and the picture is taken.
    /// - The picture is the page's visible area at its own aspect, drawn at the frame's width and
    ///   cropped below (`TabPicture`), never stretched; the card shows the same picture.
    struct OverviewPresenter: View {
        let browser: BrowserModel
        @Binding var isPresented: Bool
        /// Where the page is (the page views report it) and the iPad's sidebar requests.
        let geometry: OverviewGeometry
        /// The app's accent colour (`appearance.accent`).
        let accent: Color
        /// Told when the overview is fully shown (true) and when it is gone (false).
        let onScreen: (Bool) -> Void

        @Environment(\.accessibilityReduceMotion) private var reduceMotion
        @Environment(\.horizontalSizeClass) private var sizeClass

        init(
            browser: BrowserModel, isPresented: Binding<Bool>, geometry: OverviewGeometry, accent: Color,
            onScreen: @escaping (Bool) -> Void
        ) {
            self.browser = browser
            _isPresented = isPresented
            self.geometry = geometry
            self.accent = accent
            self.onScreen = onScreen
        }

        private enum Phase { case hidden, preparing, opening, shown, closing }

        @State private var phase: Phase = .hidden
        /// Closing was asked for before the overview was fully shown.
        @State private var closeRequested = false
        /// The overview's backdrop and bars.
        @State private var chromeOpacity: CGFloat = 0
        /// The other cards (faded and slightly small until they join in).
        @State private var cardsShown = false
        @State private var titlesShown = false
        /// The zoom: 0 is the page's rect, 1 the card's.
        @State private var progress: CGFloat = 0
        @State private var showsHero = false
        @State private var heroOpacity: CGFloat = 1
        @State private var heroTab: UUID?
        /// The hero tab's values as the zoom started (the layer does not read `browser.tabs`, so a
        /// background tab changing does not re-run it mid-zoom).
        @State private var heroTabValue: BrowserTab?
        /// The page's picture taken on opening (the hero and the card both show it).
        @State private var heroImage: PlatformImage?
        @State private var heroImageTab: UUID?
        /// The page's area in this view's space, measured once per zoom.
        @State private var heroPageRect: CGRect?
        /// The tab whose card has a place on screen (the hero tab's anchor resolved inside the
        /// overview); nil while it has none.
        @State private var placedCard: UUID?
        /// The card the zoom has landed on: shown at once, whatever the other cards do.
        @State private var landedTab: UUID?

        /// How long a missing card place or picture is waited for before the overview just fades.
        private static let maxWaitSteps = 16
        private static let waitStep: Duration = .milliseconds(16)

        @MainActor
        private final class SnapshotBox {
            var image: PlatformImage?
            var done = false
        }

        var body: some View {
            GeometryReader { proxy in
                let origin = proxy.frame(in: .global).origin
                let bounds = CGRect(origin: .zero, size: proxy.size)
                let page = localPageRect(origin: origin, bounds: bounds)
                ZStack(alignment: .topLeading) {
                    if isPresented || phase != .hidden {
                        overview(page: page, bounds: bounds)
                    }
                }
                .frame(width: proxy.size.width, height: proxy.size.height, alignment: .topLeading)
                .overlayPreferenceValue(OverviewCardAnchors.self) { cards in
                    heroLayer(cards: cards, proxy: proxy)
                }
            }
            .onGeometryChange(for: CGPoint.self) { proxy in
                proxy.frame(in: .global).origin
            } action: { origin in
                geometry.presenterOrigin = origin
            }
            .onChange(of: isPresented) {
                if isPresented { open() } else { close() }
            }
        }

        /// The page's area in this view's space (the whole view when the page has not reported).
        private func localPageRect(origin: CGPoint, bounds: CGRect) -> CGRect {
            guard let global = geometry.pageFrame else { return bounds }
            let local = global.offsetBy(dx: -origin.x, dy: -origin.y)
            return local.width > 1 && local.height > 1 ? local : bounds
        }

        private func overview(page: CGRect, bounds: CGRect) -> some View {
            // The iPad's sidebar stays beside the overview (the page's column starts after it).
            let leading = min(max(page.minX, 0), bounds.width / 2)
            return TabOverview(
                browser: browser,
                accent: accent,
                pageSize: (heroPageRect ?? page).size,
                hiddenTab: showsHero || phase == .preparing ? heroTab : nil,
                landedTab: landedTab,
                heroImage: heroImage,
                heroImageTab: heroImageTab,
                chromeOpacity: chromeOpacity,
                cardsShown: cardsShown,
                titlesShown: titlesShown,
                showsSidebarToggle: leading < 1,
                toggleSidebar: { geometry.sidebarRequests += 1 },
                dismiss: { isPresented = false }
            )
            .padding(.leading, leading)
            // The sidebar sliding in or out: the grid re-lays out in the zoom's spring.
            .animation(
                reduceMotion ? nil : .spring(duration: OverviewZoom.openDuration, bounce: 0), value: leading
            )
            .allowsHitTesting(phase == .shown)
            .accessibilityAddTraits(.isModal)
        }

        /// The zoom's picture over everything, in this view's space.
        @ViewBuilder
        private func heroLayer(cards: [UUID: Anchor<CGRect>], proxy: GeometryProxy) -> some View {
            let bounds = CGRect(origin: .zero, size: proxy.size)
            let card = heroTab.flatMap { cards[$0] }.map { proxy[$0] }
            // A card only counts when it is on screen (a lazy grid builds a few beyond the edge).
            let cardOnScreen = card.map { $0.intersects(bounds) && $0.width > 1 } ?? false
            ZStack(alignment: .topLeading) {
                Color.clear
                if showsHero, let card, let page = heroPageRect, let tab = heroTabValue, tab.id == heroTab {
                    TabPicture(
                        tab: tab, browser: browser, image: heroImageTab == tab.id ? heroImage : nil,
                        layoutWidth: page.width
                    )
                    .modifier(
                        HeroFrame(
                            progress: progress, from: page, to: card,
                            cornerRadius: TabOverviewLayout(isRegular: sizeClass == .regular).cornerRadius)
                    )
                    .opacity(heroOpacity)
                }
            }
            .frame(width: proxy.size.width, height: proxy.size.height, alignment: .topLeading)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .onChange(of: cardOnScreen ? heroTab : nil, initial: true) { _, placed in placedCard = placed }
        }

        private var chromeFadeIn: Animation { .easeOut(duration: OverviewZoom.chromeFade) }

        /// Sets values without animating them.
        private func instantly(_ change: () -> Void) {
            var transaction = Transaction()
            transaction.disablesAnimations = true
            withTransaction(transaction, change)
        }

        /// The zoom has something to draw for the tab (the start page is live; a page needs a
        /// picture): never an empty rectangle, else the overview just fades.
        private func hasPicture(_ id: UUID) -> Bool {
            guard let tab = browser.tabs.first(where: { $0.id == id }) else { return false }
            return tab.isStartPage || (heroImageTab == id && heroImage != nil) || browser.thumbnail(of: id) != nil
        }

        /// The page's area now, in this view's space (the page views report it in the window).
        private func measuredPageRect() -> CGRect? {
            guard let global = geometry.pageFrame, global.width > 1, global.height > 1 else { return nil }
            let origin = geometry.presenterOrigin
            return global.offsetBy(dx: -origin.x, dy: -origin.y)
        }

        // MARK: Opening

        private func open() {
            guard phase == .hidden, let id = browser.selectedTabID else { return }
            phase = .preparing
            closeRequested = false
            instantly {
                landedTab = nil
                chromeOpacity = 0
                cardsShown = false
                titlesShown = false
                progress = 0
                showsHero = false
                heroOpacity = 1
            }
            heroTab = id
            heroTabValue = browser.selectedTab
            heroImage = nil
            heroImageTab = id
            let page = measuredPageRect()
            heroPageRect = page
            Task { @MainActor in
                let box = SnapshotBox()
                if reduceMotion || page == nil {
                    box.done = true
                } else {
                    browser.captureHero(width: page?.width ?? 0) { image in
                        box.image = image
                        box.done = true
                    }
                }
                // The overview lays out and scrolls to the card invisibly meanwhile.
                var steps = 0
                while (!box.done || placedCard != id) && steps < Self.maxWaitSteps {
                    try? await Task.sleep(for: Self.waitStep)
                    steps += 1
                }
                heroImage = box.image
                guard placedCard == id, !reduceMotion, phase == .preparing, heroPageRect != nil, hasPicture(id) else {
                    fadeIn()
                    return
                }
                phase = .opening
                instantly { showsHero = true }
                // One frame with the picture exactly over the page, then it moves.
                try? await Task.sleep(for: Self.waitStep)
                // Logically complete: the card (and its selection ring) shows the moment the zoom lands,
                // not after the spring's imperceptible tail.
                withAnimation(.spring(duration: OverviewZoom.openDuration, bounce: 0), completionCriteria: .logicallyComplete) {
                    progress = 1
                } completion: {
                    instantly {
                        landedTab = id
                        showsHero = false
                    }
                    opened()
                }
                withAnimation(chromeFadeIn) { chromeOpacity = 1 }
                withAnimation(.spring(duration: OverviewZoom.openDuration - 0.04, bounce: 0).delay(OverviewZoom.cardsDelay)) {
                    cardsShown = true
                }
                withAnimation(.easeOut(duration: 0.12).delay(OverviewZoom.titlesDelay)) { titlesShown = true }
            }
        }

        private func fadeIn() {
            phase = .opening
            withAnimation(AxionMotion.overview.animation(reduceMotion: reduceMotion), completionCriteria: .logicallyComplete) {
                chromeOpacity = 1
                cardsShown = true
                titlesShown = true
            } completion: {
                opened()
            }
        }

        private func opened() {
            phase = .shown
            onScreen(true)
            if closeRequested || !isPresented { close() }
        }

        // MARK: Closing

        private func close() {
            guard phase == .shown else {
                if phase == .preparing || phase == .opening { closeRequested = true }
                return
            }
            phase = .closing
            guard let id = browser.selectedTabID, !reduceMotion, let page = measuredPageRect() else {
                fadeOut()
                return
            }
            heroTab = id
            heroTabValue = browser.tabs.first { $0.id == id }
            if heroImageTab != id {
                heroImage = nil
                heroImageTab = nil
            }
            heroPageRect = page
            instantly {
                progress = 1
                heroOpacity = 1
            }
            Task { @MainActor in
                // The card's anchor is looked up for the new hero tab on the next pass.
                var steps = 0
                while placedCard != id && steps < 4 {
                    try? await Task.sleep(for: Self.waitStep)
                    steps += 1
                }
                guard placedCard == id, hasPicture(id) else {
                    fadeOut()
                    return
                }
                instantly { showsHero = true }
                try? await Task.sleep(for: Self.waitStep)
                // Logically complete: the last fraction of a point settles while the picture fades.
                withAnimation(.spring(duration: OverviewZoom.closeDuration, bounce: 0), completionCriteria: .logicallyComplete) {
                    progress = 0
                } completion: {
                    // On the page: the picture gives way to the live page.
                    withAnimation(.easeOut(duration: 0.1), completionCriteria: .logicallyComplete) {
                        heroOpacity = 0
                    } completion: {
                        closed()
                    }
                }
                withAnimation(.easeOut(duration: 0.08)) {
                    landedTab = nil
                    titlesShown = false
                    cardsShown = false
                }
                withAnimation(.easeIn(duration: OverviewZoom.chromeFade).delay(0.06)) { chromeOpacity = 0 }
            }
        }

        private func fadeOut() {
            withAnimation(AxionMotion.overview.animation(reduceMotion: reduceMotion), completionCriteria: .logicallyComplete) {
                landedTab = nil
                chromeOpacity = 0
                cardsShown = false
                titlesShown = false
            } completion: {
                closed()
            }
        }

        private func closed() {
            instantly {
                landedTab = nil
                showsHero = false
                heroOpacity = 1
                progress = 0
                heroImage = nil
                heroImageTab = nil
                heroTab = nil
                heroTabValue = nil
                heroPageRect = nil
            }
            phase = .hidden
            onScreen(false)
            // Opened again while it was closing.
            if isPresented { open() }
        }
    }

    /// The zoom's picture placed from one animated value: its frame (aspect morphing from the
    /// page's to the card's), corner radius 0 to the card's, all from `progress` every frame.
    private struct HeroFrame: ViewModifier, Animatable {
        var progress: CGFloat
        let from: CGRect
        let to: CGRect
        let cornerRadius: CGFloat

        var animatableData: CGFloat {
            get { progress }
            set { progress = newValue }
        }

        func body(content: Content) -> some View {
            let rect = OverviewZoom.rect(from: from, to: to, progress: progress)
            let radius = cornerRadius * min(max(progress, 0), 1)
            content
                .frame(width: max(rect.width, 1), height: max(rect.height, 1), alignment: .topLeading)
                .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
                .offset(x: rect.minX, y: rect.minY)
        }
    }

    /// Where each card's picture is (by tab), as anchors: resolved by `OverviewPresenter`'s own
    /// geometry, so both ends of the zoom are in one coordinate space.
    struct OverviewCardAnchors: PreferenceKey {
        static let defaultValue: [UUID: Anchor<CGRect>] = [:]

        static func reduce(value: inout [UUID: Anchor<CGRect>], nextValue: () -> [UUID: Anchor<CGRect>]) {
            value.merge(nextValue()) { _, new in new }
        }
    }

    /// The page's area in the window, reported by the page views of both layouts, and the
    /// overview's requests to the iPad's split view. Observed: the overview follows the page's
    /// column when the sidebar comes or goes.
    @MainActor
    @Observable
    final class OverviewGeometry {
        /// The page view's frame in window coordinates (nil before it is laid out).
        var pageFrame: CGRect?
        /// The overview's own origin in window coordinates.
        @ObservationIgnored var presenterOrigin: CGPoint = .zero
        /// Counts the overview's "show the sidebar" taps (the iPad's split view shows it).
        var sidebarRequests = 0
    }

    extension EnvironmentValues {
        @Entry var overviewGeometry: OverviewGeometry? = nil
    }

    extension View {
        /// Reports this view's frame as the page's area for the tab overview's zoom.
        func reportsOverviewPage() -> some View {
            modifier(OverviewPageReporter())
        }
    }

    private struct OverviewPageReporter: ViewModifier {
        @Environment(\.overviewGeometry) private var geometry

        func body(content: Content) -> some View {
            content.onGeometryChange(for: CGRect.self) { proxy in
                proxy.frame(in: .global)
            } action: { frame in
                if geometry?.pageFrame != frame { geometry?.pageFrame = frame }
            }
        }
    }
#endif
